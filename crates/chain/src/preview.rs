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
use crate::client::{Chain, Spent, fees_of};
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
    /// What a transaction paid per gas on the live network when the preview ran (base fee and tip).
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

/// A local Anvil to write on, with the contracts in place: a copy of a live network ([`Preview::of`]) or an
/// empty chain ([`Preview::empty`]). Several elections can be written on one. Everything stops when it is
/// dropped.
pub struct Preview {
    chain: Chain,
    contracts: Contracts,
    /// The copied network's chain id (Anvil's own for an empty chain).
    pub chain_id: u64,
    pub fork: Fork,
    /// The block the copy starts from (0 for an empty chain).
    pub block: u64,
    /// What a transaction paid per gas on the live network when the copy was made, base fee and tip (0 for an
    /// empty chain).
    pub gas_price_wei: u128,
    /// What deploying the contracts into the copy took; `None` when the network has them already.
    pub deployment: Option<Spent>,
    // Dropped in this order: Anvil first, then the forwarder it reads through.
    _anvil: AnvilInstance,
    _forwarder: Option<Forwarder>,
}

/// Starts an Anvil on a blocking thread (it blocks until it answers) and connects its first test account.
async fn local_chain(
    builder: Anvil,
    chain_id: u64,
    fork: Fork,
    redact: &Redactor,
) -> Result<(AnvilInstance, Chain), Error> {
    let anvil: AnvilInstance = tokio::task::spawn_blocking(move || builder.try_spawn())
        .await
        .map_err(|e| Error::Input(format!("anvil: {e}")))?
        .map_err(|e| Error::Input(format!("anvil: {}", redact.clean(&e.to_string()))))?;
    let key: PrivateKeySigner = anvil.keys()[0].clone().into();
    let local = Secret::new(anvil.endpoint());
    let chain = Chain::connect_with(&local, chain_id, fork, Some(key))
        .await?
        .with_profile(EthProfile::AnvilFork);
    Ok((anvil, chain))
}

impl Preview {
    /// Copies `source`. A loopback source (a local Anvil, in tests) is accepted with any chain id and needs
    /// `rules`; otherwise the chain must be Sepolia or mainnet and its rules are known. The contracts are those
    /// of `deployments` when the network has them, else they are deployed into the copy from `artifacts`.
    pub async fn of(
        source: &Secret,
        rules: Option<Fork>,
        artifacts: &Path,
        deployments: &Path,
        overrides: AddressOverrides,
    ) -> Result<Self, Error> {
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
        let gas_price_wei = fees_of(&live).await.map_err(rpc)?.price_wei;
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
        // Anvil is only ready once it has fetched the fork block through the forwarder, which runs on this
        // runtime: another reason to start it on a blocking thread.
        let builder = Anvil::new()
            .fork(fwd.url())
            .args(["--fork-block-number", &block.to_string()])
            .args(["--hardfork", fork.as_str(), "--no-storage-caching"])
            .timeout(120_000);
        let (anvil, chain) = local_chain(builder, chain_id, fork, &redact).await?;
        let known = Contracts::load(deployments, chain_id, overrides).ok();
        let (contracts, deployment) = match known {
            Some(c) if c.check_code(&chain).await.is_ok() => (c, None),
            _ => {
                let (c, spent) = contracts::deploy_all_spent(&chain, artifacts).await?;
                (c, Some(spent))
            }
        };
        Ok(Self {
            chain,
            contracts,
            chain_id,
            fork,
            block,
            gas_price_wei,
            deployment,
            _anvil: anvil,
            _forwarder: Some(fwd),
        })
    }

    /// An empty local chain under `fork`'s rules: gas figures without any network (what the same writes take
    /// under mainnet's rules).
    pub async fn empty(fork: Fork, artifacts: &Path) -> Result<Self, Error> {
        // 60 M: enough for the largest transaction under both rules (a chunk under Amsterdam, ~38 M).
        let builder = Anvil::new().args(["--hardfork", fork.as_str(), "--gas-limit", "60000000"]);
        let redact = Redactor::for_url("");
        let (anvil, chain) =
            local_chain(builder, crate::profile::ANVIL_CHAIN_ID, fork, &redact).await?;
        let (contracts, spent) = contracts::deploy_all_spent(&chain, artifacts).await?;
        Ok(Self {
            chain,
            contracts,
            chain_id: crate::profile::ANVIL_CHAIN_ID,
            fork,
            block: 0,
            gas_price_wei: 0,
            deployment: Some(spent),
            _anvil: anvil,
            _forwarder: None,
        })
    }

    /// Writes `packet` for `election` on the copy: the chunks and the registration.
    pub async fn write_packet(
        &self,
        election: &ElectionId,
        packet: Vec<u8>,
    ) -> Result<Spent, Error> {
        let policy = Policy::unlimited(EthProfile::AnvilFork);
        let plan = writer::plan_packet(&self.chain, &self.contracts, election, packet).await?;
        writer::write_packet(&self.chain, &self.contracts, plan, &policy).await
    }

    /// Records `list` for `election` on the copy.
    pub async fn write_nullifiers(
        &self,
        election: &ElectionId,
        list: &[[u8; 32]],
        mode: NullifierMode,
    ) -> Result<Spent, Error> {
        let policy = Policy::unlimited(EthProfile::AnvilFork);
        let plan =
            writer::plan_nullifiers(&self.chain, &self.contracts, election, list, mode).await?;
        writer::write_nullifiers(&self.chain, &self.contracts, &plan, &policy).await
    }
}

/// Runs the preview of one election against `source` ([`Preview::of`]).
pub async fn run(
    source: &Secret,
    rules: Option<Fork>,
    req: PreviewInput<'_>,
) -> Result<Report, Error> {
    let copy = Preview::of(source, rules, req.artifacts, req.deployments, req.overrides).await?;
    let packet = copy.write_packet(req.election, req.packet).await?;
    let nullifiers = match req.nullifiers {
        Some((list, mode)) => copy.write_nullifiers(req.election, list, mode).await?,
        None => Spent::default(),
    };
    Ok(Report {
        chain_id: copy.chain_id,
        fork: copy.fork,
        block: copy.block,
        gas_price_wei: copy.gas_price_wei,
        deployed_fresh: copy.deployment.is_some(),
        packet,
        nullifiers,
    })
}
