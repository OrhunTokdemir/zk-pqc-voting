// SPDX-License-Identifier: MIT OR Apache-2.0

//! The signature with a button, in two requests:
//!
//! 1. `POST /v1/local/sign/{kind}/{id}/prepare` starts the checks of [`crate::flow`] and answers with a
//!    number; `GET /v1/local/sign/{number}` tells how far they are and then shows the content with a
//!    **confirmation**: 32 random bytes that work once, for [`CONFIRM_SECS`], in this browser session only.
//! 2. `POST /v1/local/sign/confirm` with that confirmation signs the content that was shown. The request has
//!    no other field: the browser cannot say what is signed.
//!
//! Preparing something else throws the earlier content away. A confirmation that arrives while the key is
//! locked is not used up: after the password on the terminal the same button works.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use tokio::task::AbortHandle;
use zkv_api::API_VERSION;
use zkv_api::ImageBytes;
use zkv_core::ElectionId;
use zkv_net::http::error::{AppError, AppResult};
use zkv_net::http::parse_body;
use zkv_pq_crypto::hash::sha256;

use super::session::Access;
use super::{CONFIRM_SECS, Panel, random_token};
use crate::flow::{self, Kind, NotSent, Prepared, Progress};
use crate::show::Line;
use crate::text::Lang;

/// Body of `prepare`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrepareRequest {
    v: u16,
    /// The language of the shown lines: `tr` or `en`.
    lang: String,
    /// Only for an early end of the preparation: when it ends (Unix seconds).
    #[serde(default)]
    ends_at: Option<u64>,
}

/// Body of `confirm`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmRequest {
    v: u16,
    confirmation: String,
}

/// Content on its way to a signature. Dropping it stops the work behind it.
pub(super) struct Preparation {
    /// Names it in the browser's questions. Not a secret: the confirmation is.
    number: String,
    kind: Kind,
    id: ElectionId,
    ends_at: Option<u64>,
    state: Stage,
    work: AbortHandle,
}

impl Drop for Preparation {
    fn drop(&mut self) {
        self.work.abort();
    }
}

/// Where a [`Preparation`] stands.
enum Stage {
    Working(Progress),
    Ready {
        prepared: Box<Prepared>,
        confirmation: String,
        until: u64,
    },
    Refused(String),
}

/// Adds the API version to an answer.
#[derive(Serialize)]
pub(super) struct Versioned<T> {
    v: u16,
    #[serde(flatten)]
    body: T,
}

fn versioned<T>(body: T) -> Json<Versioned<T>> {
    Json(Versioned {
        v: API_VERSION,
        body,
    })
}

/// Answer of `prepare`.
#[derive(Serialize)]
pub(super) struct Started {
    number: String,
}

/// Answer of `GET /v1/local/sign/{number}`.
#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(super) enum Review {
    Working {
        progress: Progress,
    },
    /// Passed every check; shown before the administration decides.
    Ready {
        kind: Kind,
        election_id: ElectionId,
        name: String,
        lines: Vec<Line>,
        /// The candidates' pictures, from the content itself.
        images: Vec<Picture>,
        confirmation: String,
        /// When the confirmation runs out (Unix seconds).
        until: u64,
        /// The same signature on the terminal.
        command: String,
    },
    /// Must not be signed, and why.
    Refused {
        message: String,
    },
}

/// A candidate's picture with the name it belongs to, both from the content that is signed.
#[derive(Serialize)]
pub(super) struct Picture {
    number: u32,
    name: String,
    data: ImageBytes,
}

fn pictures(prepared: &Prepared) -> Vec<Picture> {
    prepared
        .images()
        .iter()
        .map(|i| Picture {
            number: i.number,
            name: prepared.candidate(i.number),
            data: i.data.clone(),
        })
        .collect()
}

/// Answer of `confirm`.
#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(super) enum Outcome {
    Signed,
    /// The key has to be unlocked on the terminal; the confirmation still works.
    Locked,
    /// No such confirmation: used, run out, replaced, or never given.
    Gone,
    Failed {
        message: String,
        /// Only e-Devlet has the signature; it must be given again.
        half: bool,
        /// For an early end: the time to sign again.
        ends_at: Option<u64>,
    },
}

/// What is signed, in the terminal's words.
const fn named(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Election => ("bildirge", "manifest"),
        Kind::PreparationEnd => ("hazırlığın erken bitişi", "early end of the preparation"),
        Kind::VotingRoot => ("oylama kökü", "voting root"),
        Kind::Result => ("sonuç", "result"),
    }
}

impl Panel {
    /// `what (kind): detail` on the terminal.
    fn say_signing(&self, tr: &str, en: &str, kind: Kind, detail: &str) {
        let (kind_tr, kind_en) = named(kind);
        self.say(
            &format!("{tr} ({kind_tr})"),
            &format!("{en} ({kind_en})"),
            detail,
        );
    }

    /// Changes the state of preparation `number`, if it is still the current one of its session.
    fn set_state(&self, cookie: &[u8; 32], number: &str, state: Stage) -> bool {
        let mut inner = self.lock();
        let current = inner
            .opened_with(cookie)
            .and_then(|o| o.preparation.as_mut())
            .filter(|p| p.number == number);
        match current {
            Some(p) => {
                p.state = state;
                true
            }
            None => false,
        }
    }

    /// The end of the checks: content to show, or the reason why not.
    fn finish(
        &self,
        cookie: &[u8; 32],
        number: &str,
        kind: Kind,
        outcome: Result<Prepared, String>,
    ) {
        let ready = outcome.and_then(|prepared| {
            let until = self.flow.now() + CONFIRM_SECS;
            Ok((
                prepared.name(),
                Stage::Ready {
                    until: prepared.deadline().map_or(until, |d| until.min(d)),
                    confirmation: random_token().map_err(|e| e.body.message)?,
                    prepared: Box::new(prepared),
                },
            ))
        });
        match ready {
            Ok((name, state)) => {
                if self.set_state(cookie, number, state) {
                    self.say_signing("İncelemeye açıldı", "Shown for review", kind, &name);
                }
            }
            Err(message) => {
                if self.set_state(cookie, number, Stage::Refused(message.clone())) {
                    self.say_signing("İmzalanamaz", "Must not be signed", kind, &message);
                }
            }
        }
    }
}

/// `POST /v1/local/sign/{kind}/{election_id}/prepare`.
pub(super) async fn prepare(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    Path((kind, id)): Path<(String, String)>,
    body: Bytes,
) -> AppResult<Json<Versioned<Started>>> {
    let request: PrepareRequest = parse_body(&body, |r: &PrepareRequest| r.v)?;
    let kind = Kind::parse(&kind).ok_or_else(AppError::not_found)?;
    let id = ElectionId::from_hex(&id).map_err(|_| AppError::malformed())?;
    let lang = Lang::parse(&request.lang).ok_or_else(AppError::malformed)?;
    let ends_at = request.ends_at;
    if ends_at.is_some() && kind != Kind::PreparationEnd {
        return Err(AppError::malformed());
    }
    let number = random_token()?;
    let Access { cookie, admin, .. } = access;

    let progress = {
        let (panel, number) = (panel.clone(), number.clone());
        Arc::new(move |p| {
            panel.set_state(&cookie, &number, Stage::Working(p));
        })
    };
    let work = {
        let flow = panel.flow.clone();
        tokio::spawn(async move {
            match kind {
                Kind::Election => flow.election(lang, &admin, &id).await,
                Kind::PreparationEnd => flow.preparation_end(lang, &admin, &id, ends_at).await,
                Kind::VotingRoot => flow.voting_root(lang, &id).await,
                Kind::Result => flow.result(lang, &admin, &id, progress).await,
            }
        })
    };
    {
        let mut inner = panel.lock();
        let Some(open) = inner.opened_with(&cookie) else {
            work.abort();
            drop(inner);
            return Err(panel.session_is_over(&cookie));
        };
        // Stored before anyone waits for `work`, so its outcome always finds its place.
        open.preparation = Some(Preparation {
            number: number.clone(),
            kind,
            id,
            ends_at,
            state: Stage::Working(Progress::Checking),
            work: work.abort_handle(),
        });
    }
    let (waiting, its_number) = (panel.clone(), number.clone());
    tokio::spawn(async move {
        let outcome = match work.await {
            Ok(outcome) => outcome,
            // Replaced or logged out: there is nobody to tell.
            Err(e) if e.is_cancelled() => return,
            Err(_) => Err("the checks stopped".into()),
        };
        waiting.finish(&cookie, &its_number, kind, outcome);
    });
    Ok(versioned(Started { number }))
}

/// `GET /v1/local/sign/{number}`.
pub(super) async fn review(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    Path(number): Path<String>,
) -> AppResult<Json<Versioned<Review>>> {
    let mut inner = panel.lock();
    let p = inner
        .opened_with(&access.cookie)
        .and_then(|o| o.preparation.as_ref())
        .filter(|p| p.number == number)
        .ok_or_else(AppError::not_found)?;
    Ok(versioned(match &p.state {
        Stage::Working(progress) => Review::Working {
            progress: progress.clone(),
        },
        Stage::Ready {
            prepared,
            confirmation,
            until,
        } => Review::Ready {
            kind: p.kind,
            election_id: p.id,
            name: prepared.name(),
            lines: prepared.lines().to_vec(),
            images: pictures(prepared),
            confirmation: confirmation.clone(),
            until: *until,
            command: flow::command(p.kind, &p.id, p.ends_at),
        },
        Stage::Refused(message) => Review::Refused {
            message: message.clone(),
        },
    }))
}

/// `POST /v1/local/sign/confirm`.
pub(super) async fn confirm(
    State(panel): State<Arc<Panel>>,
    Extension(access): Extension<Access>,
    body: Bytes,
) -> AppResult<Json<Versioned<Outcome>>> {
    let request: ConfirmRequest = parse_body(&body, |r: &ConfirmRequest| r.v)?;
    let given = sha256(request.confirmation.as_bytes());
    let now = panel.flow.now();
    // Everything that decides happens under one lock: of two confirmations at once, one finds the content.
    let (prepared, key) = {
        let mut inner = panel.lock();
        let waits = inner
            .opened_with(&access.cookie)
            .and_then(|o| o.preparation.as_ref())
            .is_some_and(|p| {
                matches!(&p.state, Stage::Ready { confirmation, until, .. }
                    if sha256(confirmation.as_bytes()) == given && now < *until)
            });
        if !waits {
            return Ok(versioned(Outcome::Gone));
        }
        let Some(key) = inner.key_for_signature(now) else {
            return Ok(versioned(Outcome::Locked));
        };
        let taken = inner
            .opened_with(&access.cookie)
            .and_then(|o| o.preparation.take())
            .map(|mut p| std::mem::replace(&mut p.state, Stage::Working(Progress::Checking)));
        let Some(Stage::Ready { prepared, .. }) = taken else {
            return Ok(versioned(Outcome::Gone));
        };
        (*prepared, key)
    };

    let (kind, name) = (prepared.kind(), prepared.name());
    // On its own task: a closed browser must not stop it between the two services.
    let sending = {
        let panel = panel.clone();
        tokio::spawn(async move {
            let sent = panel.flow.sign_and_send(prepared, &key).await;
            match &sent {
                Ok(()) => panel.say_signing("İMZALANDI", "SIGNED", kind, &name),
                Err(e) => panel.say_signing("İmza gönderilemedi", "Not sent", kind, &e.text),
            }
            sent
        })
    };
    Ok(versioned(match sending.await {
        Ok(Ok(())) => Outcome::Signed,
        Ok(Err(NotSent {
            text,
            half,
            retry_at,
        })) => Outcome::Failed {
            message: text,
            half,
            ends_at: retry_at,
        },
        Err(_) => return Err(AppError::internal()),
    }))
}
