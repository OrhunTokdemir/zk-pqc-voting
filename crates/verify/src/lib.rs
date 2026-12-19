// SPDX-License-Identifier: MIT OR Apache-2.0

//! Independent verification of an election from its public records alone (docs/decisions.md, "Faz 11"):
//! the Arweave items (`zkv_api::publication`) and the institution's records on Ethereum. No service of the
//! election is asked anything; they may all be switched off.
//!
//! The crate has no network code. The caller gives it a [`Transport`]: the command line tool
//! (`apps/verifier-cli`) and the web page (`apps/verifier-web`, through `wasm32`) run exactly these checks
//! over their own HTTP.
//!
//! # What is trusted
//!
//! Only the administration's ML-DSA key, which the caller pins. It signs the manifest, and the manifest
//! names everything else: e-Devlet's and the server's keys, the Arweave publisher, the chain, the contracts
//! and the institution's Ethereum account. The Arweave gateway and the Ethereum node are not trusted: they
//! can withhold records (then a check is [`Status::Unchecked`], never passed), but whatever they invent
//! fails a signature, a digest or a proof.
//!
//! # What a voter asks stays on the device
//!
//! No request contains an N_e. Every download is of a whole election's records, and a voter's own ballot is
//! looked up locally ([`Verification::own_ballot`]). What a gateway does see: the election id, which its
//! records cannot be found without.
//!
//! # Two proof profiles
//!
//! The signed manifest names the election's proof profile (docs/proof-profiles.md), and every record is read
//! as that profile's:
//!
//! - **BabyBear⁴ + aggregation:** the result packet on Ethereum carries one aggregate proof for all ballots
//!   ([`CheckId::FinalProof`], native builds); the recount of every ballot's own proof is optional and
//!   recommended (the aggregate proof's in-circuit verifier waits for an upstream fix, Plonky3-recursion
//!   PR #484).
//! - **BabyBear⁸:** there is no aggregate proof. Ethereum holds the signed result without a proof
//!   (`zkv_core::ResultPacket`) and the SHA-256 of each N_e; the ballots are proven only by their own proofs on
//!   Arweave. The recount is therefore **required**: without it the verdict is never [`Verdict::Valid`]
//!   ([`Report::recount_required`]).

pub mod arweave;
mod election;
pub mod ethereum;
#[cfg(feature = "aggregation")]
mod final_proof;

pub use election::{Own, Verification};

use core::fmt;
use core::future::Future;

use serde::Serialize;
use zkv_core::ElectionId;
use zkv_core::manifest::{Manifest, ProofProfile};
use zkv_core::statement::{ElectionResult, wide};

/// The caller's HTTP. Each method answers with the body of a successful response, or with a message that says
/// what went wrong **without the address**: an Ethereum node's URL can contain an access key.
pub trait Transport {
    /// `POST <arweave gateway>/graphql` with this JSON body.
    fn graphql(&self, body: &str) -> impl Future<Output = Result<Vec<u8>, String>>;
    /// `GET <arweave gateway>/<id>`: the data item's bytes.
    fn item(&self, id: &str) -> impl Future<Output = Result<Vec<u8>, String>>;
    /// `POST <ethereum node>` with this JSON-RPC body.
    fn rpc(&self, body: &str) -> impl Future<Output = Result<Vec<u8>, String>>;
}

/// The checks, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum CheckId {
    /// A manifest of this election, signed by the pinned administration key and published by the account it
    /// names.
    Manifest,
    /// e-Devlet signed the tree of eligible voters, and its leaves give the signed root.
    EligibilityTree,
    /// The administration's order to end the preparation early fits the manifest (only if there is one).
    PreparationEnd,
    /// The administration signed the voting tree; every commitment in it has e-Devlet's permit.
    VotingTree,
    /// The list of counted ballots: this election's, sorted, no N_e twice, every vote on the ballot.
    BallotList,
    /// The institution's record on Ethereum is whole, and the copy on Arweave is the same.
    EthereumPacket,
    /// The administration signed the result, and the published list and trees give the same numbers and the
    /// same receipt commitment.
    Result,
    /// The N_e recorded on Ethereum are exactly the list's.
    EthereumNullifiers,
    /// The final aggregate proof (native builds only; BabyBear⁴ elections only).
    FinalProof,
    /// Every counted ballot's own proof (required in a BabyBear⁸ election).
    Recount,
}

impl CheckId {
    /// What the check says, in English (the web page has its own texts, in two languages).
    pub const fn title(self) -> &'static str {
        match self {
            Self::Manifest => "manifest signed by the trusted administration key",
            Self::EligibilityTree => "tree of eligible voters signed by e-Devlet",
            Self::PreparationEnd => "order to end the preparation early fits the manifest",
            Self::VotingTree => "voting tree signed, every commitment permitted by e-Devlet",
            Self::BallotList => "list of counted ballots is well formed, nobody twice",
            Self::EthereumPacket => "result packet on Ethereum, the same as on Arweave",
            Self::Result => "signed result equals the published list and trees",
            Self::EthereumNullifiers => "N_e recorded on Ethereum are the list's",
            Self::FinalProof => "final aggregate proof proves this result",
            Self::Recount => "full recount: every counted ballot's proof",
        }
    }
}

/// How a check ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    Passed,
    /// The records were read and are wrong.
    Failed,
    /// The records could not be read, so nothing is known.
    Unchecked,
}

/// Why a check did not pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Problem {
    /// The gateway or the node did not answer, or not with an answer.
    Unreachable,
    /// There is no such record (yet), or it is withheld.
    NotFound,
    /// The Ethereum node is on another chain than the manifest names.
    OtherChain,
    /// Needs a record whose own check did not pass.
    Depends,
    /// A signature is not the expected key's.
    BadSignature,
    /// Not the format it claims.
    Malformed,
    /// Two published values that must be equal differ.
    Mismatch,
    /// Two different records where there can be only one.
    Conflict,
    /// A proof does not verify.
    InvalidProof,
}

impl Problem {
    /// Whether the records are wrong, or only could not be read.
    pub const fn status(self) -> Status {
        match self {
            Self::Unreachable | Self::NotFound | Self::OtherChain | Self::Depends => {
                Status::Unchecked
            }
            Self::BadSignature
            | Self::Malformed
            | Self::Mismatch
            | Self::Conflict
            | Self::InvalidProof => Status::Failed,
        }
    }
}

/// A [`Problem`] with its technical detail (English; names no address and no N_e).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub problem: Problem,
    pub detail: String,
}

impl Fault {
    pub fn new(problem: Problem, detail: impl Into<String>) -> Self {
        Self {
            problem,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail)
    }
}

/// One finished check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Check {
    pub id: CheckId,
    pub status: Status,
    /// Set exactly when the check did not pass.
    pub problem: Option<Problem>,
    /// What was checked (numbers), or what is wrong.
    pub detail: String,
}

impl Check {
    fn of(id: CheckId, outcome: Result<String, Fault>) -> Self {
        match outcome {
            Ok(detail) => Self {
                id,
                status: Status::Passed,
                problem: None,
                detail,
            },
            Err(f) => Self {
                id,
                status: f.problem.status(),
                problem: Some(f.problem),
                detail: f.detail,
            },
        }
    }
}

/// What all checks together say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Every check that ran passed.
    Valid,
    /// At least one record is wrong.
    Invalid,
    /// Nothing is wrong, but something could not be read.
    Incomplete,
}

/// What the administration's signed result says, in either profile: the numbers, and the receipt commitment in
/// hex (32 bytes in a BabyBear⁴ election, 60 in a BabyBear⁸ one). In JSON it has the fields and values of the
/// signed statement itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub election_id: ElectionId,
    /// Votes per choice, in manifest order (the blank vote last, if allowed).
    pub tally: Vec<u32>,
    pub eligible: u32,
    pub commitments: u32,
    pub valid_ballots: u32,
    pub receipt_commitment: String,
}

impl From<&ElectionResult> for Outcome {
    fn from(r: &ElectionResult) -> Self {
        Self {
            election_id: r.election_id,
            tally: r.tally.clone(),
            eligible: r.eligible,
            commitments: r.commitments,
            valid_ballots: r.valid_ballots,
            receipt_commitment: r.receipt_commitment.to_hex(),
        }
    }
}

impl From<&wide::ElectionResult> for Outcome {
    fn from(r: &wide::ElectionResult) -> Self {
        Self {
            election_id: r.election_id,
            tally: r.tally.clone(),
            eligible: r.eligible,
            commitments: r.commitments,
            valid_ballots: r.valid_ballots,
            receipt_commitment: r.receipt_commitment.to_hex(),
        }
    }
}

/// About how many bytes a recount downloads per counted ballot (its published `ballot-proof` item, measured:
/// docs/proof-profiles.md), so that a page can say how much a recount costs before it starts one.
pub const fn ballot_item_bytes(profile: ProofProfile) -> usize {
    match profile {
        ProofProfile::BabyBear4 { .. } => BABYBEAR4_BALLOT_ITEM_BYTES,
        ProofProfile::BabyBear8 => BABYBEAR8_BALLOT_ITEM_BYTES,
    }
}
/// A BabyBear⁴ ballot's published item: at most 122,710 bytes measured (docs/proof-profiles.md, "Ayrı ispatların
/// boyutu"; `apps/devtool/examples/proof_sizes.rs`).
const BABYBEAR4_BALLOT_ITEM_BYTES: usize = 123_000;
/// A BabyBear⁸ ballot's published item: at most 404,547 bytes measured (same).
const BABYBEAR8_BALLOT_ITEM_BYTES: usize = 405_000;

/// The checks so far and what they established.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub checks: Vec<Check>,
    /// Set once its signature verified.
    pub manifest: Option<Manifest>,
    /// Set once [`CheckId::Result`] passed.
    pub result: Option<Outcome>,
}

impl Report {
    /// Every check that ran passed, and in a BabyBear⁸ election the recount was one of them
    /// ([`Self::recount_required`]); a recount that is still missing leaves the verdict
    /// [`Verdict::Incomplete`].
    pub fn verdict(&self) -> Verdict {
        let any = |s| self.checks.iter().any(|c| c.status == s);
        if any(Status::Failed) {
            Verdict::Invalid
        } else if any(Status::Unchecked) || self.checks.is_empty() || self.lacks_recount() {
            Verdict::Incomplete
        } else {
            Verdict::Valid
        }
    }

    /// Whether the ballots of this election are proven only by the recount: a BabyBear⁸ election has no
    /// aggregate proof, so without [`CheckId::Recount`] nothing has checked that its ballots are valid.
    pub fn recount_required(&self) -> bool {
        self.manifest
            .as_ref()
            .is_some_and(|m| m.proof_profile.group_size().is_none())
    }

    /// The recount is required and has not run (yet).
    pub fn lacks_recount(&self) -> bool {
        self.recount_required() && self.check(CheckId::Recount).is_none()
    }

    pub fn check(&self, id: CheckId) -> Option<&Check> {
        self.checks.iter().find(|c| c.id == id)
    }

    /// Adds a check; one that ran before is replaced (a page may retry).
    pub fn add(&mut self, check: Check) {
        match self.checks.iter_mut().find(|c| c.id == check.id) {
            Some(old) => *old = check,
            None => self.checks.push(check),
        }
    }
}

/// What is happening, for the person waiting.
#[derive(Clone, Debug)]
pub enum Event<'a> {
    Started(CheckId),
    /// Records downloaded and checked so far, of a check that takes many.
    Progress {
        id: CheckId,
        done: usize,
        total: usize,
    },
    Finished(&'a Check),
}

/// Where the events go.
pub type Observer<'a> = &'a dyn Fn(Event<'_>);

#[cfg(test)]
mod tests {
    use super::*;

    fn check(id: CheckId, problem: Option<Problem>) -> Check {
        Check::of(
            id,
            problem.map_or(Ok(String::new()), |p| Err(Fault::new(p, ""))),
        )
    }

    #[test]
    fn what_could_not_be_read_is_never_valid_and_never_hides_what_is_wrong() {
        let mut r = Report::default();
        assert_eq!(r.verdict(), Verdict::Incomplete, "nothing was checked");
        r.add(check(CheckId::Manifest, None));
        assert_eq!(r.verdict(), Verdict::Valid);
        r.add(check(CheckId::Recount, Some(Problem::Unreachable)));
        assert_eq!(r.verdict(), Verdict::Incomplete);
        r.add(check(CheckId::BallotList, Some(Problem::Mismatch)));
        assert_eq!(r.verdict(), Verdict::Invalid);
        // A retry replaces the earlier answer.
        r.add(check(CheckId::BallotList, None));
        r.add(check(CheckId::Recount, None));
        assert_eq!((r.verdict(), r.checks.len()), (Verdict::Valid, 3));
    }
}
