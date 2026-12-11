// SPDX-License-Identifier: MIT OR Apache-2.0

//! ML-DSA-65 (FIPS 204), pure mode, empty context.
//!
//! Every signed message is `u8 len ‖ domain ‖ message` ([`domain_message`]), where `domain` is a
//! protocol label such as `zk-pqc-voting/v1/manifest`. A signature made for one domain does not
//! verify for another.
//!
//! - `aws-lc` feature: [`SigningKey`] (keys from a 32-byte seed, FIPS 204 `ML-DSA.KeyGen_internal`) and
//!   verification.
//! - `libcrux` feature: verification only. With both features, [`verify`] uses aws-lc-rs; the
//!   explicit [`aws`] and [`libcrux`] modules let tests compare the two.

use core::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use serde::de::{self, Deserializer, Visitor};
use serde::{Deserialize, Serialize, Serializer};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::Error;

#[cfg(feature = "aws-lc")]
pub mod aws;
#[cfg(feature = "libcrux")]
pub mod libcrux;
#[cfg(test)]
mod tests;

#[cfg(feature = "aws-lc")]
pub use aws::SigningKey;

/// Public key length (FIPS 204, ML-DSA-65).
pub const PUBLIC_KEY_LEN: usize = 1952;
/// Signature length (FIPS 204, ML-DSA-65).
pub const SIGNATURE_LEN: usize = 3309;
/// Key-generation seed length (ξ in FIPS 204).
pub const SEED_LEN: usize = 32;
/// Longest domain label.
pub const MAX_DOMAIN_LEN: usize = 255;

/// `u8 len ‖ domain ‖ message`. The domain is 1..=255 printable ASCII bytes.
pub fn domain_message(domain: &str, message: &[u8]) -> Result<Vec<u8>, Error> {
    let d = domain.as_bytes();
    if d.is_empty() || d.len() > MAX_DOMAIN_LEN || !d.iter().all(u8::is_ascii_graphic) {
        return Err(Error::Domain);
    }
    let mut m = Vec::with_capacity(1 + d.len() + message.len());
    m.push(d.len() as u8);
    m.extend_from_slice(d);
    m.extend_from_slice(message);
    Ok(m)
}

/// Verify `sig` over `domain_message(domain, message)`.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify(
    pk: &PublicKey,
    domain: &str,
    message: &[u8],
    sig: &Signature,
) -> Result<(), Error> {
    let m = domain_message(domain, message)?;
    #[cfg(feature = "aws-lc")]
    {
        aws::verify_raw(pk, &m, sig)
    }
    #[cfg(not(feature = "aws-lc"))]
    {
        libcrux::verify_raw(pk, &m, sig)
    }
}

/// 32-byte key-generation seed. Zeroized on drop; never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Seed([u8; SEED_LEN]);

impl Seed {
    pub fn from_bytes(bytes: [u8; SEED_LEN]) -> Self {
        Self(bytes)
    }

    pub fn from_slice(bytes: &[u8]) -> Result<Self, Error> {
        let arr: [u8; SEED_LEN] = bytes.try_into().map_err(|_| Error::Length {
            what: "ML-DSA seed",
            expected: SEED_LEN,
            got: bytes.len(),
        })?;
        Ok(Self(arr))
    }

    /// A fresh seed from the operating system's generator.
    #[cfg(feature = "aws-lc")]
    pub fn generate() -> Result<Self, Error> {
        let mut s = [0u8; SEED_LEN];
        aws_lc_rs::rand::fill(&mut s).map_err(|_| Error::Rng)?;
        Ok(Self(s))
    }

    #[cfg_attr(not(any(feature = "aws-lc", test)), allow(dead_code))]
    pub(crate) fn as_bytes(&self) -> &[u8; SEED_LEN] {
        &self.0
    }
}

impl fmt::Debug for Seed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Seed(..)")
    }
}

macro_rules! fixed_bytes {
    ($name:ident, $len:expr, $what:literal) => {
        #[doc = concat!($what, ": exactly ", stringify!($len), " bytes. JSON: base64; binary formats: bytes.")]
        #[derive(Clone, PartialEq, Eq, Hash)]
        pub struct $name(Box<[u8; $len]>);

        impl $name {
            pub const LEN: usize = $len;

            pub fn from_slice(bytes: &[u8]) -> Result<Self, Error> {
                let boxed: Box<[u8]> = bytes.into();
                boxed.try_into().map(Self).map_err(|_| Error::Length {
                    what: $what,
                    expected: $len,
                    got: bytes.len(),
                })
            }

            pub fn as_bytes(&self) -> &[u8; $len] {
                &self.0
            }

            pub fn to_base64(&self) -> String {
                B64.encode(self.0.as_slice())
            }

            pub fn from_base64(s: &str) -> Result<Self, Error> {
                let bytes = B64.decode(s).map_err(|_| Error::Encoding { what: $what })?;
                Self::from_slice(&bytes)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "("))?;
                for b in &self.0[..8] {
                    write!(f, "{b:02x}")?;
                }
                f.write_str("…)")
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                if s.is_human_readable() {
                    s.serialize_str(&self.to_base64())
                } else {
                    s.serialize_bytes(self.0.as_slice())
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                struct V;
                impl<'de> Visitor<'de> for V {
                    type Value = $name;

                    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                        write!(f, concat!($what, " ({} bytes, base64 in text formats)"), $len)
                    }

                    fn visit_str<E: de::Error>(self, v: &str) -> Result<$name, E> {
                        $name::from_base64(v).map_err(E::custom)
                    }

                    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<$name, E> {
                        $name::from_slice(v).map_err(E::custom)
                    }

                    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<$name, A::Error> {
                        let mut v = Vec::with_capacity($len);
                        while let Some(b) = seq.next_element::<u8>()? {
                            if v.len() == $len {
                                return Err(de::Error::invalid_length(v.len() + 1, &self));
                            }
                            v.push(b);
                        }
                        $name::from_slice(&v).map_err(de::Error::custom)
                    }
                }
                if d.is_human_readable() {
                    d.deserialize_str(V)
                } else {
                    d.deserialize_bytes(V)
                }
            }
        }
    };
}

fixed_bytes!(PublicKey, 1952, "ML-DSA-65 public key");
fixed_bytes!(Signature, 3309, "ML-DSA-65 signature");

const _: () = assert!(PublicKey::LEN == PUBLIC_KEY_LEN && Signature::LEN == SIGNATURE_LEN);
