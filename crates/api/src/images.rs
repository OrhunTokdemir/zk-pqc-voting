// SPDX-License-Identifier: MIT OR Apache-2.0

//! The candidates' pictures (docs/decisions.md, "Aday resmi" and "Faz 10").
//!
//! The manifest signs the SHA-256 digest of each picture; the bytes come from the voting server and are
//! checked here against that digest, by the server, the administration's tool and every device. A picture
//! that does not match is never shown.
//!
//! - **Types:** JPEG and PNG, told apart by the file's first bytes. No SVG (it can carry scripts).
//! - **Sizes:** at most [`MAX_IMAGE_BYTES`] each and [`MAX_IMAGES_BYTES`] per election, because every voter
//!   downloads all of them: there is no endpoint for one picture, which would tell the server which
//!   candidate a voter looks at.
//! - The pictures are not published on Arweave: a photograph there could never be removed again. Whoever
//!   keeps a copy can still check it against the signed manifest.

use core::fmt;

use serde::{Deserialize, Serialize};
use zkv_core::manifest::{Candidate, ImageDigest, Manifest};

use crate::ImageBytes;

/// Largest picture, in bytes.
pub const MAX_IMAGE_BYTES: usize = 100_000;
/// Largest sum of an election's pictures, in bytes.
pub const MAX_IMAGES_BYTES: usize = 2_000_000;

/// One candidate's picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateImage {
    /// [`Candidate::number`].
    pub number: u32,
    pub data: ImageBytes,
}

/// `GET /v1/elections/{election_id}/images`: every picture of the election, in ballot order. The same
/// answer for everyone; empty if no candidate has a picture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateImages {
    pub v: u16,
    pub images: Vec<CandidateImage>,
}

/// The accepted types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageType {
    Jpeg,
    Png,
}

impl ImageType {
    /// The type by the file signature.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else {
            None
        }
    }

    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
        }
    }
}

/// Why a picture, or a set of them, is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Larger than [`MAX_IMAGE_BYTES`], or all together than [`MAX_IMAGES_BYTES`].
    TooLarge,
    /// Neither JPEG nor PNG.
    UnknownType,
    /// Not the picture whose digest the manifest signs.
    WrongDigest,
    /// For a candidate that has no picture in the manifest (or does not exist), or the second one for the
    /// same candidate.
    Unexpected,
    /// The manifest signs a digest whose picture is not there.
    Missing,
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "a candidate's picture, or all of them together, is too large",
            Self::UnknownType => "a candidate's picture is neither JPEG nor PNG",
            Self::WrongDigest => "a candidate's picture is not the one the manifest names",
            Self::Unexpected => "a picture belongs to no candidate who has one in the manifest",
            Self::Missing => "a picture named in the manifest is missing",
        })
    }
}

impl std::error::Error for ImageError {}

/// Checks one picture against `candidate`'s signed digest and returns its type.
pub fn check_image(candidate: &Candidate, data: &[u8]) -> Result<ImageType, ImageError> {
    let digest = candidate.image.ok_or(ImageError::Unexpected)?;
    if data.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    if ImageDigest::of(data) != digest {
        return Err(ImageError::WrongDigest);
    }
    ImageType::of(data).ok_or(ImageError::UnknownType)
}

/// Checks that `images` are exactly the pictures `manifest` names, in ballot order: what the
/// administration may publish.
pub fn check_images(manifest: &Manifest, images: &[CandidateImage]) -> Result<(), ImageError> {
    if images.iter().map(|i| i.data.len()).sum::<usize>() > MAX_IMAGES_BYTES {
        return Err(ImageError::TooLarge);
    }
    let mut given = images.iter().peekable();
    for c in &manifest.candidates {
        // In ballot order, so a repeated, misplaced or unknown number is left over at some point.
        let image = given.next_if(|i| i.number == c.number);
        match (c.image, image) {
            (Some(_), Some(image)) => {
                check_image(c, &image.data.0)?;
            }
            (Some(_), None) => return Err(ImageError::Missing),
            (None, Some(_)) => return Err(ImageError::Unexpected),
            (None, None) => {}
        }
    }
    match given.next() {
        Some(_) => Err(ImageError::Unexpected),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n and the rest";
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3];

    fn candidate(number: u32, image: Option<&[u8]>) -> Candidate {
        Candidate {
            number,
            name: format!("Aday {number}"),
            description: String::new(),
            image: image.map(ImageDigest::of),
        }
    }

    fn image(number: u32, data: &[u8]) -> CandidateImage {
        CandidateImage {
            number,
            data: ImageBytes(data.to_vec()),
        }
    }

    /// A manifest with these candidates; the other fields do not matter here.
    fn manifest(candidates: Vec<Candidate>) -> Manifest {
        use zkv_core::manifest::*;
        use zkv_core::profile::{ArweaveProfile, EthProfile};
        use zkv_pq_crypto::mldsa::{Seed, SigningKey};
        let key = |b: u8| {
            SigningKey::from_seed(&Seed::from_bytes([b; 32]))
                .unwrap()
                .public_key()
                .clone()
        };
        Manifest {
            format_version: FORMAT_VERSION,
            election_id: zkv_core::ElectionId::from_bytes(&[1; 28]).unwrap(),
            name: "Resimli oylama".into(),
            candidates,
            blank_vote: true,
            voter_criteria: VoterCriteria {
                min_age: 18,
                max_age: None,
                provinces: vec![],
            },
            schedule: Schedule {
                registration_cutoff: 1,
                preparation_start: 1,
                preparation_end: 2,
                voting_start: 2,
                voting_end: 3,
            },
            tree_depth: 3,
            proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 4 },
            ethereum: EthereumSettings {
                profile: EthProfile::Anvil,
                chain_id: 31_337,
                contracts: vec![],
                institution_address: EthAddress([1; 20]),
            },
            arweave: ArweaveSettings {
                profile: ArweaveProfile::Arlocal,
                publisher: SolanaAddress([7; 32]),
            },
            keys: ManifestKeys {
                e_devlet: key(1),
                admin: key(2),
                server: key(3),
            },
        }
    }

    #[test]
    fn types_come_from_the_first_bytes() {
        assert_eq!(ImageType::of(PNG), Some(ImageType::Png));
        assert_eq!(ImageType::of(JPEG), Some(ImageType::Jpeg));
        for other in [
            &b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..],
            b"GIF89a",
            b"RIFF\0\0\0\0WEBP",
            b"\x89PNG",
            b"",
        ] {
            assert_eq!(ImageType::of(other), None);
        }
        assert_eq!(ImageType::Jpeg.media_type(), "image/jpeg");
    }

    #[test]
    fn one_picture_must_be_the_signed_one() {
        let c = candidate(1, Some(PNG));
        assert_eq!(check_image(&c, PNG), Ok(ImageType::Png));
        assert_eq!(check_image(&c, JPEG), Err(ImageError::WrongDigest));
        assert_eq!(
            check_image(&candidate(1, None), PNG),
            Err(ImageError::Unexpected)
        );
        // The signature does not make another type or a larger file acceptable.
        let svg = b"<svg/>";
        assert_eq!(
            check_image(&candidate(1, Some(svg)), svg),
            Err(ImageError::UnknownType)
        );
        let mut large = PNG.to_vec();
        large.resize(MAX_IMAGE_BYTES, 0);
        assert!(check_image(&candidate(1, Some(&large)), &large).is_ok());
        large.push(0);
        assert_eq!(
            check_image(&candidate(1, Some(&large)), &large),
            Err(ImageError::TooLarge)
        );
    }

    #[test]
    fn an_election_is_published_with_exactly_its_pictures() {
        let m = manifest(vec![
            candidate(1, Some(PNG)),
            candidate(2, None),
            candidate(3, Some(JPEG)),
        ]);
        let check = |images: &[CandidateImage]| check_images(&m, images);
        assert_eq!(check(&[image(1, PNG), image(3, JPEG)]), Ok(()));

        assert_eq!(check(&[]), Err(ImageError::Missing));
        assert_eq!(check(&[image(1, PNG)]), Err(ImageError::Missing));
        // Swapped pictures, one for the candidate without, for no candidate, and one given twice.
        assert_eq!(
            check(&[image(1, JPEG), image(3, PNG)]),
            Err(ImageError::WrongDigest)
        );
        assert_eq!(
            check(&[image(1, PNG), image(2, PNG), image(3, JPEG)]),
            Err(ImageError::Unexpected)
        );
        assert_eq!(
            check(&[image(1, PNG), image(3, JPEG), image(4, PNG)]),
            Err(ImageError::Unexpected)
        );
        assert!(check(&[image(1, PNG), image(1, PNG), image(3, JPEG)]).is_err());

        let none = manifest(vec![candidate(1, None), candidate(2, None)]);
        assert_eq!(check_images(&none, &[]), Ok(()));
        assert_eq!(
            check_images(&none, &[image(1, PNG)]),
            Err(ImageError::Unexpected)
        );
    }

    #[test]
    fn all_pictures_together_are_bounded() {
        let mut large = JPEG.to_vec();
        large.resize(MAX_IMAGE_BYTES, 0);
        let fit = (MAX_IMAGES_BYTES / MAX_IMAGE_BYTES) as u32;
        let with = |n: u32| {
            let m = manifest((1..=n).map(|i| candidate(i, Some(&large))).collect());
            let images: Vec<_> = (1..=n).map(|i| image(i, &large)).collect();
            check_images(&m, &images)
        };
        assert_eq!(with(fit), Ok(()));
        assert_eq!(with(fit + 1), Err(ImageError::TooLarge));
    }

    #[test]
    fn answers_are_base64_and_bounded() {
        let answer = CandidateImages {
            v: API_VERSION,
            images: vec![image(2, &[1, 2, 3])],
        };
        let json = serde_json::to_string(&answer).unwrap();
        assert_eq!(json, r#"{"v":1,"images":[{"number":2,"data":"AQID"}]}"#);
        assert_eq!(
            serde_json::from_str::<CandidateImages>(&json).unwrap(),
            answer
        );
        // One byte over the limit fits the same base64 length: the decoded length decides.
        for over in [1, 3] {
            let text = serde_json::to_string(&ImageBytes(vec![0; MAX_IMAGE_BYTES + over])).unwrap();
            assert!(serde_json::from_str::<ImageBytes>(&text).is_err());
        }
        let text = serde_json::to_string(&ImageBytes(vec![0; MAX_IMAGE_BYTES])).unwrap();
        assert!(serde_json::from_str::<ImageBytes>(&text).is_ok());
    }
}
