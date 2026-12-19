// SPDX-License-Identifier: MIT OR Apache-2.0

//! One anonymous request through the relay: padded, encrypted to the gateway's checked key, and the
//! answer decrypted (RFC 9458, `crates/ohttp`).
//!
//! The relay sees the device's address and a request of fixed size (one bucket in a BabyBear⁴ election, two in a
//! BabyBear⁸ one, whatever the request is); the gateway sees the request and the relay's address. An [`Exchange`] is used once: a retry is a new encryption, so two tries of the same
//! request look unrelated to the relay.

use zkv_ohttp::{ClientResponse, KeyConfig, SymmetricSuite, encapsulate, padding};

use crate::device::Outgoing;
use crate::error::{Error, Result};

/// An encrypted request waiting for its answer.
pub struct Exchange {
    /// What goes to the relay (`POST /v1/ohttp`).
    body: Vec<u8>,
    /// What decrypts the answer; taken by [`Exchange::open`].
    response: Option<ClientResponse>,
}

/// The service's answer as the gateway passed it on.
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Exchange {
    /// Encrypts `request` to `gateway`, which the device checked under the administration's signature,
    /// padded to the buckets of its election's profile.
    pub fn seal(gateway: &KeyConfig, request: &Outgoing) -> Result<Self> {
        let padded = padding::encode_request_padded(
            request.target.authority(),
            request.path,
            &request.json,
            request.buckets,
        )
        .map_err(|_| Error::Ohttp)?;
        let (body, response) =
            encapsulate(gateway, SymmetricSuite::DEFAULT, &padded).map_err(|_| Error::Ohttp)?;
        Ok(Self {
            body,
            response: Some(response),
        })
    }

    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Decrypts the answer. Fails if it is not the gateway's answer to this very request.
    pub fn open(&mut self, encrypted: &[u8]) -> Result<Answer> {
        let response = self.response.take().ok_or(Error::WrongStep)?;
        let inner = response
            .decapsulate(encrypted)
            .and_then(|plain| padding::decode_response(&plain))
            .map_err(|_| Error::Ohttp)?;
        Ok(Answer {
            status: inner.status,
            body: inner.body,
        })
    }
}
