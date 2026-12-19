// SPDX-License-Identifier: MIT OR Apache-2.0

//! The independent verifier for the browser: `crates/verify` over the page's own `fetch`
//! (`apps/verifier-web`), run in a Web Worker.
//!
//! The package is separate from the voter's (`crates/wasm`): it never sees a secret, and the page that runs
//! it cannot cast or change a vote. What it is told about the voter is the N_e from their link or their
//! receipt file. Both are looked up here, in the downloaded list; no request contains them.
//!
//! The final aggregate proof is not checked here: deriving its key needs gigabytes of memory. The page
//! recounts every ballot's own proof instead; `verifier-cli` checks the final proof too. A BabyBear⁸ election
//! has no aggregate proof at all: the recount is its only check of the ballots, and its verdict waits for it
//! (`Report::verdict`).

use std::cell::RefCell;

use js_sys::{Function, Uint8Array};
use serde::Serialize;
use wasm_bindgen::prelude::*;
use zkv_core::{ElectionId, Vote};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::PublicKey;
use zkv_verify::{
    Check, CheckId, Event, Outcome, Own, Problem, Report, Status, Transport, Verdict, Verification,
    ballot_item_bytes,
};

#[wasm_bindgen]
extern "C" {
    /// The page's HTTP (`apps/verifier-web/src/core/net.mjs`). Each method resolves to a `Uint8Array` or
    /// rejects with an `Error` whose message names no address.
    pub type Net;
    #[wasm_bindgen(method, catch)]
    async fn graphql(this: &Net, body: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn item(this: &Net, id: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(method, catch)]
    async fn rpc(this: &Net, body: &str) -> Result<JsValue, JsValue>;
}

/// [`Net`] as the checks want it.
struct Page(Net);

/// What the page answered: the bytes, or the message of its error.
fn answer(result: Result<JsValue, JsValue>) -> Result<Vec<u8>, String> {
    match result {
        Ok(bytes) => bytes
            .dyn_into::<Uint8Array>()
            .map(|b| b.to_vec())
            .map_err(|_| "no bytes".to_owned()),
        Err(e) => Err(e
            .dyn_into::<js_sys::Error>()
            .map_or_else(|_| "failed".to_owned(), |e| String::from(e.message()))),
    }
}

impl Transport for Page {
    async fn graphql(&self, body: &str) -> Result<Vec<u8>, String> {
        answer(self.0.graphql(body).await)
    }
    async fn item(&self, id: &str) -> Result<Vec<u8>, String> {
        answer(self.0.item(id).await)
    }
    async fn rpc(&self, body: &str) -> Result<Vec<u8>, String> {
        answer(self.0.rpc(body).await)
    }
}

/// What a check does, as the page gets it (JSON).
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum EventView<'a> {
    Started {
        id: CheckId,
    },
    Progress {
        id: CheckId,
        done: usize,
        total: usize,
    },
    Finished {
        check: &'a Check,
    },
}

#[derive(Serialize)]
struct ElectionView<'a> {
    name: &'a str,
    /// The candidates in the order of the votes; a blank vote comes after the last one.
    candidates: Vec<&'a str>,
    ethereum: String,
    chain_id: u64,
    arweave: String,
    /// The proof profile's name (docs/proof-profiles.md): "BabyBear⁴" or "BabyBear⁸".
    profile: &'static str,
    /// Whether one aggregate proof covers every ballot (BabyBear⁴). Without one (BabyBear⁸) the recount is
    /// the only check of the ballots.
    aggregated: bool,
    /// About how many bytes one ballot's published proof is: what a recount downloads per ballot.
    ballot_bytes: usize,
}

#[derive(Serialize)]
struct ReportView<'a> {
    verdict: Verdict,
    checks: &'a [Check],
    /// Set once the manifest is trusted.
    election: Option<ElectionView<'a>>,
    /// Set once the signed result was found to equal the published records.
    result: Option<&'a Outcome>,
    /// How many ballot proofs a recount downloads.
    ballots: Option<usize>,
    /// The verdict waits for the recount alone: the profile has no aggregate proof and every other check
    /// passed or is still to run.
    needs_recount: bool,
}

/// What the published list says about the voter's ballot.
#[derive(Serialize)]
#[serde(tag = "own", rename_all = "kebab-case")]
enum OwnView {
    Counted {
        vote: Vote,
    },
    /// The server signed a receipt for one vote, and the list has another.
    CountedDifferently {
        receipt: Vote,
        listed: Vote,
    },
    Missing,
    /// Nothing can be said: the list or the signed result did not pass its own check.
    Unknown,
}

impl From<Own> for OwnView {
    fn from(own: Own) -> Self {
        match own {
            Own::Counted(vote) => Self::Counted { vote },
            Own::CountedDifferently { receipt, listed } => {
                Self::CountedDifferently { receipt, listed }
            }
            Own::Missing => Self::Missing,
        }
    }
}

// wasm-bindgen turns a `JsError` into a JavaScript `Error`; its message is a fixed code that the page
// translates.
type Js<T> = Result<T, JsError>;

fn json(value: &impl Serialize) -> Js<String> {
    serde_json::to_string(value).map_err(|_| JsError::new("unknown"))
}

/// Passes events on to `to`. An exception in the page's own code must not stop a check.
fn observer(to: &Function) -> impl Fn(Event<'_>) + '_ {
    |event| {
        let view = match event {
            Event::Started(id) => EventView::Started { id },
            Event::Progress { id, done, total } => EventView::Progress { id, done, total },
            Event::Finished(check) => EventView::Finished { check },
        };
        if let Ok(text) = serde_json::to_string(&view) {
            let _ = to.call1(&JsValue::NULL, &JsValue::from_str(&text));
        }
    }
}

/// SHA-256 of the administration's public key, in hex: what a reader compares with a source they trust.
#[wasm_bindgen]
pub fn fingerprint(admin_key: &str) -> Js<String> {
    let key = PublicKey::from_base64(admin_key).map_err(|_| JsError::new("bad_config"))?;
    Ok(hex::encode(sha256(key.as_bytes())))
}

/// One election's verification. Every answer is JSON.
#[wasm_bindgen]
pub struct Verifier {
    inner: Verification<'static, Page>,
    /// The recount ends while other calls may look at `inner`; it joins the report here.
    recount: RefCell<Option<Check>>,
}

#[wasm_bindgen]
impl Verifier {
    /// Finds the election under the pinned administration key and runs every check that needs no ballot
    /// proof. `on_event` gets each step.
    pub async fn open(
        admin_key: String,
        election: String,
        net: Net,
        on_event: Function,
    ) -> Js<Verifier> {
        let admin = PublicKey::from_base64(&admin_key).map_err(|_| JsError::new("bad_config"))?;
        let election = ElectionId::from_hex(&election).map_err(|_| JsError::new("bad_link"))?;
        // Kept as long as the worker, which verifies one election and is then ended.
        let net: &'static Page = Box::leak(Box::new(Page(net)));
        let inner = Verification::open(net, &election, &admin, &observer(&on_event)).await;
        Ok(Self {
            inner,
            recount: RefCell::new(None),
        })
    }

    /// The checks so far, the election and its result.
    pub fn report(&self) -> Js<String> {
        let mut report: Report = self.inner.report.clone();
        if let Some(check) = self.recount.borrow().clone() {
            report.add(check);
        }
        json(&ReportView {
            verdict: report.verdict(),
            checks: &report.checks,
            election: report.manifest.as_ref().map(|m| ElectionView {
                name: &m.name,
                candidates: m.candidates.iter().map(|c| c.name.as_str()).collect(),
                ethereum: m.ethereum.profile.to_string(),
                chain_id: m.ethereum.chain_id,
                arweave: m.arweave.profile.to_string(),
                profile: m.proof_profile.name(),
                aggregated: m.proof_profile.group_size().is_some(),
                ballot_bytes: ballot_item_bytes(m.proof_profile),
            }),
            result: report.result.as_ref(),
            ballots: self.inner.ballots(),
            needs_recount: report.lacks_recount()
                && report.checks.iter().all(|c| c.status == Status::Passed),
        })
    }

    /// What the list says about the N_e of the voter's link: 64 hex digits in a BabyBear⁴ election, 120 in a
    /// BabyBear⁸ one; the other length is a link of another election.
    pub fn own(&self, nullifier: &str) -> Js<String> {
        let own = self
            .inner
            .own_ballot_hex(nullifier)
            .map_err(|_| JsError::new("bad_link"))?;
        json(&own.map_or(OwnView::Unknown, OwnView::from))
    }

    /// The same for a receipt file; the server's signature on it is checked first.
    #[wasm_bindgen(js_name = ownReceipt)]
    pub fn own_receipt(&self, file: &[u8]) -> Js<String> {
        match self.inner.own_receipt(file) {
            Ok(own) => json(&OwnView::from(own)),
            Err(f) => match f.problem {
                Problem::Depends => json(&OwnView::Unknown),
                Problem::BadSignature => Err(JsError::new("receipt_signature")),
                Problem::Mismatch => Err(JsError::new("receipt_election")),
                _ => Err(JsError::new("receipt_malformed")),
            },
        }
    }

    /// Downloads and verifies every counted ballot's own proof.
    pub async fn recount(&self, on_event: Function) {
        let check = self.inner.count(&observer(&on_event)).await;
        *self.recount.borrow_mut() = Some(check);
    }
}
