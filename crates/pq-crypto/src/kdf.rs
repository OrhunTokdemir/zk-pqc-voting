// SPDX-License-Identifier: MIT OR Apache-2.0

//! Argon2id (RFC 9106) key derivation from a password or PIN.
//!
//! The OWASP minimum (m = 19 MiB, t = 2, p = 1) is a floor: weaker parameters are refused, stronger
//! ones are allowed. The output is a 256-bit key, e.g. for AES-256-GCM.

use zeroize::Zeroizing;

use crate::Error;

/// OWASP minimum memory cost (KiB).
pub const OWASP_MIN_MEMORY_KIB: u32 = 19_456;
/// OWASP minimum iterations at that memory cost.
pub const OWASP_MIN_ITERATIONS: u32 = 2;
/// Minimum degree of parallelism.
pub const MIN_PARALLELISM: u32 = 1;
/// Shortest salt accepted (RFC 9106 recommends 16 bytes).
pub const MIN_SALT_LEN: usize = 16;
/// Length of the derived key.
pub const KEY_LEN: usize = 32;

/// Argon2id cost parameters, never below the OWASP minimum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Argon2Params {
    memory_kib: u32,
    iterations: u32,
    parallelism: u32,
}

impl Argon2Params {
    /// The OWASP minimum itself.
    pub const OWASP_MIN: Self = Self {
        memory_kib: OWASP_MIN_MEMORY_KIB,
        iterations: OWASP_MIN_ITERATIONS,
        parallelism: MIN_PARALLELISM,
    };

    /// Parameters at or above the OWASP minimum.
    pub fn new(memory_kib: u32, iterations: u32, parallelism: u32) -> Result<Self, Error> {
        if memory_kib < OWASP_MIN_MEMORY_KIB
            || iterations < OWASP_MIN_ITERATIONS
            || parallelism < MIN_PARALLELISM
        {
            return Err(Error::WeakArgon2Params);
        }
        // Argon2 itself needs at least 8 KiB per lane.
        if u64::from(memory_kib) < 8 * u64::from(parallelism) {
            return Err(Error::WeakArgon2Params);
        }
        Ok(Self {
            memory_kib,
            iterations,
            parallelism,
        })
    }

    pub const fn memory_kib(&self) -> u32 {
        self.memory_kib
    }

    pub const fn iterations(&self) -> u32 {
        self.iterations
    }

    pub const fn parallelism(&self) -> u32 {
        self.parallelism
    }
}

/// Derive a 256-bit key with Argon2id (version 0x13).
pub fn derive_key(
    params: &Argon2Params,
    password: &[u8],
    salt: &[u8],
) -> Result<Zeroizing<[u8; KEY_LEN]>, Error> {
    if salt.len() < MIN_SALT_LEN {
        return Err(Error::ShortSalt { min: MIN_SALT_LEN });
    }
    let p = argon2::Params::new(
        params.memory_kib,
        params.iterations,
        params.parallelism,
        Some(KEY_LEN),
    )
    .map_err(|_| Error::Argon2)?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, p);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon
        .hash_password_into(password, salt, key.as_mut())
        .map_err(|_| Error::Argon2)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SALT: &[u8; 16] = b"0123456789abcdef";

    #[test]
    fn rejects_parameters_below_the_owasp_minimum() {
        assert_eq!(
            Argon2Params::new(19_455, 2, 1),
            Err(Error::WeakArgon2Params)
        );
        assert_eq!(
            Argon2Params::new(19_456, 1, 1),
            Err(Error::WeakArgon2Params)
        );
        assert_eq!(
            Argon2Params::new(19_456, 2, 0),
            Err(Error::WeakArgon2Params)
        );
        assert_eq!(Argon2Params::new(19_456, 2, 1), Ok(Argon2Params::OWASP_MIN));
        assert!(Argon2Params::new(65_536, 3, 4).is_ok());
    }

    #[test]
    fn rejects_short_salts() {
        let r = derive_key(&Argon2Params::OWASP_MIN, b"pin", &SALT[..15]);
        assert_eq!(r.err(), Some(Error::ShortSalt { min: 16 }));
    }

    #[test]
    fn deterministic_and_sensitive_to_every_input() {
        let p = Argon2Params::OWASP_MIN;
        let k = derive_key(&p, b"123456", SALT).unwrap();
        assert_eq!(*k, *derive_key(&p, b"123456", SALT).unwrap());
        assert_ne!(*k, *derive_key(&p, b"123457", SALT).unwrap());
        assert_ne!(*k, *derive_key(&p, b"123456", b"0123456789abcdeF").unwrap());
        let p2 = Argon2Params::new(OWASP_MIN_MEMORY_KIB, 3, 1).unwrap();
        assert_ne!(*k, *derive_key(&p2, b"123456", SALT).unwrap());
    }
}
