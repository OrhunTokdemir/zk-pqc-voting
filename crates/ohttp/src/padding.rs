// SPDX-License-Identifier: MIT OR Apache-2.0

//! The request and answer inside the encryption: binary HTTP (RFC 9292, known-length form) padded with
//! zero bytes to a fixed size (RFC 9292 §3.8), and the sizes the relay may see (docs/decisions.md,
//! "Faz 6", "Dolgu").
//!
//! **Why fixed sizes.** The relay sees each voter's IP address and the size of what they send and get
//! back. Without padding a 200-byte status query and a 170 KB ballot look different, and a response's
//! size could tell "accepted" from "rejected". So every request is padded to a multiple of
//! [`REQUEST_BUCKET`] and every answer to a multiple of [`RESPONSE_BUCKET`]; in normal use that is exactly
//! one bucket each, whatever the request was.
//!
//! **The sizes.** A voter's proof is about 122 KB (docs/METRICS.md) and stays below 200 KB; in a JSON body
//! it is base64 (4/3 of it), plus a permit of about 4.6 KB: at most ≈ 272 KB. [`REQUEST_BUCKET`] is
//! 320 KiB, leaving room for a larger proof profile. Answers (receipt, permit, status, error) are at most
//! about 6 KB; [`RESPONSE_BUCKET`] is 16 KiB. The aggregate proofs (≈ 360–430 KB) never travel through the
//! relay: they are the same public bytes for everyone and are read directly. A test checks that the
//! largest real request fits one bucket, so a change of proof profile that breaks this is noticed.
//!
//! **The BabyBear⁸ profile** (docs/decisions.md, "Faz 11b"): its proofs are about 400 KB, ≈ 540 KB in a JSON
//! body, so they need two buckets. A device pads *every* request of such an election to
//! [`BABYBEAR8_REQUEST_BUCKETS`] ([`encode_request_padded`]): its status queries look like its ballots, as in
//! the other profile. The relay learns the profile, which the signed manifest makes public anyway. Two
//! buckets are whole buckets, so the relay and the gateway take them as they are.

use std::io::Cursor;

use bhttp::{Message, Mode, StatusCode};

use crate::response::HEADER_LEN;
use crate::suite::{Kem, SymmetricSuite};
use crate::{Error, Result};

/// Requests are padded to a multiple of this.
pub const REQUEST_BUCKET: usize = 320 * 1024;
/// Answers are padded to a multiple of this.
pub const RESPONSE_BUCKET: usize = 16 * 1024;
/// The largest request: 4 buckets (1.25 MiB), more than the services' 1 MiB body limit.
pub const MAX_REQUEST_BUCKETS: usize = 4;
/// The largest answer: 32 buckets (512 KiB).
pub const MAX_RESPONSE_BUCKETS: usize = 32;
/// Buckets of every request a device sends for a BabyBear⁸ election (640 KiB).
pub const BABYBEAR8_REQUEST_BUCKETS: usize = 2;

/// A request as the gateway forwards it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InnerRequest {
    pub method: String,
    pub scheme: String,
    /// The target's name (`voting`, `edevlet`); the gateway maps it to a configured address.
    pub authority: String,
    pub path: String,
    /// Every header field, lower-case names. The gateway refuses any but `content-type`.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// An answer as the device reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InnerResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// Encodes a JSON `POST` to `authority` and `path`, padded to [`REQUEST_BUCKET`]: the only request a
/// device sends.
pub fn encode_request(authority: &str, path: &str, json_body: &[u8]) -> Result<Vec<u8>> {
    encode_request_padded(authority, path, json_body, 1)
}

/// [`encode_request`], padded to at least `min_buckets` buckets: [`BABYBEAR8_REQUEST_BUCKETS`] for every
/// request of a BabyBear⁸ election.
pub fn encode_request_padded(
    authority: &str,
    path: &str,
    json_body: &[u8],
    min_buckets: usize,
) -> Result<Vec<u8>> {
    let request = InnerRequest {
        method: "POST".into(),
        scheme: "https".into(),
        authority: authority.into(),
        path: path.into(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: json_body.to_vec(),
    };
    pad(
        &request_message(&request),
        REQUEST_BUCKET,
        min_buckets,
        MAX_REQUEST_BUCKETS,
    )
}

/// Encodes any request, padded to [`REQUEST_BUCKET`] (the tests build requests a device would not
/// send, to check the gateway refuses them).
pub fn encode_inner_request(request: &InnerRequest) -> Result<Vec<u8>> {
    pad(
        &request_message(request),
        REQUEST_BUCKET,
        1,
        MAX_REQUEST_BUCKETS,
    )
}

fn request_message(request: &InnerRequest) -> Message {
    let mut m = Message::request(
        request.method.as_bytes().to_vec(),
        request.scheme.as_bytes().to_vec(),
        request.authority.as_bytes().to_vec(),
        request.path.as_bytes().to_vec(),
    );
    for (name, value) in &request.headers {
        m.put_header(name.as_str(), value.as_str());
    }
    m.write_content(&request.body);
    m
}

/// Encodes an answer, padded to [`RESPONSE_BUCKET`]. Informational (1xx) statuses are not answers.
pub fn encode_response(status: u16, content_type: Option<&str>, body: &[u8]) -> Result<Vec<u8>> {
    let status = StatusCode::try_from(status).map_err(|_| Error::Malformed)?;
    if status.informational() {
        return Err(Error::Malformed);
    }
    let mut m = Message::response(status);
    if let Some(ct) = content_type {
        m.put_header("content-type", ct);
    }
    m.write_content(body);
    pad(&m, RESPONSE_BUCKET, 1, MAX_RESPONSE_BUCKETS)
}

/// Decodes a padded request. Refuses any other size than whole buckets, the indeterminate-length form,
/// a response, and padding that is not all zeros.
pub fn decode_request(bytes: &[u8]) -> Result<InnerRequest> {
    let m = unpad(
        bytes,
        REQUEST_BUCKET,
        MAX_REQUEST_BUCKETS,
        KNOWN_LENGTH_REQUEST,
    )?;
    let control = m.control();
    let text = |b: Option<&[u8]>| -> Result<String> {
        let b = b.ok_or(Error::Malformed)?;
        String::from_utf8(b.to_vec()).map_err(|_| Error::Malformed)
    };
    Ok(InnerRequest {
        method: text(control.method())?,
        scheme: text(control.scheme())?,
        authority: text(control.authority())?,
        path: text(control.path())?,
        headers: fields(&m)?,
        body: m.content().to_vec(),
    })
}

/// Decodes a padded answer (same rules as [`decode_request`]).
pub fn decode_response(bytes: &[u8]) -> Result<InnerResponse> {
    let m = unpad(
        bytes,
        RESPONSE_BUCKET,
        MAX_RESPONSE_BUCKETS,
        KNOWN_LENGTH_RESPONSE,
    )?;
    let status = m.control().status().ok_or(Error::Malformed)?.code();
    let headers = fields(&m)?;
    let content_type = headers
        .iter()
        .find(|(n, _)| n == "content-type")
        .map(|(_, v)| v.clone());
    Ok(InnerResponse {
        status,
        content_type,
        body: m.content().to_vec(),
    })
}

/// Whether the relay may forward a request body of `len` bytes: the header, one KEM's `enc`, a whole
/// number of request buckets and the AEAD tag. Anything else did not come from a well-behaved device (and
/// would stand out to the relay anyway), so it is refused before it costs the gateway a decapsulation.
pub fn is_valid_request_len(len: usize) -> bool {
    Kem::ALL
        .into_iter()
        .any(|kem| (1..=MAX_REQUEST_BUCKETS).any(|n| len == encapsulated_request_len(kem, n)))
}

/// Size of an encapsulated request of `buckets` buckets with `kem` and the default suite.
pub fn encapsulated_request_len(kem: Kem, buckets: usize) -> usize {
    HEADER_LEN + kem.enc_len() + buckets * REQUEST_BUCKET + SymmetricSuite::DEFAULT.aead.tag_len()
}

/// Size of an encapsulated answer of `buckets` buckets with the default suite.
pub fn encapsulated_response_len(buckets: usize) -> usize {
    let s = SymmetricSuite::DEFAULT;
    s.response_nonce_len() + buckets * RESPONSE_BUCKET + s.aead.tag_len()
}

/// Whether the relay may pass back an answer of `len` bytes.
pub fn is_valid_response_len(len: usize) -> bool {
    (1..=MAX_RESPONSE_BUCKETS).any(|n| len == encapsulated_response_len(n))
}

/// The framing indicators of the known-length forms (RFC 9292 §3.2); the first byte of the message.
const KNOWN_LENGTH_REQUEST: u8 = 0;
const KNOWN_LENGTH_RESPONSE: u8 = 1;

/// The message, zero-padded to whole buckets: as few as it needs, but at least `min_buckets`.
fn pad(m: &Message, bucket: usize, min_buckets: usize, max_buckets: usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    m.write_bhttp(Mode::KnownLength, &mut out)
        .map_err(|_| Error::Malformed)?;
    let buckets = out.len().div_ceil(bucket).max(min_buckets.max(1));
    if buckets > max_buckets {
        return Err(Error::TooLarge);
    }
    out.resize(buckets * bucket, 0);
    Ok(out)
}

fn unpad(bytes: &[u8], bucket: usize, max_buckets: usize, framing: u8) -> Result<Message> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(bucket) {
        return Err(Error::Malformed);
    }
    if bytes.len() > bucket * max_buckets {
        return Err(Error::TooLarge);
    }
    if bytes[0] != framing {
        return Err(Error::Malformed);
    }
    let mut cursor = Cursor::new(bytes);
    let m = Message::read_bhttp(&mut cursor).map_err(|_| Error::Malformed)?;
    let used = usize::try_from(cursor.position()).map_err(|_| Error::Malformed)?;
    // Everything after the message must be padding: zero bytes only.
    if bytes
        .get(used..)
        .is_none_or(|rest| rest.iter().any(|&b| b != 0))
    {
        return Err(Error::Malformed);
    }
    // Trailers are never sent.
    if !m.trailer().is_empty() || !m.informational().is_empty() {
        return Err(Error::Malformed);
    }
    Ok(m)
}

fn fields(m: &Message) -> Result<Vec<(String, String)>> {
    m.header()
        .iter()
        .map(|f| {
            let name = String::from_utf8(f.name().to_vec()).map_err(|_| Error::Malformed)?;
            let value = String::from_utf8(f.value().to_vec()).map_err(|_| Error::Malformed)?;
            Ok((name.to_ascii_lowercase(), value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    /// A BabyBear⁸ election's requests: a status query and a ballot both take two buckets, and decode.
    #[test]
    fn babybear8_requests_take_two_buckets() {
        for body in [vec![b'{'; 200], vec![b'x'; 600_000]] {
            let padded = super::encode_request_padded(
                "voting",
                "/v1/ballots",
                &body,
                super::BABYBEAR8_REQUEST_BUCKETS,
            )
            .unwrap();
            assert_eq!(padded.len(), 2 * super::REQUEST_BUCKET);
            assert_eq!(super::decode_request(&padded).unwrap().body, body);
        }
    }

    use super::*;

    #[test]
    fn requests_and_answers_round_trip_at_fixed_sizes() {
        let small = encode_request("voting", "/v1/ballots/status", br#"{"v":1}"#).unwrap();
        let large = encode_request("voting", "/v1/ballots", &vec![b'a'; 270_000]).unwrap();
        assert_eq!(
            small.len(),
            REQUEST_BUCKET,
            "a status query is as large as a ballot"
        );
        assert_eq!(large.len(), REQUEST_BUCKET);
        let r = decode_request(&large).unwrap();
        assert_eq!(
            (r.method.as_str(), r.scheme.as_str(), r.authority.as_str()),
            ("POST", "https", "voting")
        );
        assert_eq!(r.path, "/v1/ballots");
        assert_eq!(
            r.headers,
            vec![("content-type".into(), "application/json".into())]
        );
        assert_eq!(r.body.len(), 270_000);
        // Any request round-trips through the general encoder.
        let mut get = r.clone();
        get.method = "GET".into();
        get.headers.push(("x-extra".into(), "1".into()));
        assert_eq!(
            decode_request(&encode_inner_request(&get).unwrap()).unwrap(),
            get
        );

        let ok =
            encode_response(200, Some("application/json"), br#"{"state":"verified"}"#).unwrap();
        let err = encode_response(409, None, b"").unwrap();
        assert_eq!((ok.len(), err.len()), (RESPONSE_BUCKET, RESPONSE_BUCKET));
        let a = decode_response(&ok).unwrap();
        assert_eq!(a.status, 200);
        assert_eq!(a.content_type.as_deref(), Some("application/json"));
        assert_eq!(a.body, br#"{"state":"verified"}"#);
        assert_eq!(decode_response(&err).unwrap().content_type, None);
    }

    #[test]
    fn oversize_messages_take_more_buckets_up_to_a_limit() {
        let two = encode_request("voting", "/x", &vec![1; REQUEST_BUCKET]).unwrap();
        assert_eq!(two.len(), 2 * REQUEST_BUCKET);
        assert!(decode_request(&two).is_ok());
        let too_big = vec![1; MAX_REQUEST_BUCKETS * REQUEST_BUCKET];
        assert_eq!(
            encode_request("voting", "/x", &too_big),
            Err(Error::TooLarge)
        );
        assert_eq!(
            encode_response(200, None, &vec![0; MAX_RESPONSE_BUCKETS * RESPONSE_BUCKET]),
            Err(Error::TooLarge)
        );
    }

    #[test]
    fn strict_padding_and_framing() {
        let ok = encode_request("voting", "/v1/ballots", b"{}").unwrap();
        // Not a whole number of buckets.
        assert_eq!(decode_request(&ok[..ok.len() - 1]), Err(Error::Malformed));
        // A non-zero byte in the padding.
        let mut dirty = ok.clone();
        *dirty.last_mut().unwrap() = 1;
        assert_eq!(decode_request(&dirty), Err(Error::Malformed));
        // A response where a request is expected, and the other way round.
        let answer = encode_response(200, None, b"").unwrap();
        assert!(decode_request(&answer).is_err());
        let mut as_response = vec![0u8; RESPONSE_BUCKET];
        as_response.copy_from_slice(&ok[..RESPONSE_BUCKET]);
        assert!(decode_response(&as_response).is_err());
        // The indeterminate-length form (framing indicator 2).
        let mut m = Message::request(
            b"POST".to_vec(),
            b"https".to_vec(),
            b"v".to_vec(),
            b"/".to_vec(),
        );
        m.write_content(b"{}");
        let mut indeterminate = Vec::new();
        m.write_bhttp(Mode::IndeterminateLength, &mut indeterminate)
            .unwrap();
        indeterminate.resize(REQUEST_BUCKET, 0);
        assert_eq!(decode_request(&indeterminate), Err(Error::Malformed));
        // 1xx is not an answer.
        assert!(encode_response(103, None, b"").is_err());
    }

    #[test]
    fn relay_size_rules() {
        for kem in Kem::ALL {
            assert!(is_valid_request_len(encapsulated_request_len(kem, 1)));
            assert!(is_valid_request_len(encapsulated_request_len(
                kem,
                MAX_REQUEST_BUCKETS
            )));
            assert!(!is_valid_request_len(encapsulated_request_len(kem, 1) + 1));
            assert!(!is_valid_request_len(encapsulated_request_len(
                kem,
                MAX_REQUEST_BUCKETS + 1
            )));
        }
        assert!(!is_valid_request_len(0));
        assert!(is_valid_response_len(encapsulated_response_len(1)));
        assert!(!is_valid_response_len(encapsulated_response_len(1) - 1));
        // X-Wing: 7 + 1,120 + 327,680 + 16.
        assert_eq!(encapsulated_request_len(Kem::XWing, 1), 328_823);
        assert_eq!(encapsulated_response_len(1), 32 + 16_384 + 16);
    }
}
