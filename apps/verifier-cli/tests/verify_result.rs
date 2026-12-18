// SPDX-License-Identifier: MIT OR Apache-2.0

//! End to end: a small election is aggregated (3 ballots, groups of 2, merged), written as a result
//! folder, and verified from scratch; then every kind of tampering is rejected. Heavy (recursive
//! proofs): ignored by default, `make test-heavy`. An election without a counted ballot has no proof;
//! that test is light and always runs.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use zk_pqc_voting_verifier_cli::{Outcome, Report, verify_result};
use zkv_api::publication::{BallotEntry, BallotList};
use zkv_circuits::ballot::{Ballot, ElectionShape};
use zkv_circuits::election::{Options, aggregate_election};
use zkv_circuits::publish::{
    BALLOT_LIST, ELECTION, ElectionFile, FINAL, MANIFEST, SIGNED_RESULT, VOTING_ROOT, group_path,
    save_empty, save_result,
};
use zkv_circuits::stark::{BallotInput, prove_ballot, serialize};
use zkv_core::codec::to_canonical_bytes;
use zkv_core::derive::Secret;
use zkv_core::election::{ElectionId, Vote};
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, Manifest,
    ManifestKeys, NamedAddress, Schedule, SignedManifest, SolanaAddress, VoterCriteria,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{ElectionResult, Signed, VotingRoot};
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

const DEPTH: u8 = 2;

/// Public test keys from fixed seeds.
fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

fn manifest(election_id: ElectionId, admin: &SigningKey) -> Manifest {
    Manifest {
        format_version: FORMAT_VERSION,
        election_id,
        name: "Doğrulayıcı testi".into(),
        candidates: vec![
            Candidate {
                number: 1,
                name: "Aday A".into(),
                description: String::new(),
                image: None,
            },
            Candidate {
                number: 2,
                name: "Aday B".into(),
                description: String::new(),
                image: None,
            },
        ],
        blank_vote: true,
        voter_criteria: VoterCriteria {
            min_age: 18,
            max_age: None,
            provinces: vec![6],
        },
        schedule: Schedule {
            registration_cutoff: 1_800_000_000,
            preparation_start: 1_800_000_000,
            preparation_end: 1_800_086_400,
            voting_start: 1_800_086_400,
            voting_end: 1_800_172_800,
        },
        tree_depth: DEPTH,
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 2 },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: 31_337,
            contracts: vec![
                NamedAddress {
                    name: "nullifier-registry".into(),
                    address: EthAddress([1; 20]),
                },
                NamedAddress {
                    name: "proof-registry".into(),
                    address: EthAddress([2; 20]),
                },
            ],
            // Anvil's public test account #0.
            institution_address: "0xf39Fd6e51aad88F6F4ce6aB8827279cffFb92266"
                .parse()
                .unwrap(),
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: SolanaAddress([7; 32]),
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: admin.public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

struct Fixture {
    dir: PathBuf,
    admin: SigningKey,
}

/// Aggregate once and write the honest result folder.
fn fixture() -> &'static Fixture {
    static FX: OnceLock<Fixture> = OnceLock::new();
    FX.get_or_init(|| {
        let admin = key(2);
        let id = ElectionId::random().unwrap();
        let m = manifest(id, &admin);
        let choices = m.choice_count();
        let signed_manifest = m.sign(&admin).unwrap().to_canonical_bytes().unwrap();
        let voters: Vec<Secret> = (0..3).map(|_| Secret::random().unwrap()).collect();
        let voting = MerkleTree::build_sorted(
            voters.iter().map(|s| s.commitment(&id).0).collect(),
            usize::from(DEPTH),
        )
        .unwrap();
        let root = Signed::sign(
            VotingRoot {
                election_id: id,
                root: voting.root(),
                leaf_count: 3,
                tree_depth: DEPTH,
            },
            &admin,
        )
        .unwrap();
        let ballots: Vec<Ballot> = voters
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let vote = Vote(i as u32 % choices);
                let path = voting
                    .path(voting.position(&s.commitment(&id).0).unwrap())
                    .unwrap();
                let (proof, public) = prove_ballot(&BallotInput {
                    secret: s,
                    election_id: &id,
                    path: &path,
                    voting_root: voting.root(),
                    vote,
                    choices,
                })
                .unwrap();
                Ballot {
                    nullifier: public.nullifier,
                    vote,
                    proof: serialize(&proof),
                }
            })
            .collect();
        let shape = ElectionShape {
            voting_root: voting.root(),
            election_id: id,
            tree_depth: usize::from(DEPTH),
            choices,
        };
        let opts = Options {
            max_group_depth: 1,
            merge: true,
            ..Options::default()
        };
        let agg = aggregate_election(&ballots, &shape, &opts, &|_| {}).unwrap();
        assert_eq!(agg.groups.len(), 2);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("verifier-result");
        let _ = std::fs::remove_dir_all(&dir);
        save_result(
            &dir,
            &signed_manifest,
            &to_canonical_bytes(&root).unwrap(),
            &agg,
        )
        .unwrap();
        Fixture { dir, admin }
    })
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Verify a tampered copy of the honest folder.
fn verify_tampered(name: &str, tamper: impl FnOnce(&Path)) -> Result<Report, String> {
    let f = fixture();
    let dir = f.dir.with_file_name(format!(
        "{}-{name}",
        f.dir.file_name().unwrap().to_str().unwrap()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&f.dir, &dir);
    tamper(&dir);
    let r = verify_result(&dir, Some(f.admin.public_key()), &mut |_| {});
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn edit_election(dir: &Path, edit: impl FnOnce(&mut ElectionFile)) {
    let path = dir.join(ELECTION);
    let mut e: ElectionFile = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut e);
    std::fs::write(path, serde_json::to_vec(&e).unwrap()).unwrap();
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn honest_result_verifies() {
    let f = fixture();
    let r = verify_result(&f.dir, Some(f.admin.public_key()), &mut |l| {
        eprintln!("{l}")
    })
    .unwrap();
    assert!(r.valid(), "{:?}", r.checks);
    let o = r.outcome.unwrap();
    assert_eq!((o.valid_ballots, o.tally.clone()), (3, vec![1, 1, 1]));
    // With the signed result in the folder it must be exactly this outcome.
    let signed = |tally: Vec<u32>| {
        let o = o.clone();
        verify_tampered("signed-result", move |d| {
            let manifest =
                SignedManifest::from_canonical_bytes(&std::fs::read(d.join(MANIFEST)).unwrap())
                    .unwrap()
                    .manifest;
            let result = ElectionResult {
                election_id: manifest.election_id,
                tally,
                eligible: 3,
                commitments: 3,
                valid_ballots: o.valid_ballots,
                receipt_commitment: o.receipt_commitment,
            };
            let signed = Signed::sign(result, &key(2)).unwrap();
            std::fs::write(d.join(SIGNED_RESULT), to_canonical_bytes(&signed).unwrap()).unwrap();
        })
        .unwrap()
    };
    assert!(signed(vec![1, 1, 1]).valid());
    assert!(!signed(vec![2, 1, 0]).valid());
    // Without a pinned key the manifest's own key is used (and its fingerprint printed).
    assert!(verify_result(&f.dir, None, &mut |_| {}).unwrap().valid());
}

#[test]
#[ignore = "heavy: make test-heavy"]
fn tampered_results_are_rejected() {
    let invalid = |name: &str, r: Result<Report, String>| match r {
        Ok(report) => assert!(!report.valid(), "{name}: accepted"),
        Err(e) => eprintln!("{name}: refused as malformed input: {e}"),
    };
    // Another admin key than the one the verifier trusts.
    let f = fixture();
    invalid(
        "untrusted admin",
        verify_result(&f.dir, Some(key(9).public_key()), &mut |_| {}),
    );
    // A voting root signed by someone else.
    invalid(
        "foreign voting root",
        verify_tampered("root", |d| {
            let bytes = std::fs::read(d.join(VOTING_ROOT)).unwrap();
            let mut signed: Signed<VotingRoot> =
                zkv_core::codec::from_canonical_bytes(&bytes).unwrap();
            signed = Signed::sign(signed.statement, &key(9)).unwrap();
            std::fs::write(d.join(VOTING_ROOT), to_canonical_bytes(&signed).unwrap()).unwrap();
        }),
    );
    // A published tally that is not what the proofs say.
    invalid(
        "published statement",
        verify_tampered("statement", |d| {
            edit_election(d, |e| {
                let n = e.statement.len();
                e.statement[n - 2] += 1;
            });
        }),
    );
    // A group receipt root that does not fold to the proven commitment.
    invalid(
        "group root",
        verify_tampered("receipt-root", |d| {
            edit_election(d, |e| e.group_roots.swap(0, 1));
        }),
    );
    // Groups out of order: the chain breaks.
    invalid(
        "group order",
        verify_tampered("order", |d| {
            for ext in ["bin", "json"] {
                let (a, b) = (
                    group_path(d, 0).with_extension(ext),
                    group_path(d, 1).with_extension(ext),
                );
                let tmp = a.with_extension("tmp");
                std::fs::rename(&a, &tmp).unwrap();
                std::fs::rename(&b, &a).unwrap();
                std::fs::rename(&tmp, &b).unwrap();
            }
        }),
    );
    // A group statement claiming more votes than its proof.
    invalid(
        "group statement",
        verify_tampered("group-statement", |d| {
            let path = group_path(d, 0).with_extension("json");
            let mut v: Vec<u32> = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let n = v.len();
            v[n - 2] += 1;
            std::fs::write(path, serde_json::to_vec(&v).unwrap()).unwrap();
        }),
    );
    // The final proof replaced by a group proof.
    invalid(
        "final proof",
        verify_tampered("final", |d| {
            std::fs::copy(
                group_path(d, 0).with_extension("bin"),
                d.join(FINAL).with_extension("bin"),
            )
            .unwrap();
        }),
    );
}

/// An election in which nobody voted: valid without a proof, but only with this election's empty ballot
/// list, nothing that looks like a proof beside it, and (once signed) an all-zero result.
#[test]
fn an_election_without_a_ballot_needs_its_empty_list() {
    let admin = key(2);
    let id = ElectionId::random().unwrap();
    let signed_manifest = manifest(id, &admin)
        .sign(&admin)
        .unwrap()
        .to_canonical_bytes()
        .unwrap();
    // Two voters prepared and then did not vote.
    let voters: Vec<Secret> = (0..2).map(|_| Secret::random().unwrap()).collect();
    let voting = MerkleTree::build_sorted(
        voters.iter().map(|s| s.commitment(&id).0).collect(),
        usize::from(DEPTH),
    )
    .unwrap();
    let root = VotingRoot {
        election_id: id,
        root: voting.root(),
        leaf_count: 2,
        tree_depth: DEPTH,
    };
    let root = to_canonical_bytes(&Signed::sign(root, &admin).unwrap()).unwrap();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("verifier-empty");
    let verify = |list: &BallotList, change: &dyn Fn(&Path)| {
        let _ = std::fs::remove_dir_all(&dir);
        save_empty(&dir, &signed_manifest, &root, &list.to_bytes()).unwrap();
        change(&dir);
        verify_result(&dir, Some(admin.public_key()), &mut |_| {})
    };
    let invalid = |name: &str, r: Result<Report, String>| {
        assert!(
            r.is_err() || r.is_ok_and(|r| !r.valid()),
            "{name}: accepted"
        );
    };
    let empty = BallotList::new(id, vec![]).unwrap();

    let r = verify(&empty, &|_| {}).unwrap();
    assert!(r.valid(), "{:?}", r.checks);
    let zero = Outcome {
        valid_ballots: 0,
        tally: vec![0, 0, 0],
        receipt_commitment: zkv_core::Digest::ZERO,
    };
    assert_eq!(r.outcome, Some(zero));

    // A list with a ballot in it, another election's list, a leftover proof, a claimed statement.
    let entry = BallotEntry {
        nullifier: voters[0].nullifier(&id),
        vote: Vote(1),
    };
    let with_ballot = BallotList::new(id, vec![entry]).unwrap();
    invalid("a counted ballot", verify(&with_ballot, &|_| {}));
    let other = BallotList::new(ElectionId::random().unwrap(), vec![]).unwrap();
    invalid("another election's list", verify(&other, &|_| {}));
    invalid(
        "no list",
        verify(&empty, &|d| {
            std::fs::remove_file(d.join(BALLOT_LIST)).unwrap()
        }),
    );
    invalid(
        "a proof beside it",
        verify(&empty, &|d| {
            std::fs::write(d.join(FINAL).with_extension("bin"), b"proof").unwrap()
        }),
    );
    invalid(
        "a statement",
        verify(&empty, &|d| {
            edit_election(d, |e| e.statement = vec![1, 2, 3])
        }),
    );
    invalid(
        "a root of another signer",
        verify(&empty, &|d| {
            let root: Signed<VotingRoot> = zkv_core::codec::from_canonical_bytes(&root).unwrap();
            let forged = Signed::sign(root.statement, &key(9)).unwrap();
            std::fs::write(d.join(VOTING_ROOT), to_canonical_bytes(&forged).unwrap()).unwrap();
        }),
    );

    // The signed result: all zeros, by the administration.
    let result = |tally: Vec<u32>, valid_ballots, signer: &SigningKey| {
        let result = ElectionResult {
            election_id: id,
            tally,
            eligible: 2,
            commitments: 2,
            valid_ballots,
            receipt_commitment: zkv_core::Digest::ZERO,
        };
        let bytes = to_canonical_bytes(&Signed::sign(result, signer).unwrap()).unwrap();
        verify(&empty, &move |d| {
            std::fs::write(d.join(SIGNED_RESULT), &bytes).unwrap()
        })
    };
    assert!(result(vec![0, 0, 0], 0, &admin).unwrap().valid());
    invalid("votes without a list", result(vec![1, 0, 0], 1, &admin));
    invalid("too few choices", result(vec![0, 0], 0, &admin));
    invalid("another signer", result(vec![0, 0, 0], 0, &key(9)));
    std::fs::remove_dir_all(&dir).unwrap();
}
