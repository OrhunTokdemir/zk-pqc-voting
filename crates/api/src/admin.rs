// SPDX-License-Identifier: MIT OR Apache-2.0

//! Admin API (docs/decisions.md, "Faz 10"): what the administration's tool (`admin-cli`) and the panel
//! exchange with `admin-api`.
//!
//! **Every signature is made by the administration's tool**, on the administration's own computer: the
//! private key reaches neither this API nor a browser. The panel prepares (drafts) and shows; the tool
//! fetches what is to be signed, checks it, signs it and sends it to e-Devlet and the voting server, whose
//! endpoints check the signature themselves ([`PublishElectionRequest`], [`crate::voting`]).
//!
//! **Login.** The tool signs a question of the server ([`ChallengeResponse`] → [`AdminLoginRequest`]) and
//! gets a token that works once and for two minutes ([`AdminLoginResponse`]). Whoever presents it first
//! ([`SessionRequest`]: the browser that opens the tool's link, or the tool itself) gets the session
//! cookie.
//!
//! Amounts of money are decimal strings in the chain's smallest unit (wei, lamports, winc): they do not fit
//! JavaScript's numbers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zkv_core::ElectionId;
use zkv_core::manifest::{Manifest, NamedAddress, Schedule, SignedManifest, VoterCriteria};
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{ElectionResult, Signed};
use zkv_pq_crypto::mldsa::{PublicKey, Signature};

use crate::ImageBytes;
use crate::images::CandidateImage;
use crate::voting::{ElectionPhase, Publication};

/// Random bytes the server issues for one login.
pub const CHALLENGE_LEN: usize = 32;
/// The session cookie's name. It is `HttpOnly`, `Secure` and `SameSite=Strict`.
pub const SESSION_COOKIE: &str = "zkv_admin";
/// A panel that refreshes its screens by itself sends this header (any value) with those requests: they do
/// not count as use of the session, so an open tab that nobody looks at still times out.
pub const BACKGROUND_HEADER: &str = "x-zkv-background";
/// The panel's address with the one-use token, as `admin-cli panel` prints it: `<panel>/#login=<token>`.
/// The part after `#` is never sent to a server.
pub const LOGIN_FRAGMENT: &str = "#login=";

/// Body of a `POST` that says nothing more than its path (`challenge`, `logout`, `discard`, `requeue`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmptyRequest {
    pub v: u16,
}

impl Default for EmptyRequest {
    fn default() -> Self {
        Self {
            v: crate::API_VERSION,
        }
    }
}

// --- Login -------------------------------------------------------------------------------------------

/// `POST /v1/admin/challenge`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeResponse {
    pub v: u16,
    /// Lowercase hex of [`CHALLENGE_LEN`] random bytes; single use, short-lived.
    pub challenge: String,
}

/// `POST /v1/admin/login`: the challenge's text signed under [`zkv_core::domains::ADMIN_LOGIN`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdminLoginRequest {
    pub v: u16,
    pub public_key: PublicKey,
    pub challenge: String,
    pub signature: Signature,
}

/// The one-use token a session is opened with. `Debug` does not print it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminLoginResponse {
    pub v: u16,
    /// Lowercase hex, 32 random bytes.
    pub token: String,
    /// Seconds it is valid for.
    pub expires_in: u64,
}

/// `POST /v1/admin/session`: the token of an [`AdminLoginResponse`]. Success sets the session cookie and
/// answers [`SessionInfo`]; the token is then used up. `Debug` does not print it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionRequest {
    pub v: u16,
    pub token: String,
}

macro_rules! no_token_in_debug {
    ($($name:ident),*) => {$(
        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
no_token_in_debug!(AdminLoginResponse, SessionRequest);

/// `GET /v1/admin/session`: the session of the request's cookie.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub v: u16,
    /// SHA-256 of the administration's public key, lowercase hex (the fingerprint of [`KeyFingerprints`]).
    pub admin_key: String,
    /// When the session ends at the latest (Unix seconds).
    pub expires_at: u64,
    /// Seconds without use after which it ends earlier.
    pub idle_seconds: u64,
}

// --- Drafts ------------------------------------------------------------------------------------------

/// `POST /v1/admin/drafts`: what the administration decides about a new election (the panel's wizard). The
/// server adds the rest of the manifest from its settings: a random election id, the networks, contracts
/// and accounts, BabyBear⁴'s group size and the three public keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftRequest {
    pub v: u16,
    pub name: String,
    /// In ballot order; they get the numbers 1, 2, ….
    pub candidates: Vec<DraftCandidate>,
    pub blank_vote: bool,
    pub voter_criteria: VoterCriteria,
    pub schedule: Schedule,
    /// Depth of the two trees: 2^depth voters at most.
    pub tree_depth: u8,
    /// The proof profile the manifest will sign. Left out, BabyBear⁴ (what every draft was before the
    /// second profile).
    #[serde(default)]
    pub proof_profile: DraftProfile,
}

/// The proof profile a draft asks for (docs/decisions.md, "Faz 11b"). Only the kind: BabyBear⁴'s group size
/// is the server's setting, the one its aggregator runs with, so a panel cannot ask for a size nobody
/// aggregates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DraftProfile {
    /// BabyBear⁴ ballot proofs, aggregated in groups.
    #[default]
    #[serde(rename = "babybear4")]
    BabyBear4,
    /// BabyBear⁸ ballot proofs, each verified on its own at the count.
    #[serde(rename = "babybear8")]
    BabyBear8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DraftCandidate {
    pub name: String,
    pub description: String,
    pub image: Option<ImageBytes>,
}

/// Answer of `POST /v1/admin/drafts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftCreated {
    pub v: u16,
    pub election_id: ElectionId,
}

/// `GET /v1/admin/drafts/{election_id}`: exactly what the administration's tool checks, shows and signs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    pub v: u16,
    pub manifest: Manifest,
    pub images: Vec<CandidateImage>,
}

/// `GET /v1/admin/drafts`: the drafts that are not published yet, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftList {
    pub v: u16,
    pub drafts: Vec<DraftSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DraftSummary {
    pub election_id: ElectionId,
    pub name: String,
    pub schedule: Schedule,
    /// Unix seconds.
    pub created_at: u64,
}

// --- Elections ---------------------------------------------------------------------------------------

/// A step the election does not pass without the administration's signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignatureGate {
    /// What is to be signed does not exist yet.
    NotReady,
    /// It waits for the signature.
    Waiting,
    Signed,
}

/// The two gates after publication (the manifest itself is the first one: an election exists only with a
/// signed manifest).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Gates {
    pub voting_root: SignatureGate,
    pub result: SignatureGate,
}

/// One election of `GET /v1/admin/elections`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionSummary {
    pub election_id: ElectionId,
    pub name: String,
    pub phase: ElectionPhase,
    /// The announced schedule.
    pub schedule: Schedule,
    /// The earlier end of the preparation, if the administration signed one.
    pub preparation_end: Option<u64>,
    pub gates: Gates,
}

/// `GET /v1/admin/elections`: the elections whose voting ends last first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionSummaries {
    pub v: u16,
    pub elections: Vec<ElectionSummary>,
}

/// How many commitments or ballots are undecided, accepted (counted) and rejected by reason.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionCounts {
    pub pending: u64,
    pub accepted: u64,
    pub rejected: BTreeMap<String, u64>,
}

/// `GET /v1/admin/elections/{election_id}`. Counts only; nothing here belongs to one voter, and votes per
/// candidate are not in it at all ([`TallyResponse`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionDetail {
    pub v: u16,
    pub manifest: Manifest,
    pub phase: ElectionPhase,
    /// The earlier end of the preparation, if the administration signed one.
    pub preparation_end: Option<u64>,
    pub gates: Gates,
    /// Leaves of e-Devlet's eligibility tree, once it is in.
    pub eligible: Option<u32>,
    /// Accepted commitments are the voters who are prepared.
    pub commitments: SubmissionCounts,
    pub ballots: SubmissionCounts,
    pub publication: Publication,
    /// What its result may spend on Sepolia. `None` until its first write there, and on every other network.
    pub spending: Option<SpendingLimit>,
}

/// An election's spending limit on Sepolia (docs/decisions.md, "Sepolia harcama sınırı"). The writes stop
/// before they would pass it and wait for an approval, here or on the terminal. Amounts are wei as decimal
/// text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpendingLimit {
    /// Allowed in total so far.
    pub limit_wei: String,
    /// Fees of its recorded Sepolia transactions.
    pub spent_wei: String,
    /// Only while the write waits for an approval: what the remaining writes are estimated to cost.
    pub needed_wei: Option<String>,
    /// How much one approval adds (`SEPOLIA_BUDGET_ETH`).
    pub step_wei: String,
}

/// `GET /v1/admin/elections/{election_id}/progress`: what the services do with the election, for the panel's live
/// view (docs/decisions.md, "Panelde canlı izleme"). Times, fixed words and totals, all of them from the work that
/// follows the closing or of the administration's own items; nothing about a voter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElectionProgress {
    pub v: u16,
    /// The database's time now (Unix seconds), so that "since when" does not depend on the reader's clock.
    pub now: u64,
    /// The newest notes, newest first.
    pub entries: Vec<ProgressEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressEntry {
    pub id: i64,
    /// Unix seconds.
    pub at: u64,
    /// Which work: `arweave`, `count` or `ethereum` (`zkv_db::progress::Step`).
    pub step: String,
    /// What happened: a fixed word (`zkv_db::progress::event`).
    pub event: String,
    /// For the uploads: the kind of Arweave item.
    pub item: Option<String>,
    /// "`done` of `total`", where the step can be counted; both or neither.
    pub done: Option<u32>,
    pub total: Option<u32>,
}

/// `POST /v1/admin/elections/{election_id}/allow-spending`: raises the limit by one step, and the waiting
/// write goes on. **409** when the limit is no longer the one the person saw, or no write waits: one approval
/// counts once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowSpendingRequest {
    pub v: u16,
    /// [`SpendingLimit::limit_wei`] as it was shown.
    pub limit_wei: String,
}

/// `GET /v1/admin/elections/{election_id}/tally`. **403 until the election is closed**: nobody sees numbers
/// per candidate while people still vote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TallyResponse {
    pub v: u16,
    /// Counted from the database, per choice in manifest order (the blank vote last, if offered). Unofficial:
    /// no proof and no signature stands behind these numbers.
    pub unofficial: Vec<u64>,
    /// The official result, signed by the administration after its checks: proven by the aggregate proof in
    /// BabyBear⁴, recounted ballot by ballot in BabyBear⁸ (the same JSON fields; the receipt commitment is 64
    /// or 120 hex characters).
    pub signed: Option<SignedResult>,
    /// The survey's totals, once the result is final. The voting server's word: not part of the result.
    pub survey: Option<SurveyCounts>,
}

/// A signed result of either proof profile, as the panel gets it.
pub type SignedResult = crate::wide::Profiled<
    Signed<ElectionResult>,
    Signed<zkv_core::statement::wide::ElectionResult>,
>;

/// How many owners of counted ballots confirmed or disputed them (`crate::voting::SurveyRequest`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurveyCounts {
    pub confirm: u64,
    pub dispute: u64,
}

/// `GET /v1/admin/elections/{election_id}/result-files`: the aggregator's result folder, which the
/// administration's tool downloads and verifies before it signs. Each file is at `…/result-files/{name}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultFiles {
    pub v: u16,
    /// Ascending by name.
    pub files: Vec<ResultFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultFile {
    /// Path inside the folder ([`is_result_file_name`]).
    pub name: String,
    pub size: u64,
}

/// Whether `name` is a path a result folder may hold: `file.ext` or `folder/file.ext`, of lowercase
/// letters, digits and `-`, with the extension `bin` or `json`. The server lists only such files, and the
/// tool writes only such files, whatever the server sends: no name leads out of the folder.
pub fn is_result_file_name(name: &str) -> bool {
    let word = |s: &str| {
        !s.is_empty()
            && s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let (folder, file) = match name.split_once('/') {
        Some((folder, file)) => (Some(folder), file),
        None => (None, name),
    };
    folder.is_none_or(word)
        && file
            .split_once('.')
            .is_some_and(|(stem, ext)| word(stem) && matches!(ext, "bin" | "json"))
}

// --- Jobs --------------------------------------------------------------------------------------------

/// `GET /v1/admin/jobs/failed`: jobs that failed as often as allowed and wait for a decision
/// (`POST /v1/admin/jobs/{id}/requeue` gives one its attempts back). Nothing about a voter: a verification
/// job is shown with its election only.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedJobs {
    pub v: u16,
    pub jobs: Vec<FailedJob>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailedJob {
    pub id: i64,
    /// `verify_commitment`, `verify_ballot`, `arweave_upload`, `aggregate` or `chain_write`.
    pub kind: String,
    pub election_id: Option<ElectionId>,
    pub attempts: u32,
    /// The last failure: a fixed word.
    pub last_error: Option<String>,
}

// --- Election report ---------------------------------------------------------------------------------

/// `GET /v1/admin/elections/{election_id}/report`: the election's open report (docs/decisions.md, "Faz 12":
/// shown in the panel and exported, not published on Arweave). Counts and what publishing cost; nothing that
/// belongs to one voter and no time. Amounts are decimal text (wei and winc exceed 2^53); the panel turns
/// them into ETH, Turbo credits and USD with `rates`, which the export keeps, so the same report gives the
/// same tables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElectionReport {
    pub v: u16,
    pub election_id: ElectionId,
    pub phase: ElectionPhase,
    pub eligible: Option<u32>,
    pub commitments: SubmissionCounts,
    pub ballots: SubmissionCounts,
    /// Every recorded Ethereum transaction of the election, in the order they were mined.
    pub transactions: Vec<ReportTransaction>,
    /// Arweave uploads by item kind.
    pub uploads: Vec<ReportUploads>,
    pub totals: ReportTotals,
    pub rates: UsdRates,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportTransaction {
    /// `anvil`, `sepolia` or `mainnet`.
    pub profile: String,
    /// `register`, `sstore2_write`, `nullifiers_record`, `nullifiers_close`, …
    pub kind: String,
    /// `0x` and 64 hex digits.
    pub hash: String,
    pub gas_used: u64,
    /// The effective gas price, in wei.
    pub gas_price_wei: String,
    pub fee_wei: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportUploads {
    /// `manifest`, `ballot-proof`, …
    pub kind: String,
    pub items: u64,
    /// Of `items`, those on Arweave.
    pub uploaded: u64,
    /// Of `uploaded`, those uploaded before costs were recorded: their bytes and credits are not in the sums.
    pub unrecorded: u64,
    pub bytes: String,
    pub winc: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportTotals {
    pub transactions: u64,
    pub gas: String,
    pub fee_wei: String,
    pub upload_bytes: String,
    pub winc: String,
}

/// Where a USD rate came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateSource {
    /// Read from the public price service when the report was made.
    Live,
    /// The project's fixed value of `local_date` (the service could not be read, or live rates are off): an
    /// estimate.
    Local,
}

/// USD rates of the report (docs/decisions.md, "Harcamaların USD karşılığı").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsdRates {
    /// USD per ETH.
    pub eth_usd: f64,
    pub eth_source: RateSource,
    /// USD per Turbo credit (10^12 winc).
    pub credit_usd: f64,
    pub credit_source: RateSource,
    /// When the live rates were read (Unix seconds); absent when both are local.
    pub read_at: Option<u64>,
    /// The day the local values were read (`YYYY-MM-DD`).
    pub local_date: String,
}

// --- Wallets and keys --------------------------------------------------------------------------------

/// `GET /v1/admin/wallets`: public information about the accounts that pay for publishing. The services that
/// use them report the addresses; admin-api reads the balances by address. No key, and no address of a node
/// or provider (those can hold an API key), is ever in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletsResponse {
    pub v: u16,
    pub eth_profile: EthProfile,
    pub arweave_profile: ArweaveProfile,
    pub wallets: Vec<Wallet>,
    /// The contracts' addresses; empty if none is configured for this network.
    pub contracts: Vec<NamedAddress>,
    /// The Ethereum node's current gas price in wei; absent if the node cannot be reached.
    pub gas_price: Option<String>,
    /// The institution's latest transactions with the contracts, newest first.
    pub transactions: Vec<WalletTransaction>,
    /// When the balances were read (Unix seconds): at most 30 s ago.
    pub read_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallet {
    /// Who uses it: `chain_writer` or `arweave_writer`.
    pub role: String,
    /// `ethereum`, `solana` or `arweave`.
    pub chain: String,
    pub profile: String,
    pub address: String,
    /// In the chain's smallest unit; absent if it cannot be read (or does not matter on this network).
    pub balance: Option<String>,
    /// Turbo upload credit in winc, as the service that uses the wallet reported it.
    pub credit: Option<String>,
    /// Transactions sent so far (Ethereum).
    pub nonce: Option<u64>,
    /// The balance or the credit is below the configured warning level.
    pub low: bool,
    /// When the service reported the address and the credit (Unix seconds).
    pub reported_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WalletTransaction {
    /// `0x` and 64 hex digits.
    pub hash: String,
    pub block: u64,
    pub election_id: Option<ElectionId>,
    /// Gas used × price, in wei; absent if the receipt cannot be read.
    pub fee: Option<String>,
}

/// `GET /v1/admin/keys`: SHA-256 fingerprints (lowercase hex) of the public keys, to compare with what the
/// key holders publish.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyFingerprints {
    pub v: u16,
    pub admin: String,
    pub e_devlet: String,
    pub server: String,
    /// The OHTTP gateway's signed key configuration; absent if the gateway cannot be reached.
    pub ohttp: Option<OhttpFingerprint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OhttpFingerprint {
    /// SHA-256 of the key configuration, as `ohttp-gateway print-key-config` prints it.
    pub sha256: String,
    /// Devices refuse it after this time (Unix seconds).
    pub not_after: u64,
}

// --- Audit log ---------------------------------------------------------------------------------------

/// What of the audit log is asked for: `GET /v1/admin/audit?before=<id>&election_id=<hex>&action=<word>`,
/// each part optional. An unknown name or word is refused, so a mistyped filter never looks like "nothing
/// happened" or shows everything.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditQuery {
    /// Only entries older than this one.
    pub before: Option<i64>,
    /// Only entries about this election.
    pub election_id: Option<ElectionId>,
    /// Only this action (`zkv_db::audit::Action`).
    pub action: Option<String>,
}

impl AuditQuery {
    /// The request's path, written anew from the parsed parts. `None` if `action` is not a word of lowercase
    /// letters and `_`: nothing else of a request can get into the address this way.
    pub fn path(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(id) = self.before {
            parts.push(format!("before={id}"));
        }
        if let Some(election) = &self.election_id {
            parts.push(format!("election_id={}", election.to_hex()));
        }
        if let Some(action) = &self.action {
            let word = (1..=64).contains(&action.len())
                && action.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            parts.push(word.then(|| format!("action={action}"))?);
        }
        let question = if parts.is_empty() { "" } else { "?" };
        Some(format!("/v1/admin/audit{question}{}", parts.join("&")))
    }
}

/// `GET /v1/admin/audit` ([`AuditQuery`]): the administration's actions and the elections' phase changes,
/// newest first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditPage {
    pub v: u16,
    pub entries: Vec<AuditEntry>,
    /// More entries exist before the last one.
    pub more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: i64,
    /// Unix seconds.
    pub at: u64,
    /// SHA-256 of the acting administration's public key; absent for what the system did by itself.
    pub actor: Option<String>,
    /// A fixed word (`zkv_db::audit::Action`).
    pub action: String,
    pub election_id: Option<ElectionId>,
    pub detail: BTreeMap<String, String>,
}

// --- Publishing --------------------------------------------------------------------------------------

/// Publishing a signed manifest: the voting server's `POST /v1/elections`. The signature is the
/// authorization; the administration's tool sends it directly, not through the admin API.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishElectionRequest {
    pub v: u16,
    pub manifest: SignedManifest,
    /// The candidates' pictures: exactly those whose digests the manifest signs
    /// ([`crate::images::check_images`]). They come with the manifest, so no election is ever published
    /// without them.
    pub images: Vec<CandidateImage>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;
    use zkv_pq_crypto::mldsa::{Seed, SigningKey, verify};

    #[test]
    fn login_signature_round_trip() {
        let k = SigningKey::from_seed(&Seed::from_bytes([8; 32])).unwrap();
        let challenge = "00".repeat(CHALLENGE_LEN);
        let sig = k
            .sign(zkv_core::domains::ADMIN_LOGIN, challenge.as_bytes())
            .unwrap();
        let req = AdminLoginRequest {
            v: API_VERSION,
            public_key: k.public_key().clone(),
            challenge: challenge.clone(),
            signature: sig,
        };
        let back: AdminLoginRequest =
            serde_json::from_str(&serde_json::to_string(&req).unwrap()).unwrap();
        verify(
            &back.public_key,
            zkv_core::domains::ADMIN_LOGIN,
            back.challenge.as_bytes(),
            &back.signature,
        )
        .unwrap();
        assert!(
            verify(
                &back.public_key,
                zkv_core::domains::MANIFEST,
                back.challenge.as_bytes(),
                &back.signature
            )
            .is_err()
        );
    }

    #[test]
    fn an_audit_question_is_written_from_its_parts() {
        let election = ElectionId::from_bytes(&[5; 28]).unwrap();
        let all = AuditQuery {
            before: Some(7),
            election_id: Some(election),
            action: Some("sign_result".into()),
        };
        assert_eq!(AuditQuery::default().path().unwrap(), "/v1/admin/audit");
        assert_eq!(
            all.path().unwrap(),
            format!(
                "/v1/admin/audit?before=7&election_id={}&action=sign_result",
                election.to_hex()
            )
        );
        for bad in ["", "a&before=1", "a b", "Login", "a%26", "../x"] {
            let question = AuditQuery {
                action: Some(bad.into()),
                ..AuditQuery::default()
            };
            assert_eq!(question.path(), None, "{bad:?}");
        }
    }

    #[test]
    fn tokens_are_not_printed() {
        let token = "ab".repeat(32);
        let link = AdminLoginResponse {
            v: API_VERSION,
            token: token.clone(),
            expires_in: 120,
        };
        let open = SessionRequest {
            v: API_VERSION,
            token: token.clone(),
        };
        assert!(!format!("{link:?}{open:?}").contains(&token));
    }

    #[test]
    fn result_file_names_stay_in_the_folder() {
        for ok in [
            "manifest.bin",
            "election.json",
            "final.bin",
            "nullifiers.bin",
            "groups/group-0.bin",
            "merges/merge-1-0.json",
        ] {
            assert!(is_result_file_name(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            "/etc/passwd",
            "../manifest.bin",
            "groups/../../x.bin",
            "a/b/c.bin",
            "groups/",
            "groups//x.bin",
            "manifest",
            "manifest.",
            ".bin",
            "manifest.bin.sh",
            "manifest.sh",
            "Manifest.bin",
            "c:\\x.bin",
            "a\0.bin",
            "x .bin",
            &format!("{}.bin", "a".repeat(65)),
        ] {
            assert!(!is_result_file_name(bad), "{bad:?}");
        }
    }
}
