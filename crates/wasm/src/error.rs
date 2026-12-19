// SPDX-License-Identifier: MIT OR Apache-2.0

//! What can go wrong on the voter's device.
//!
//! Every error is a fixed code (`wrong_pin`, `untrusted_manifest`, ...). The code is all that reaches
//! JavaScript: the screens translate it, and no error carries a value (s, K, C_e, N_e, a PIN, a vote).

use zkv_api::{ClientCheckError, ErrorCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    // --- PIN and recovery phrase ---
    #[error("pin_too_short")]
    PinTooShort,
    #[error("pin_too_long")]
    PinTooLong,
    /// One repeated character or a run such as 12345678.
    #[error("pin_too_simple")]
    PinTooSimple,
    /// The record does not open with this PIN (or it was altered: the two look the same).
    #[error("wrong_pin")]
    WrongPin,
    /// The stored record is damaged, or not one this version could have written.
    #[error("bad_record")]
    BadRecord,
    /// The stored record is of an older local format (docs/decisions.md, "Cihazın yerel kaydı, sürüm 3"): the
    /// voter restores from the 24 words.
    #[error("old_record")]
    OldRecord,
    /// Not 24 words.
    #[error("phrase_length")]
    PhraseLength,
    /// A word that is not in the BIP-39 English list.
    #[error("phrase_word")]
    PhraseWord,
    /// Every word is known but the checksum does not match: a wrong or swapped word.
    #[error("phrase_checksum")]
    PhraseChecksum,

    // --- State of the device ---
    /// There is no unlocked secret.
    #[error("locked")]
    Locked,
    /// There is a secret already; replacing it must be asked for.
    #[error("secret_exists")]
    SecretExists,
    /// The step does not belong here (e.g. sending a ballot that was not proved).
    #[error("wrong_step")]
    WrongStep,
    #[error("unknown_election")]
    UnknownElection,
    #[error("invalid_vote")]
    InvalidVote,

    // --- Answers that failed a check ---
    /// The built-in keys are unusable.
    #[error("bad_anchor")]
    BadAnchor,
    /// Not signed by the administration, invalid, or naming another e-Devlet key than the built-in one.
    #[error("untrusted_manifest")]
    UntrustedManifest,
    /// Another manifest than the one this device saw first for the same election.
    #[error("changed_manifest")]
    ChangedManifest,
    #[error("untrusted_ohttp_keys")]
    UntrustedOhttpKeys,
    #[error("expired_ohttp_keys")]
    ExpiredOhttpKeys,
    /// The gateway's keys were not fetched yet.
    #[error("no_ohttp_keys")]
    NoOhttpKeys,
    /// The answer is not what the API describes.
    #[error("malformed_answer")]
    MalformedAnswer,
    #[error("bad_signature")]
    BadSignature,
    /// A genuine signature, but on another value than this device's.
    #[error("wrong_value")]
    WrongValue,
    #[error("wrong_tree")]
    WrongTree,
    /// This device's K is not in the eligibility tree.
    #[error("not_eligible")]
    NotEligible,
    /// This device's C_e is not in the voting tree.
    #[error("not_in_voting_tree")]
    NotInVotingTree,

    // --- Operations ---
    #[error("proof_failed")]
    ProofFailed,
    /// Encrypting a request or decrypting its answer failed.
    #[error("ohttp_failed")]
    Ohttp,
    /// The random number generator or WebCrypto failed.
    #[error("crypto_failed")]
    Crypto,

    // --- The server said no ---
    #[error("server_bad_request")]
    ServerBadRequest,
    #[error("server_unauthorized")]
    ServerUnauthorized,
    #[error("server_forbidden")]
    ServerForbidden,
    #[error("server_not_found")]
    ServerNotFound,
    #[error("server_conflict")]
    ServerConflict,
    #[error("server_wrong_phase")]
    ServerWrongPhase,
    #[error("server_rate_limited")]
    ServerRateLimited,
    #[error("server_unavailable")]
    ServerUnavailable,
}

pub type Result<T> = core::result::Result<T, Error>;

impl From<ClientCheckError> for Error {
    fn from(e: ClientCheckError) -> Self {
        match e {
            ClientCheckError::BadSignature => Self::BadSignature,
            ClientCheckError::WrongValue | ClientCheckError::WrongFingerprint => Self::WrongValue,
            ClientCheckError::Missing => Self::MalformedAnswer,
            ClientCheckError::WrongTree => Self::WrongTree,
            ClientCheckError::Expired => Self::ExpiredOhttpKeys,
        }
    }
}

impl From<ErrorCode> for Error {
    fn from(code: ErrorCode) -> Self {
        match code {
            ErrorCode::BadRequest | ErrorCode::UnsupportedVersion | ErrorCode::PayloadTooLarge => {
                Self::ServerBadRequest
            }
            ErrorCode::Unauthorized => Self::ServerUnauthorized,
            ErrorCode::Forbidden => Self::ServerForbidden,
            ErrorCode::NotFound => Self::ServerNotFound,
            ErrorCode::Conflict => Self::ServerConflict,
            ErrorCode::WrongPhase => Self::ServerWrongPhase,
            ErrorCode::RateLimited => Self::ServerRateLimited,
            ErrorCode::Unavailable | ErrorCode::Internal => Self::ServerUnavailable,
        }
    }
}
