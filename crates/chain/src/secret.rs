// SPDX-License-Identifier: MIT OR Apache-2.0

//! Secret strings and the redaction of RPC errors.
//!
//! A provider URL (Alchemy, Infura, …) carries its API key in the path or the query, and transport errors
//! print the URL they failed on (`error sending request for url (https://…/v2/<key>)`). Every RPC error is
//! therefore passed through a [`Redactor`] built from the URL before it is shown anywhere.

use core::fmt;

use alloy::transports::http::reqwest::Url;
use zeroize::Zeroizing;

/// What a redacted part of a message is replaced with.
pub const REDACTED: &str = "<redacted>";

/// A secret string: the memory is wiped on drop and `Debug` never shows the value.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(Zeroizing::new(value.into()))
    }

    /// The value, for the one place that needs it (the HTTP client, the signer).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// Removes every trace of one URL from messages.
#[derive(Clone, Default)]
pub struct Redactor {
    /// Text to cut out, longest first (so a part of a longer needle is not replaced before the whole).
    needles: Vec<Zeroizing<String>>,
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Redactor")
    }
}

/// Parts shorter than this are not secret on their own (`v2`, `rpc`, a port number) and replacing them
/// everywhere would make messages unreadable.
const MIN_PART: usize = 6;

impl Redactor {
    /// Everything that could reveal `url`: the URL as given and as normalized, its path and query, each
    /// long path segment and query value, and any user name or password in it.
    pub fn for_url(url: &str) -> Self {
        let mut needles: Vec<String> = vec![url.to_owned(), url.trim_end_matches('/').to_owned()];
        if let Ok(u) = Url::parse(url) {
            needles.push(u.as_str().to_owned());
            let origin = u.origin().ascii_serialization();
            if let Some(tail) = u.as_str().strip_prefix(origin.as_str()) {
                needles.push(tail.to_owned());
            }
            if let Some(segments) = u.path_segments() {
                needles.extend(segments.map(str::to_owned));
            }
            needles.extend(u.query_pairs().map(|(_, v)| v.into_owned()));
            needles.push(u.username().to_owned());
            needles.extend(u.password().map(str::to_owned));
        }
        needles.retain(|n| n.len() >= MIN_PART);
        needles.sort_by_key(|n| core::cmp::Reverse(n.len()));
        needles.dedup();
        Self {
            needles: needles.into_iter().map(Zeroizing::new).collect(),
        }
    }

    /// `text` with every needle replaced by [`REDACTED`].
    pub fn clean(&self, text: &str) -> String {
        let mut out = text.to_owned();
        for n in &self.needles {
            if out.contains(n.as_str()) {
                out = out.replace(n.as_str(), REDACTED);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_hides_the_value() {
        let s = Secret::new("0xdeadbeefdeadbeef");
        assert_eq!(format!("{s:?}"), "Secret(<redacted>)");
        assert_eq!(s.expose(), "0xdeadbeefdeadbeef");
    }

    #[test]
    fn redacts_the_url_its_key_and_its_normalized_form() {
        // A made-up key, built at run time so no key-like literal sits in the source.
        let key: String = (0..20u8).map(|i| char::from(b'a' + (i * 7) % 26)).collect();
        let key = key.as_str();
        let r = Redactor::for_url(&format!("https://eth-sepolia.example.invalid/v2/{key}"));
        let msg = format!(
            "error sending request for url (https://eth-sepolia.example.invalid/v2/{key}): timed out; \
             key again: {key}"
        );
        let clean = r.clean(&msg);
        assert!(!clean.contains(key), "{clean}");
        assert!(clean.contains("timed out"));

        let q = Redactor::for_url(&format!("https://rpc.example.invalid/?apikey={key}"));
        assert!(
            !q.clean(&format!("GET https://rpc.example.invalid/?apikey={key}"))
                .contains(key)
        );

        let u = Redactor::for_url("https://user:pa55word-secret@rpc.example.invalid");
        assert!(
            !u.clean("auth failed for pa55word-secret")
                .contains("pa55word-secret")
        );
    }

    #[test]
    fn short_parts_are_left_alone() {
        let r = Redactor::for_url("http://127.0.0.1:8545");
        assert_eq!(r.clean("rpc v2 error"), "rpc v2 error");
        assert_eq!(
            r.clean("connect http://127.0.0.1:8545 refused"),
            "connect <redacted> refused"
        );
    }
}
