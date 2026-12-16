// SPDX-License-Identifier: MIT OR Apache-2.0

//! The PIN that protects the device's record (docs/decisions.md, "Faz 9", "PIN kuralları").
//!
//! The PIN is the only thing between a copied record and s: whoever copies the browser's storage can try
//! PINs at home, where no counter of ours runs. So the length has a floor, the first PINs anyone would
//! try are refused, and each try costs an Argon2id run well above the OWASP minimum.

use zkv_pq_crypto::kdf::Argon2Params;

use crate::error::{Error, Result};

/// Fewest characters (digits, letters or a sentence).
pub const MIN_CHARS: usize = 8;
/// Most bytes accepted; far more than anyone types.
pub const MAX_BYTES: usize = 256;

/// Argon2id of a new record: 64 MiB, 3 passes, 1 lane.
pub const MEMORY_KIB: u32 = 64 * 1024;
pub const ITERATIONS: u32 = 3;
pub const PARALLELISM: u32 = 1;

/// The cost of a new record. An existing record names its own ([`crate::vault`]).
pub fn params() -> Argon2Params {
    Argon2Params::new(MEMORY_KIB, ITERATIONS, PARALLELISM).expect("above the OWASP minimum")
}

/// Whether `pin` may protect a record. Applied when a PIN is chosen, not when a record is opened.
pub fn check(pin: &str) -> Result<()> {
    if pin.len() > MAX_BYTES {
        return Err(Error::PinTooLong);
    }
    let chars: Vec<char> = pin.chars().collect();
    if chars.len() < MIN_CHARS {
        return Err(Error::PinTooShort);
    }
    // One character repeated (11111111), or a run up or down (12345678, 87654321, abcdefgh). Digits wrap
    // around as on a keyboard row: 1234567890, 67890123.
    let step = |a: char, b: char| -> i64 { i64::from(u32::from(b)) - i64::from(u32::from(a)) };
    let wraps = |a: char, b: char, by: i64| match by {
        1 => (a, b) == ('9', '0'),
        -1 => (a, b) == ('0', '9'),
        _ => false,
    };
    let run = |by: i64| {
        chars
            .windows(2)
            .all(|w| step(w[0], w[1]) == by || wraps(w[0], w[1], by))
    };
    if [0, 1, -1].into_iter().any(run) {
        return Err(Error::PinTooSimple);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_and_simple_patterns() {
        for pin in ["", "1234567", "kısa", "şşşşşşş"] {
            assert_eq!(check(pin), Err(Error::PinTooShort), "{pin}");
        }
        for pin in [
            "11111111",
            "aaaaaaaaaaaa",
            "12345678",
            "1234567890",
            "67890123",
            "87654321",
            "09876543",
            "abcdefgh",
            "hgfedcba",
        ] {
            assert_eq!(check(pin), Err(Error::PinTooSimple), "{pin}");
        }
        assert_eq!(check(&"a1".repeat(129)), Err(Error::PinTooLong));
        // Characters are counted, not bytes; sentences are welcome.
        for pin in ["28461937", "çığlık42", "mavi bir bisiklet", "1234567 "] {
            assert_eq!(check(pin), Ok(()), "{pin}");
        }
    }

    #[test]
    fn the_cost_is_above_the_owasp_minimum() {
        let p = params();
        assert_eq!(
            (p.memory_kib(), p.iterations(), p.parallelism()),
            (65_536, 3, 1)
        );
    }
}
