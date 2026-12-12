// SPDX-License-Identifier: MIT OR Apache-2.0

//! Request handling shared by the services' HTTP APIs (docs/decisions.md, "Faz 5", "Ortak HTTP kodu"):
//!
//! - [`guard`]: the gate every request passes before a handler (Origin and content type, no cookies or
//!   credentials on anonymous listeners, `no-store` and `nosniff` on every answer).
//! - [`error`]: the error answer ([`zkv_api::ApiError`] with its status), fixed messages only.
//! - [`limiter`]: per-address token buckets, in memory only.
//! - [`peers`]: which addresses may send voter requests (the OHTTP gateway), and their limits.
//! - [`parse_body`]: strict JSON parsing with the API version check.

pub mod error;
pub mod guard;
pub mod limiter;
pub mod peers;

use serde::de::DeserializeOwned;

use self::error::{AppError, AppResult};

/// Parses a JSON body strictly (the request types refuse unknown fields) and checks its API version.
/// Every parse failure gets the same fixed answer: nothing of the input is echoed back.
pub fn parse_body<T: DeserializeOwned>(body: &[u8], version: impl Fn(&T) -> u16) -> AppResult<T> {
    let value: T = serde_json::from_slice(body).map_err(|_| AppError::malformed())?;
    zkv_api::check_version(version(&value))?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zkv_api::ErrorCode;

    #[derive(Debug, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Body {
        v: u16,
        #[allow(dead_code)]
        x: u8,
    }

    #[test]
    fn strict_bodies_and_versions() {
        let ok = parse_body(br#"{"v":1,"x":2}"#, |b: &Body| b.v);
        assert!(ok.is_ok());
        let unknown = parse_body(br#"{"v":1,"x":2,"y":3}"#, |b: &Body| b.v).unwrap_err();
        assert_eq!(unknown.body.code, ErrorCode::BadRequest);
        // The fixed message does not repeat any of the input.
        let bad = parse_body(br#"{"v":1,"x":"SECRET"}"#, |b: &Body| b.v).unwrap_err();
        assert!(!bad.body.message.contains("SECRET"));
        let version = parse_body(br#"{"v":9,"x":2}"#, |b: &Body| b.v).unwrap_err();
        assert_eq!(version.body.code, ErrorCode::UnsupportedVersion);
    }
}
