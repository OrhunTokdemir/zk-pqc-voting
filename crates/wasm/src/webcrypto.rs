// SPDX-License-Identifier: MIT OR Apache-2.0

//! AES-256-GCM from the browser's WebCrypto (docs/decisions.md: "AES-256-GCM: WebCrypto (tarayıcı)"),
//! called from Rust so that neither the key nor the plaintext is handled by JavaScript code.
//!
//! The key becomes a non-extractable `CryptoKey`; its raw bytes are erased right after. WebCrypto returns
//! the plaintext in a buffer of the JavaScript heap, which is copied here and overwritten.

use js_sys::{Object, Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Crypto, CryptoKey, SubtleCrypto};
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::vault::{NONCE_LEN, TAG_LEN};

/// `crypto.subtle` of the worker, the page or Node. Missing outside a secure context (plain HTTP on
/// another host than localhost).
fn subtle() -> Result<SubtleCrypto> {
    Reflect::get(&js_sys::global(), &"crypto".into())
        .ok()
        .and_then(|c| {
            // `dyn_into` would need the class of the right realm; Node's and the browser's both duck-type.
            (!c.is_undefined()).then(|| c.unchecked_into::<Crypto>())
        })
        .map(|c| c.subtle())
        .filter(|s| !s.is_undefined())
        .ok_or(Error::Crypto)
}

fn set(object: &Object, key: &str, value: &JsValue) -> Result<()> {
    Reflect::set(object, &key.into(), value)
        .map(drop)
        .map_err(|_| Error::Crypto)
}

/// `{ name: 'AES-GCM', iv, additionalData, tagLength: 128 }`
fn algorithm(nonce: &[u8; NONCE_LEN], aad: &[u8]) -> Result<Object> {
    let a = Object::new();
    set(&a, "name", &"AES-GCM".into())?;
    set(&a, "iv", &Uint8Array::from(&nonce[..]))?;
    set(&a, "additionalData", &Uint8Array::from(aad))?;
    set(&a, "tagLength", &JsValue::from(8 * TAG_LEN as u32))?;
    Ok(a)
}

/// An AES-256-GCM key inside WebCrypto.
#[derive(Clone)]
pub struct AesKey(CryptoKey);

impl AesKey {
    pub async fn import(raw: &[u8; 32]) -> Result<Self> {
        let usages = js_sys::Array::of2(&"encrypt".into(), &"decrypt".into());
        let bytes = Uint8Array::from(&raw[..]);
        let promise = subtle()?
            .import_key_with_str("raw", &bytes, "AES-GCM", false, &usages)
            .map_err(|_| Error::Crypto)?;
        let key = JsFuture::from(promise).await;
        bytes.fill(0, 0, bytes.length());
        Ok(Self(key.map_err(|_| Error::Crypto)?.unchecked_into()))
    }

    /// `ciphertext ‖ tag`.
    pub async fn seal(
        &self,
        nonce: &[u8; NONCE_LEN],
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>> {
        // WebCrypto copies the input before it returns the promise, so the view into this module's
        // memory is not used later.
        let promise = subtle()?
            .encrypt_with_object_and_u8_array(&algorithm(nonce, aad)?, &self.0, plaintext)
            .map_err(|_| Error::Crypto)?;
        let sealed = JsFuture::from(promise).await.map_err(|_| Error::Crypto)?;
        Ok(Uint8Array::new(&sealed).to_vec())
    }

    /// The plaintext, or `None` if the key, the nonce, the ciphertext or `aad` is not the right one.
    pub async fn open(
        &self,
        nonce: &[u8; NONCE_LEN],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let promise = subtle()?
            .decrypt_with_object_and_u8_array(&algorithm(nonce, aad)?, &self.0, ciphertext)
            .map_err(|_| Error::Crypto)?;
        let Ok(opened) = JsFuture::from(promise).await else {
            return Ok(None);
        };
        let buffer = Uint8Array::new(&opened);
        let plaintext = Zeroizing::new(buffer.to_vec());
        buffer.fill(0, 0, buffer.length());
        Ok(Some(plaintext))
    }
}
