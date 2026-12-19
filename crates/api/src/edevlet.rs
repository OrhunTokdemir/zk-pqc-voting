// SPDX-License-Identifier: MIT OR Apache-2.0

//! e-Devlet mock (phase 4; docs/decisions.md, "Faz 4").
//!
//! Two listeners, two kinds of endpoint:
//!
//! - **Identified** (registration listener): registration and its status. Sessionless: every request
//!   carries the identity, the password and K together, so there is no cookie that could ride along to
//!   the anonymous endpoints and link an identity to a commitment C_e (and no CSRF or session theft).
//!   The administration's eligibility request is served here too.
//! - **Anonymous** (separate port, later behind the OHTTP relay): the eligibility tree and permits. These
//!   requests carry no identity, and a request with a `Cookie` or `Authorization` header is refused.
//!
//! Every request type refuses unknown fields; digests are lowercase hex only (one spelling per value).
//! The `verify_*` functions are the device-side checks: a device never trusts an answer it has not
//! checked against e-Devlet's public key and its own values.

use core::fmt;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};
use zkv_core::derive::wide::RegistrationKey as WideRegistrationKey;
use zkv_core::manifest::SignedManifest;
use zkv_core::statement::wide::RegistrationAck as WideRegistrationAck;
use zkv_core::statement::{EligibilityRoot, Permit, RegistrationAck, Signed};
use zkv_core::{Commitment, ElectionId, EligibilityLeaf, RegistrationKey};

pub use crate::ClientCheckError;
use crate::ProofBytes;

/// Longest accepted password, in bytes (Argon2id cost does not depend on it, but the body size does).
pub const MAX_PASSWORD_BYTES: usize = 256;

/// A password in a request body: zeroized on drop, never printed.
#[derive(Clone, Zeroize, ZeroizeOnDrop, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    pub fn new(s: String) -> Self {
        Self(s)
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

/// `POST /v1/registration` (identified listener): register K for this identity. Only `TEST-` identities
/// exist in the mock. A new K revokes the identity's previous one; a K is never registered twice.
///
/// The request carries both profiles' K, derived from the same secret (docs/decisions.md, "Faz 11b",
/// "Kayıt anahtarı"), so one registration serves elections of either profile. They are registered and
/// replaced together.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterRequest {
    pub v: u16,
    pub identity: String,
    pub password: Password,
    /// K of the BabyBear⁴ profile.
    pub registration_key: RegistrationKey,
    /// K of the BabyBear⁸ profile.
    pub registration_key_wide: WideRegistrationKey,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegisterResponse {
    pub v: u16,
    pub acknowledgement: Signed<RegistrationAck>,
    /// The acknowledgement of the BabyBear⁸ profile's K, under its own signing domain.
    pub acknowledgement_wide: Signed<WideRegistrationAck>,
    /// K's short fingerprint, for the voter to compare on screen. The device also checks both signed keys
    /// itself ([`verify_registration_ack`]). Both keys are always replaced together, so the BabyBear⁴ K's
    /// fingerprint shows a replacement of either.
    pub fingerprint: String,
}

/// `POST /v1/registration/status` (identified listener): which K is active for this identity. Lets a
/// voter see whether someone replaced their K.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusRequest {
    pub v: u16,
    pub identity: String,
    pub password: Password,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusResponse {
    pub v: u16,
    /// The active K, if any.
    pub registration_key: Option<RegistrationKey>,
    /// The active registration's BabyBear⁸ K; `None` also for a registration from before that profile.
    pub registration_key_wide: Option<WideRegistrationKey>,
    pub fingerprint: Option<String>,
}

/// `POST /v1/elections` (identified listener): the administration asks for an eligibility tree. The
/// manifest's admin signature is the authorization; the tree is built at its registration cutoff.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EligibilityRequest {
    pub v: u16,
    pub manifest: SignedManifest,
}

/// `GET /v1/elections/{election_id}/eligibility` (anonymous listener): the published tree, after the
/// cutoff. Everybody gets the same bytes; there is no endpoint for one leaf's path (asking for one's own
/// path would reveal the leaf index, hence the identity), so the device downloads every leaf.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EligibilityTree {
    pub v: u16,
    pub root: Signed<EligibilityRoot>,
    /// Sorted, without padding.
    pub leaves: Vec<EligibilityLeaf>,
}

/// `POST /v1/permits` (anonymous listener, through the relay): the eligibility proof for C_e.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermitRequest {
    pub v: u16,
    pub election_id: ElectionId,
    pub commitment: Commitment,
    pub proof: ProofBytes,
}

/// The same C_e always gets the same permit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermitResponse {
    pub v: u16,
    pub permit: Signed<Permit>,
}

/// `GET /v1/elections/{election_id}/counts` (identified listener): numbers for auditing. Eligible
/// voters by province and by age band, with cells below [`MIN_PUBLISHED_COUNT`] hidden (`None`), and
/// the total number of permits. Permits are never broken down: that would need to know whose C_e is
/// whose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EligibilityCounts {
    pub v: u16,
    pub eligible_total: u32,
    pub by_province: BTreeMap<u8, Option<u32>>,
    /// Keys are band labels such as `"18-24"` or `"65+"`.
    pub by_age_band: BTreeMap<String, Option<u32>>,
    pub permits_total: u32,
}

/// Smallest count published per province or age band; smaller cells are hidden.
pub const MIN_PUBLISHED_COUNT: u32 = 5;

/// Device-side check of a registration answer: e-Devlet signed exactly the two keys this device derived,
/// and the fingerprint shown to the voter is the BabyBear⁴ K's. A man in the middle that swapped either K
/// fails here.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_registration_ack(
    response: &RegisterResponse,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    expected: &RegistrationKey,
    expected_wide: &WideRegistrationKey,
) -> Result<(), ClientCheckError> {
    let ack = response
        .acknowledgement
        .verify(edevlet_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    let ack_wide = response
        .acknowledgement_wide
        .verify(edevlet_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if &ack.registration_key != expected || &ack_wide.registration_key != expected_wide {
        return Err(ClientCheckError::WrongValue);
    }
    if response.fingerprint != expected.fingerprint() {
        return Err(ClientCheckError::WrongFingerprint);
    }
    Ok(())
}

/// Check of a downloaded eligibility tree, by the voting server (which keeps and publishes it) and by
/// devices (which prove against it): e-Devlet signed the root for this election at the manifest's
/// `depth`, the leaves are as many as the signed count, strictly ascending (sorted, no repeats), and
/// rebuilding the tree from them gives the signed root.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_eligibility_tree(
    tree: &EligibilityTree,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    election_id: &ElectionId,
    depth: u8,
) -> Result<(), ClientCheckError> {
    let root = tree
        .root
        .verify(edevlet_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if &root.election_id != election_id || root.tree_depth != depth {
        return Err(ClientCheckError::WrongValue);
    }
    if usize::try_from(root.leaf_count).ok() != Some(tree.leaves.len())
        || tree
            .leaves
            .windows(2)
            .any(|w| w[0].digest() >= w[1].digest())
    {
        return Err(ClientCheckError::WrongTree);
    }
    // `build_sorted` also refuses the zero digest (the padding value) and too many leaves.
    let digests = tree.leaves.iter().map(|l| *l.digest()).collect();
    let rebuilt = zkv_core::merkle::MerkleTree::build_sorted(digests, usize::from(depth))
        .map_err(|_| ClientCheckError::WrongTree)?;
    if rebuilt.root() != root.root {
        return Err(ClientCheckError::WrongTree);
    }
    Ok(())
}

/// Device-side check of a permit: e-Devlet signed this device's C_e for this election.
#[cfg(any(feature = "aws-lc", feature = "libcrux"))]
pub fn verify_permit(
    response: &PermitResponse,
    edevlet_key: &zkv_pq_crypto::mldsa::PublicKey,
    election_id: &ElectionId,
    commitment: &Commitment,
) -> Result<(), ClientCheckError> {
    let permit = response
        .permit
        .verify(edevlet_key)
        .map_err(|_| ClientCheckError::BadSignature)?;
    if &permit.election_id != election_id || &permit.commitment != commitment {
        return Err(ClientCheckError::WrongValue);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::API_VERSION;
    use zkv_core::derive::Secret;
    #[cfg(feature = "aws-lc")]
    use zkv_pq_crypto::mldsa::{Seed, SigningKey};

    #[cfg(feature = "aws-lc")]
    fn edevlet_key() -> SigningKey {
        SigningKey::from_seed(&Seed::from_bytes([3; 32])).unwrap()
    }

    fn secret(byte: u8) -> Secret {
        Secret::from_bytes([byte; 32])
    }

    #[cfg(feature = "aws-lc")]
    fn register_response(
        key: &SigningKey,
        k: RegistrationKey,
        kw: WideRegistrationKey,
    ) -> RegisterResponse {
        RegisterResponse {
            v: API_VERSION,
            acknowledgement: Signed::sign(
                RegistrationAck {
                    registration_key: k,
                },
                key,
            )
            .unwrap(),
            acknowledgement_wide: Signed::sign(
                WideRegistrationAck {
                    registration_key: kw,
                },
                key,
            )
            .unwrap(),
            fingerprint: k.fingerprint(),
        }
    }

    #[test]
    fn password_is_not_printed() {
        let r = RegisterRequest {
            v: API_VERSION,
            identity: "TEST-0001".into(),
            password: Password::new("hunter2-but-longer".into()),
            registration_key: secret(1).registration_key(),
            registration_key_wide: secret(1).registration_key_wide(),
        };
        let dbg = format!("{r:?}");
        assert!(!dbg.contains("hunter2"));
        let json = serde_json::to_string(&r).unwrap();
        let back: RegisterRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(back.password.expose(), "hunter2-but-longer");
    }

    #[test]
    fn unknown_fields_and_uppercase_hex_are_refused() {
        let r = StatusRequest {
            v: API_VERSION,
            identity: "TEST-0001".into(),
            password: Password::new("pw".into()),
        };
        let mut json: serde_json::Value = serde_json::to_value(&r).unwrap();
        json["extra"] = serde_json::Value::Bool(true);
        assert!(serde_json::from_value::<StatusRequest>(json).is_err());

        let k = secret(1).registration_key();
        let ok = serde_json::json!({"v": 1, "identity": "TEST-1", "password": "pw",
            "registration_key": k.to_hex(),
            "registration_key_wide": secret(1).registration_key_wide().to_hex()});
        // Both keys are required.
        let mut one = ok.clone();
        one.as_object_mut().unwrap().remove("registration_key_wide");
        assert!(serde_json::from_value::<RegisterRequest>(one).is_err());
        assert!(serde_json::from_value::<RegisterRequest>(ok.clone()).is_ok());
        let mut upper = ok;
        upper["registration_key"] = k.to_hex().to_ascii_uppercase().into();
        if upper["registration_key"] != k.to_hex() {
            assert!(serde_json::from_value::<RegisterRequest>(upper).is_err());
        }
    }

    #[cfg(feature = "aws-lc")]
    #[test]
    fn registration_ack_check() {
        let key = edevlet_key();
        let public = key.public_key().clone();
        let mine = secret(1).registration_key();
        let mine_w = secret(1).registration_key_wide();
        let theirs = secret(2).registration_key();
        let theirs_w = secret(2).registration_key_wide();

        let good = register_response(&key, mine, mine_w);
        assert_eq!(
            verify_registration_ack(&good, &public, &mine, &mine_w),
            Ok(())
        );

        // A man in the middle registered its own K (or only its own wide K): e-Devlet's signatures are
        // genuine but on another key.
        for swapped in [
            register_response(&key, theirs, theirs_w),
            register_response(&key, mine, theirs_w),
            register_response(&key, theirs, mine_w),
        ] {
            assert_eq!(
                verify_registration_ack(&swapped, &public, &mine, &mine_w),
                Err(ClientCheckError::WrongValue)
            );
        }

        // Signed by another key.
        let forged = register_response(
            &SigningKey::from_seed(&Seed::from_bytes([4; 32])).unwrap(),
            mine,
            mine_w,
        );
        assert_eq!(
            verify_registration_ack(&forged, &public, &mine, &mine_w),
            Err(ClientCheckError::BadSignature)
        );

        // A statement was altered after signing.
        let mut altered = good.clone();
        altered.acknowledgement.statement.registration_key = theirs;
        assert_eq!(
            verify_registration_ack(&altered, &public, &mine, &mine_w),
            Err(ClientCheckError::BadSignature)
        );
        let mut altered = good.clone();
        altered.acknowledgement_wide.statement.registration_key = theirs_w;
        assert_eq!(
            verify_registration_ack(&altered, &public, &mine, &mine_w),
            Err(ClientCheckError::BadSignature)
        );

        // Right signatures, wrong fingerprint on screen.
        let mut wrong_fp = good;
        wrong_fp.fingerprint = theirs.fingerprint();
        assert_eq!(
            verify_registration_ack(&wrong_fp, &public, &mine, &mine_w),
            Err(ClientCheckError::WrongFingerprint)
        );
    }

    #[cfg(feature = "aws-lc")]
    #[test]
    fn permit_check() {
        let key = edevlet_key();
        let public = key.public_key().clone();
        let election = ElectionId::from_bytes(&[1; 28]).unwrap();
        let other_election = ElectionId::from_bytes(&[2; 28]).unwrap();
        let mine = secret(1).commitment(&election);
        let theirs = secret(2).commitment(&election);
        let permit = |e: ElectionId, c: Commitment| PermitResponse {
            v: API_VERSION,
            permit: Signed::sign(
                Permit {
                    election_id: e,
                    commitment: c,
                },
                &key,
            )
            .unwrap(),
        };

        assert_eq!(
            verify_permit(&permit(election, mine), &public, &election, &mine),
            Ok(())
        );
        assert_eq!(
            verify_permit(&permit(election, theirs), &public, &election, &mine),
            Err(ClientCheckError::WrongValue)
        );
        assert_eq!(
            verify_permit(&permit(other_election, mine), &public, &election, &mine),
            Err(ClientCheckError::WrongValue)
        );
        let mut altered = permit(election, mine);
        altered.permit.statement.commitment = theirs;
        assert_eq!(
            verify_permit(&altered, &public, &election, &mine),
            Err(ClientCheckError::BadSignature)
        );
    }

    #[cfg(feature = "aws-lc")]
    #[test]
    fn eligibility_tree_check() {
        use zkv_core::merkle::MerkleTree;
        let key = edevlet_key();
        let public = key.public_key().clone();
        let election = ElectionId::from_bytes(&[1; 28]).unwrap();
        let depth = 3;
        // A tree as e-Devlet builds it: sorted leaves, signed (election, root, count, depth).
        let tree_of = |leaves: Vec<EligibilityLeaf>, count: u32, d: u8| {
            let digests = leaves.iter().map(|l| *l.digest()).collect();
            let root = MerkleTree::build_sorted(digests, usize::from(depth))
                .unwrap()
                .root();
            EligibilityTree {
                v: API_VERSION,
                root: Signed::sign(
                    EligibilityRoot {
                        election_id: election,
                        root,
                        leaf_count: count,
                        tree_depth: d,
                    },
                    &key,
                )
                .unwrap(),
                leaves,
            }
        };
        let mut leaves: Vec<EligibilityLeaf> = (1..=3)
            .map(|b| secret(b).registration_key().eligibility_leaf(&election))
            .collect();
        leaves.sort_by_key(|l| *l.digest());

        let good = tree_of(leaves.clone(), 3, depth);
        assert_eq!(
            verify_eligibility_tree(&good, &public, &election, depth),
            Ok(())
        );
        // Signed by someone else, for another election, or for another depth.
        let other_key = SigningKey::from_seed(&Seed::from_bytes([4; 32])).unwrap();
        assert_eq!(
            verify_eligibility_tree(&good, other_key.public_key(), &election, depth),
            Err(ClientCheckError::BadSignature)
        );
        let other = ElectionId::from_bytes(&[2; 28]).unwrap();
        assert_eq!(
            verify_eligibility_tree(&good, &public, &other, depth),
            Err(ClientCheckError::WrongValue)
        );
        assert_eq!(
            verify_eligibility_tree(&tree_of(leaves.clone(), 3, 4), &public, &election, depth),
            Err(ClientCheckError::WrongValue)
        );
        // A leaf dropped, swapped, repeated or replaced: the count, the order or the root disagrees.
        let mut fewer = good.clone();
        fewer.leaves.pop();
        let mut swapped = good.clone();
        swapped.leaves.swap(0, 1);
        let mut repeated = good.clone();
        repeated.leaves[1] = repeated.leaves[0];
        let mut replaced = good.clone();
        replaced.leaves[2] = secret(9).registration_key().eligibility_leaf(&election);
        replaced.leaves.sort_by_key(|l| *l.digest());
        for bad in [fewer, swapped, repeated, replaced] {
            assert_eq!(
                verify_eligibility_tree(&bad, &public, &election, depth),
                Err(ClientCheckError::WrongTree)
            );
        }
    }
}
