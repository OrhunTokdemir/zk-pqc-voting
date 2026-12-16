// SPDX-License-Identifier: MIT OR Apache-2.0

//! The four listeners the tool talks to, and one session with the admin API. Plain HTTP only to this
//! computer, TLS 1.3 elsewhere (`zkv_net::client`).

use std::time::Duration;

use axum::body::Bytes;
use axum::http::StatusCode;
use serde::Serialize;
use serde::de::DeserializeOwned;
use zkv_api::admin::{
    AdminLoginRequest, AdminLoginResponse, ChallengeResponse, EmptyRequest, SessionInfo,
    SessionRequest,
};
use zkv_api::{API_VERSION, ApiError};
use zkv_config::Config;
use zkv_core::domains;
use zkv_net::client::{Client, Reply};
use zkv_net::settings;
use zkv_pq_crypto::mldsa::SigningKey;

use crate::text::clean;

/// Time limit of one request.
const TIMEOUT: Duration = Duration::from_secs(60);
/// Largest answer: the voting tree of 1,024 voters with their permits is about 5 MB of JSON, a result
/// folder's file less.
const MAX_ANSWER: usize = 64 << 20;

/// One client for each listener.
#[derive(Clone)]
pub struct Clients {
    /// The admin API, as the panel's address would call it.
    pub admin_api: Client,
    pub voting: Client,
    /// e-Devlet's identified listener: the manifest and the early end of the preparation.
    pub e_devlet: Client,
    /// e-Devlet's anonymous listener: the published list of eligible voters.
    pub e_devlet_anonymous: Client,
}

/// The first of a comma-separated list of origins.
fn first_origin<'a>(config: &'a Config, key: &str) -> Result<&'a str, String> {
    config
        .get(key)
        .and_then(|list| list.split(',').map(str::trim).find(|o| !o.is_empty()))
        .ok_or_else(|| format!("{key}: no origin"))
}

impl Clients {
    /// The addresses and trust anchors of the settings.
    pub fn from_config(config: &Config) -> Result<Self, String> {
        let client = |url: &str, ca: &str| settings::upstream(config, url, ca, TIMEOUT, MAX_ANSWER);
        // The admin API and e-Devlet's identified listener take a POST only from an allowed web origin.
        let panel = config
            .require("ADMIN_PANEL_URL")
            .map_err(settings::message)?;
        let origin = |c: Client, o: &str| c.with_origin(o).map_err(|e| e.to_string());
        Ok(Self {
            admin_api: origin(
                client("ADMIN_API_URL", "ADMIN_API_CA_PATH")?,
                panel.trim_end_matches('/'),
            )?,
            voting: client("VOTING_SERVER_URL", "VOTING_SERVER_CA_PATH")?,
            e_devlet: origin(
                client("EDEVLET_URL", "EDEVLET_CA_PATH")?,
                first_origin(config, "EDEVLET_ALLOWED_ORIGINS")?,
            )?,
            e_devlet_anonymous: client("EDEVLET_ANON_URL", "EDEVLET_ANON_CA_PATH")?,
        })
    }
}

/// Why a request did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The service answered and refused.
    Refused(String),
    /// No usable answer: the service may or may not have acted on it.
    Unreachable(String),
}

impl Failure {
    /// The words for the administration.
    pub fn into_text(self) -> String {
        match self {
            Self::Refused(t) | Self::Unreachable(t) => t,
        }
    }
}

/// Whether a service accepted the request. A refusal is shown with the service's own words.
fn accepted(who: &str, status: u16, body: &[u8]) -> Result<(), Failure> {
    if (200..300).contains(&status) {
        return Ok(());
    }
    let words = serde_json::from_slice::<ApiError>(body)
        .map_or_else(|_| format!("HTTP {status}"), |e| clean(&e.message));
    Err(Failure::Refused(format!("{who}: {words}")))
}

fn decode<T: DeserializeOwned>(who: &str, body: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(body).map_err(|_| {
        Failure::Unreachable(format!("{who}: an answer this tool does not understand"))
    })
}

/// The bytes of `GET path`.
pub async fn get_bytes(c: &Client, who: &str, path: &str) -> Result<Vec<u8>, Failure> {
    let (status, body) = c
        .get(path)
        .await
        .map_err(|e| Failure::Unreachable(format!("{who}: {e}")))?;
    accepted(who, status.as_u16(), &body)?;
    Ok(body.to_vec())
}

/// The JSON answer of `GET path`.
pub async fn get<T: DeserializeOwned>(c: &Client, who: &str, path: &str) -> Result<T, Failure> {
    decode(who, &get_bytes(c, who, path).await?)
}

/// `POST path` with a JSON body; the whole reply of a success.
pub async fn post(
    c: &Client,
    who: &str,
    path: &str,
    body: &impl Serialize,
) -> Result<Reply, Failure> {
    let json = serde_json::to_vec(body).map_err(|e| Failure::Refused(e.to_string()))?;
    let reply = c
        .post(path, "application/json", json.into())
        .await
        .map_err(|e| Failure::Unreachable(format!("{who}: {e}")))?;
    accepted(who, reply.status.as_u16(), &reply.body)?;
    Ok(reply)
}

/// The name errors use for the admin API.
pub const ADMIN_API: &str = "admin-api";

/// Signs the admin API's question with `key` and returns the one-use token of the login.
pub async fn login(admin_api: &Client, key: &SigningKey) -> Result<AdminLoginResponse, Failure> {
    let reply = post(
        admin_api,
        ADMIN_API,
        "/v1/admin/challenge",
        &EmptyRequest::default(),
    )
    .await?;
    let challenge = decode::<ChallengeResponse>(ADMIN_API, &reply.body)?.challenge;
    // Signed under its own domain: the signature is worth nothing for any other message.
    let signature = key
        .sign(domains::ADMIN_LOGIN, challenge.as_bytes())
        .map_err(|_| Failure::Refused("signing failed".into()))?;
    let reply = post(
        admin_api,
        ADMIN_API,
        "/v1/admin/login",
        &AdminLoginRequest {
            v: API_VERSION,
            public_key: key.public_key().clone(),
            challenge,
            signature,
        },
    )
    .await?;
    decode(ADMIN_API, &reply.body)
}

/// A session of this tool with the admin API; [`Session::close`] ends it.
#[derive(Clone)]
pub struct Session {
    /// Sends the session's cookie.
    client: Client,
    info: SessionInfo,
}

impl Session {
    /// Logs in with `key` and opens a session.
    pub async fn open(admin_api: &Client, key: &SigningKey) -> Result<Self, Failure> {
        let login = login(admin_api, key).await?;
        let reply = post(
            admin_api,
            ADMIN_API,
            "/v1/admin/session",
            &SessionRequest {
                v: API_VERSION,
                token: login.token,
            },
        )
        .await?;
        let cookie = reply
            .set_cookie
            .ok_or_else(|| Failure::Unreachable(format!("{ADMIN_API}: no session cookie")))?;
        let client = admin_api
            .clone()
            .with_cookie(&cookie)
            .map_err(|e| Failure::Unreachable(format!("{ADMIN_API}: {e}")))?;
        Ok(Self {
            client,
            info: decode(ADMIN_API, &reply.body)?,
        })
    }

    /// When the session ends.
    pub fn info(&self) -> &SessionInfo {
        &self.info
    }

    /// One request of the panel: a `POST` with a JSON `body`, or a `GET`. Returns whatever the admin API
    /// answers; `Err` only without an answer. `background`: the page asked by itself, which does not keep the
    /// session alive.
    pub async fn forward(
        &self,
        path: &str,
        body: Option<Bytes>,
        background: bool,
    ) -> Result<(StatusCode, Bytes), Failure> {
        let client = if background {
            &self.client.clone().in_background()
        } else {
            &self.client
        };
        let answer = match body {
            None => client.get(path).await,
            Some(body) => client
                .post(path, "application/json", body)
                .await
                .map(|r| (r.status, r.body)),
        };
        answer.map_err(|e| Failure::Unreachable(format!("{ADMIN_API}: {e}")))
    }

    /// The answer of `GET path`.
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, Failure> {
        get(&self.client, ADMIN_API, path).await
    }

    /// The bytes of `GET path`.
    pub async fn get_bytes(&self, path: &str) -> Result<Vec<u8>, Failure> {
        get_bytes(&self.client, ADMIN_API, path).await
    }

    /// Ends the session. A failure changes nothing for the caller: the session runs out by itself.
    pub async fn close(self) {
        let _ = post(
            &self.client,
            ADMIN_API,
            "/v1/admin/logout",
            &EmptyRequest::default(),
        )
        .await;
    }
}
