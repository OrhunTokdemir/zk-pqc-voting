// SPDX-License-Identifier: MIT OR Apache-2.0

//! The recovery phrase (docs/decisions.md, "Faz 9", S9.1): the 32 bytes of s as 24 words of the BIP-39
//! English list, and back.
//!
//! s itself is the BIP-39 *entropy*: 256 bits and an 8-bit SHA-256 checksum make 24 words of 11 bits. The
//! second half of BIP-39 (PBKDF2 from the words to a wallet seed) is not used, so the words and s are
//! two spellings of the same value.

use bip39::{Language, Mnemonic};
use zeroize::{Zeroize, Zeroizing};
use zkv_core::Secret;

use crate::error::{Error, Result};

/// Words in a phrase.
pub const WORDS: usize = 24;

/// The 24 words of `secret`, separated by single spaces. Shown to the voter on request only.
pub fn to_words(secret: &Secret) -> Result<Zeroizing<String>> {
    let phrase = Mnemonic::from_entropy_in(Language::English, secret.expose_bytes())
        .map_err(|_| Error::Crypto)?;
    let mut text = Zeroizing::new(String::with_capacity(WORDS * 9));
    for (i, word) in phrase.words().enumerate() {
        if i > 0 {
            text.push(' ');
        }
        text.push_str(word);
    }
    Ok(text)
}

/// The secret behind 24 typed words: any spacing, upper or lower case. Says whether the length, a word or
/// the checksum is wrong, so the voter knows what to look for.
pub fn from_words(typed: &str) -> Result<Secret> {
    let text = Zeroizing::new(typed.to_lowercase());
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() != WORDS {
        return Err(Error::PhraseLength);
    }
    if words
        .iter()
        .any(|w| Language::English.find_word(w).is_none())
    {
        return Err(Error::PhraseWord);
    }
    let joined = Zeroizing::new(words.join(" "));
    let phrase = Mnemonic::parse_in_normalized(Language::English, &joined)
        .map_err(|_| Error::PhraseChecksum)?;
    let (mut entropy, len) = phrase.to_entropy_array();
    let secret = <[u8; 32]>::try_from(&entropy[..len])
        .map(Secret::from_bytes)
        .map_err(|_| Error::PhraseLength);
    entropy.zeroize();
    secret
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 256-bit English vectors of the BIP-39 reference (github.com/trezor/python-mnemonic,
    /// vectors.json): (entropy, words).
    const VECTORS: [(&str, &str); 6] = [
        (
            "0000000000000000000000000000000000000000000000000000000000000000",
            "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art",
        ),
        (
            "7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f7f",
            "legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title",
        ),
        (
            "8080808080808080808080808080808080808080808080808080808080808080",
            "letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic bless",
        ),
        (
            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
            "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo vote",
        ),
        (
            "68a79eaca2324873eacc50cb9c6eca8cc68ea5d936f98787c60c7ebc74e6ce7c",
            "hamster diagram private dutch cause delay private meat slide toddler razor book happy fancy gospel tennis maple dilemma loan word shrug inflict delay length",
        ),
        (
            "f585c11aec520db57dd353c69554b21a89b20fb0650966fa0a9d6f74fd989d8f",
            "void come effort suffer camp survey warrior heavy shoot primary clutch crush open amazing screen patrol group space point ten exist slush involve unfold",
        ),
    ];

    fn seed(hex_text: &str) -> [u8; 32] {
        hex::decode(hex_text).unwrap().try_into().unwrap()
    }

    #[test]
    fn reference_vectors_both_ways() {
        for (entropy, words) in VECTORS {
            let secret = Secret::from_bytes(seed(entropy));
            assert_eq!(to_words(&secret).unwrap().as_str(), words);
            assert_eq!(from_words(words).unwrap().expose_bytes(), &seed(entropy));
        }
    }

    #[test]
    fn random_secrets_survive_the_round_trip_however_they_are_typed() {
        for _ in 0..50 {
            let secret = Secret::random().unwrap();
            let words = to_words(&secret).unwrap();
            assert_eq!(words.split(' ').count(), WORDS);
            let typed = format!("  {}\n", words.to_uppercase().replace(' ', " \t\n "));
            assert_eq!(
                from_words(&typed).unwrap().expose_bytes(),
                secret.expose_bytes()
            );
        }
    }

    #[test]
    fn the_kind_of_mistake_is_told() {
        let words = VECTORS[4].1;
        let code = |text: &str| from_words(text).err().unwrap();
        assert_eq!(code(""), Error::PhraseLength);
        assert_eq!(code(words.rsplit_once(' ').unwrap().0), Error::PhraseLength);
        assert_eq!(code(&format!("{words} zoo")), Error::PhraseLength);
        assert_eq!(code(&words.replace("hamster", "hamstr")), Error::PhraseWord);
        // Two neighbouring words swapped: every word is known, the checksum is not.
        assert_eq!(
            code(&words.replace("hamster diagram", "diagram hamster")),
            Error::PhraseChecksum
        );
        // A 12-word phrase is valid BIP-39 but not one of ours.
        assert_eq!(
            code(&format!("{}about", "abandon ".repeat(11))),
            Error::PhraseLength
        );
    }
}
