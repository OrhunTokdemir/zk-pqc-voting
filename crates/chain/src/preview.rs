// SPDX-License-Identifier: MIT OR Apache-2.0

//! The `anvil-fork` preview: the whole write on a local copy of a live network, nothing sent to it.
//!
//! A local Anvil forks the network (it fetches the state it needs on demand), the contracts are taken
//! from `contracts/deployments/<chain>.json` when they exist there (else deployed into the copy), and
//! the packet and the nullifiers are written with Anvil's test account. The report gives the gas and
//! what it would cost at the live network's current price.
//!
//! The source URL may carry an API key, and Anvil only takes a fork URL on its command line, where any
//! user of the machine can read it (`ps`). So Anvil is pointed at a forwarder on 127.0.0.1 that this
//! process runs; only the forwarder knows the real URL.

use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;

use alloy::node_bindings::{Anvil, AnvilInstance};
use alloy::providers::{Provider, ProviderBuilder};
use alloy::signers::local::PrivateKeySigner;
use alloy::transports::http::reqwest;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::TcpListener;
use zkv_core::ElectionId;
use zkv_core::profile::EthProfile;

use crate::Error;
use crate::client::{Chain, Spent};
use crate::contracts::{self, Contracts};
use crate::guard::Policy;
use crate::profile::{AddressOverrides, Fork, NullifierMode, is_loopback_http};
use crate::secret::{Redactor, Secret};
use crate::writer;

/// Largest JSON-RPC request the forwarder passes on.
const MAX_REQUEST: usize = 16 << 20;

/// A JSON-RPC forwarder on 127.0.0.1; stops when dropped.
pub struct Forwarder {
    url: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Forwarder {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Forwarder {
    /// Listens on a free loopback port and forwards every POST body to `upstream`.
    pub async fn start(upstream: Secret) -> Result<Self, Error> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| Error::Input(format!("forwarder: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| Error::Input(format!("forwarder: {e}")))?;
        let client = reqwest::Client::new();
        let upstream = Arc::new(upstream);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let (client, upstream) = (client.clone(), upstream.clone());
                tokio::spawn(async move {
                    let svc = service_fn(move |req| forward(client.clone(), upstream.clone(), req));
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), svc)
                        .await;
                });
            }
        });
        Ok(Self {
            url: format!("http://{addr}"),
            task,
        })
    }

    /// `http://127.0.0.1:<port>`: safe to show and to put on a command line.
    pub fn url(&self) -> &str {
        &self.url
    }
}

fn reply(status: StatusCode, body: &'static str) -> Response<Full<Bytes>> {
    let mut r = Response::new(Full::new(Bytes::from_static(body.as_bytes())));
    *r.status_mut() = status;
    r
}

async fn forward(
    client: reqwest::Client,
    upstream: Arc<Secret>,
    req: Request<Incoming>,
) -> Result<Response<Full<Bytes>>, Infallible> {
    if req.method() != Method::POST {
        return Ok(reply(StatusCode::METHOD_NOT_ALLOWED, "POST only"));
    }
    let Ok(body) = Limited::new(req.into_body(), MAX_REQUEST).collect().await else {
        return Ok(reply(StatusCode::PAYLOAD_TOO_LARGE, "request too large"));
    };
    let sent = client
        .post(upstream.expose())
        .header("content-type", "application/json")
        .body(body.to_bytes())
        .send()
        .await;
    // Upstream failures are answered without detail: their messages contain the URL.
    let Ok(resp) = sent else {
        return Ok(reply(StatusCode::BAD_GATEWAY, "upstream unavailable"));
    };
    let status = StatusCode::from_u16(resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let Ok(bytes) = resp.bytes().await else {
        return Ok(reply(StatusCode::BAD_GATEWAY, "upstream unavailable"));
    };
    let mut r = Response::new(Full::new(bytes));
    *r.status_mut() = status;
    r.headers_mut().insert(
        "content-type",
        hyper::header::HeaderValue::from_static("application/json"),
    );
    Ok(r)
}

/// What to preview.
pub struct PreviewInput<'a> {
    pub election: &'a ElectionId,
    pub packet: Vec<u8>,
    pub nullifiers: Option<(&'a [[u8; 32]], NullifierMode)>,
    /// Foundry's build output (`contracts/out`), for contracts the copy does not have.
    pub artifacts: &'a Path,
    /// `contracts/deployments`.
    pub deployments: &'a Path,
    pub overrides: AddressOverrides,
}

/// The preview's result.
#[derive(Clone, Debug)]
pub struct Report {
    pub chain_id: u64,
    pub fork: Fork,
    /// The block the copy starts from.
    pub block: u64,
    /// The live network's gas price when the preview ran.
    pub gas_price_wei: u128,
    /// Whether the contracts had to be deployed into the copy (not yet on the live network).
    pub deployed_fresh: bool,
    pub packet: Spent,
    pub nullifiers: Spent,
}

impl Report {
    pub fn gas(&self) -> u64 {
        self.packet.gas() + self.nullifiers.gas()
    }

    /// The gas at the live network's price, in wei.
    pub fn cost_wei(&self) -> u128 {
        u128::from(self.gas()).saturating_mul(self.gas_price_wei)
    }
}

/// Runs the preview against `source`. A loopback source (a local Anvil, in tests) is accepted with any
/// chain id and needs `rules`; otherwise the chain must be Sepolia or mainnet and its rules are known.
pub async fn run(
    source: &Secret,
    rules: Option<Fork>,
    req: PreviewInput<'_>,
) -> Result<Report, Error> {
    let redact = Redactor::for_url(source.expose());
    let fwd = Forwarder::start(source.clone()).await?;
    let live = ProviderBuilder::new().connect_http(
        fwd.url()
            .parse()
            .map_err(|_| Error::Input("forwarder URL".into()))?,
    );
    let rpc = |e: alloy::transports::TransportError| Error::Rpc(redact.clean(&e.to_string()));
    let chain_id = live.get_chain_id().await.map_err(rpc)?;
    let block = live.get_block_number().await.map_err(rpc)?;
    let gas_price_wei = live.get_gas_price().await.map_err(rpc)?;
    let fork = match (rules, Fork::of_chain(chain_id)) {
        (Some(f), _) if is_loopback_http(source.expose()) => f,
        (_, Some(f))
            if EthProfile::AnvilFork
                .allowed_chain_ids()
                .contains(&chain_id) =>
        {
            f
        }
        _ => {
            return Err(Error::Refused(format!(
                "anvil-fork copies Sepolia or mainnet, not chain {chain_id}"
            )));
        }
    };

    // Starting Anvil blocks until it is ready, and it is only ready once it has fetched the fork block
    // through the forwarder, which runs on this runtime: so start it on a blocking thread.
    let builder = Anvil::new()
        .fork(fwd.url())
        .args(["--fork-block-number", &block.to_string()])
        .args(["--hardfork", fork.as_str(), "--no-storage-caching"])
        .timeout(120_000);
    let anvil: AnvilInstance = tokio::task::spawn_blocking(move || builder.try_spawn())
        .await
        .map_err(|e| Error::Input(format!("anvil: {e}")))?
        .map_err(|e| Error::Input(format!("anvil: {}", redact.clean(&e.to_string()))))?;
    let key: PrivateKeySigner = anvil.keys()[0].clone().into();
    let local = Secret::new(anvil.endpoint());
    let chain = Chain::connect_with(&local, chain_id, fork, Some(key))
        .await?
        .with_profile(zkv_core::profile::EthProfile::AnvilFork);

    let known = Contracts::load(req.deployments, chain_id, req.overrides).ok();
    let (contracts, deployed_fresh) = match known {
        Some(c) if c.check_code(&chain).await.is_ok() => (c, false),
        _ => (contracts::deploy_all(&chain, req.artifacts).await?, true),
    };
    let policy = Policy::unlimited(EthProfile::AnvilFork);
    let plan = writer::plan_packet(&chain, &contracts, req.election, req.packet).await?;
    let packet = writer::write_packet(&chain, &contracts, plan, &policy).await?;
    let nullifiers = match req.nullifiers {
        Some((list, mode)) => {
            let plan =
                writer::plan_nullifiers(&chain, &contracts, req.election, list, mode).await?;
            writer::write_nullifiers(&chain, &contracts, &plan, &policy).await?
        }
        None => Spent::default(),
    };
    drop(anvil);
    Ok(Report {
        chain_id,
        fork,
        block,
        gas_price_wei,
        deployed_fresh,
        packet,
        nullifiers,
    })
}
