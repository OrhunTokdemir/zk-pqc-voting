// SPDX-License-Identifier: MIT OR Apache-2.0

//! End to end: a small election is aggregated (3 ballots, groups of 2, merged), written as a result
//! folder with its ballot list and ballots, and verified from scratch, its full recount included; then every
//! kind of tampering is rejected. Heavy (recursive proofs): ignored by default, `make test-heavy`. An election
//! without a counted ballot has no proof, and a BabyBear⁸ election's folder has no aggregate proof; those tests
//! are light and always run.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use zk_pqc_voting_verifier_cli::{NULLIFIERS, Outcome, ReceiptCommitment, Report, verify_result};
use zkv_api::publication::{BallotEntry, BallotList, BallotProofItem};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::ballot::{Ballot, ElectionShape};
use zkv_circuits::election::{Options, aggregate_election};
use zkv_circuits::publish::{
    BALLOT_LIST, BALLOTS, ELECTION, ElectionFile, FINAL, MANIFEST, SIGNED_RESULT, VOTING_ROOT,
    ballot_path, group_path, save_ballots, save_empty, save_result,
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
        // The published list, every ballot's item in its order, and the N_e for Ethereum, as the aggregator
        // writes them.
        let mut sorted = ballots.clone();
        sorted.sort_by_key(|b| b.nullifier);
        let entries = sorted
            .iter()
            .map(|b| BallotEntry {
                nullifier: b.nullifier,
                vote: b.vote,
            })
            .collect();
        let list = BallotList::new(id, entries).unwrap();
        let items: Vec<Vec<u8>> = sorted
            .iter()
            .map(|b| {
                BallotProofItem {
                    v: API_VERSION,
                    election_id: id,
                    nullifier: b.nullifier,
                    vote: b.vote,
                    proof: ProofBytes(b.proof.clone()),
                }
                .to_bytes()
            })
            .collect();
        save_ballots(&dir, &list.to_bytes(), &items).unwrap();
        let record: Vec<u8> = sorted
            .iter()
            .flat_map(|b| b.nullifier.0.to_bytes())
            .collect();
        std::fs::write(dir.join(NULLIFIERS), record).unwrap();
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
            let ReceiptCommitment::Narrow(receipt_commitment) = o.receipt_commitment else {
                panic!("a BabyBear⁴ outcome");
            };
            let result = ElectionResult {
                election_id: manifest.election_id,
                tally,
                eligible: 3,
                commitments: 3,
                valid_ballots: o.valid_ballots,
                receipt_commitment,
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

    // The full recount (docs/decisions.md, "Faz 11b"): the ballots must be there, be the listed ones, verify,
    // and the list must give what the aggregate proof says.
    invalid(
        "no ballots",
        verify_tampered("no-ballots", |d| {
            std::fs::remove_dir_all(d.join(BALLOTS)).unwrap();
        }),
    );
    invalid(
        "a ballot missing",
        verify_tampered("ballot-missing", |d| {
            std::fs::remove_file(ballot_path(d, 1)).unwrap();
        }),
    );
    invalid(
        "an extra ballot",
        verify_tampered("ballot-extra", |d| {
            std::fs::copy(ballot_path(d, 0), ballot_path(d, 3)).unwrap();
        }),
    );
    invalid(
        "two ballots swapped",
        verify_tampered("ballot-swapped", |d| {
            let (a, b) = (ballot_path(d, 0), ballot_path(d, 2));
            let (x, y) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
            std::fs::write(&a, y).unwrap();
            std::fs::write(&b, x).unwrap();
        }),
    );
    invalid(
        "a flipped proof byte",
        verify_tampered("ballot-flipped", |d| {
            let path = ballot_path(d, 1);
            let mut bytes = std::fs::read(&path).unwrap();
            let at = bytes.len() / 2;
            bytes[at] ^= 1;
            std::fs::write(path, bytes).unwrap();
        }),
    );
    invalid(
        "another vote in an item and the list",
        verify_tampered("ballot-vote", |d| {
            let path = ballot_path(d, 0);
            let mut item = BallotProofItem::from_bytes(&std::fs::read(&path).unwrap()).unwrap();
            item.vote = Vote((item.vote.0 + 1) % 3);
            std::fs::write(&path, item.to_bytes()).unwrap();
            let mut list =
                BallotList::from_bytes(&std::fs::read(d.join(BALLOT_LIST)).unwrap()).unwrap();
            list.entries[0].vote = item.vote;
            std::fs::write(d.join(BALLOT_LIST), list.to_bytes()).unwrap();
        }),
    );
    invalid(
        "a ballot left out of the N_e record",
        verify_tampered("nullifiers", |d| {
            let mut record = std::fs::read(d.join(NULLIFIERS)).unwrap();
            record.truncate(64);
            std::fs::write(d.join(NULLIFIERS), record).unwrap();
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
        receipt_commitment: ReceiptCommitment::Narrow(zkv_core::Digest::ZERO),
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

/// A **BabyBear⁸** election's folder (docs/decisions.md, "Faz 11b"): no aggregate proof, the wide voting root, and
/// an outcome that is the recount of every ballot's own BabyBear⁸ proof. Every change is refused.
#[test]
fn a_babybear8_folder_is_its_recount() {
    use zkv_circuits::receipts::wide_receipt_commitment;
    use zkv_circuits::stark_bb8;
    use zkv_core::statement::wide::{ElectionResult, VotingRoot};

    let admin = key(2);
    let id = ElectionId::random().unwrap();
    let mut m = manifest(id, &admin);
    m.proof_profile = zkv_core::manifest::ProofProfile::BabyBear8;
    let choices = m.choice_count();
    let signed_manifest = m.sign(&admin).unwrap().to_canonical_bytes().unwrap();
    let voters: Vec<Secret> = (0..3).map(|_| Secret::random().unwrap()).collect();
    let voting = MerkleTree::build_sorted(
        voters.iter().map(|s| s.commitment_wide(&id).0).collect(),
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
    let mut items: Vec<zkv_api::wide::BallotProofItem> = voters
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let vote = Vote(i as u32 % choices);
            let path = voting
                .path(voting.position(&s.commitment_wide(&id).0).unwrap())
                .unwrap();
            let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
                secret: s,
                election_id: &id,
                path: &path,
                voting_root: voting.root(),
                vote,
                choices,
            })
            .unwrap();
            zkv_api::wide::BallotProofItem {
                v: API_VERSION,
                election_id: id,
                nullifier: public.nullifier,
                vote,
                proof: ProofBytes(stark_bb8::serialize(&proof)),
            }
        })
        .collect();
    items.sort_by_key(|b| b.nullifier);
    let list = zkv_api::wide::BallotList::new(
        id,
        items
            .iter()
            .map(|b| zkv_api::wide::BallotEntry {
                nullifier: b.nullifier,
                vote: b.vote,
            })
            .collect(),
    )
    .unwrap();
    let pairs: Vec<_> = list.entries.iter().map(|e| (e.nullifier, e.vote)).collect();
    let commitment = wide_receipt_commitment(&pairs);

    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("verifier-bb8");
    let verify = |change: &dyn Fn(&Path)| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(MANIFEST), &signed_manifest).unwrap();
        std::fs::write(dir.join(VOTING_ROOT), to_canonical_bytes(&root).unwrap()).unwrap();
        let bytes: Vec<Vec<u8>> = items.iter().map(|i| i.to_bytes()).collect();
        save_ballots(&dir, &list.to_bytes(), &bytes).unwrap();
        std::fs::write(dir.join(NULLIFIERS), list.nullifier_record().concat()).unwrap();
        change(&dir);
        verify_result(&dir, Some(admin.public_key()), &mut |_| {})
    };
    let invalid = |name: &str, r: Result<Report, String>| {
        assert!(
            r.is_err() || r.is_ok_and(|r| !r.valid()),
            "{name}: accepted"
        );
    };

    let r = verify(&|_| {}).unwrap();
    assert!(r.valid(), "{:?}", r.checks);
    assert_eq!(r.prepared, Some(3));
    let outcome = r.outcome.unwrap();
    assert_eq!(
        outcome,
        Outcome {
            valid_ballots: 3,
            tally: vec![1, 1, 1],
            receipt_commitment: ReceiptCommitment::Wide(commitment),
        }
    );

    // The signed result: exactly this outcome, by the administration.
    let signed = |tally: Vec<u32>, signer: &SigningKey| {
        let result = ElectionResult {
            election_id: id,
            tally,
            eligible: 3,
            commitments: 3,
            valid_ballots: 3,
            receipt_commitment: commitment,
        };
        let bytes = to_canonical_bytes(&Signed::sign(result, signer).unwrap()).unwrap();
        verify(&move |d| std::fs::write(d.join(SIGNED_RESULT), &bytes).unwrap())
    };
    assert!(signed(vec![1, 1, 1], &admin).unwrap().valid());
    invalid("another tally", signed(vec![2, 1, 0], &admin));
    invalid("another signer", signed(vec![1, 1, 1], &key(9)));

    invalid(
        "a ballot missing",
        verify(&|d| std::fs::remove_file(ballot_path(d, 2)).unwrap()),
    );
    invalid(
        "an extra ballot",
        verify(&|d| {
            std::fs::copy(ballot_path(d, 0), ballot_path(d, 3)).unwrap();
        }),
    );
    invalid(
        "a flipped proof byte",
        verify(&|d| {
            let path = ballot_path(d, 1);
            let mut bytes = std::fs::read(&path).unwrap();
            let at = bytes.len() / 2;
            bytes[at] ^= 1;
            std::fs::write(path, bytes).unwrap();
        }),
    );
    invalid(
        "another vote in an item and the list",
        verify(&|d| {
            let mut item = items[0].clone();
            item.vote = Vote((item.vote.0 + 1) % 3);
            std::fs::write(ballot_path(d, 0), item.to_bytes()).unwrap();
            let mut changed = list.clone();
            changed.entries[0].vote = item.vote;
            std::fs::write(d.join(BALLOT_LIST), changed.to_bytes()).unwrap();
        }),
    );
    invalid(
        "the N_e themselves instead of their SHA-256",
        verify(&|d| {
            let raw: Vec<u8> = list
                .entries
                .iter()
                .flat_map(|e| e.nullifier.0.to_bytes()[..32].to_vec())
                .collect();
            std::fs::write(d.join(NULLIFIERS), raw).unwrap();
        }),
    );
    invalid(
        "no N_e record",
        verify(&|d| std::fs::remove_file(d.join(NULLIFIERS)).unwrap()),
    );
    invalid(
        "an aggregation file beside it",
        verify(&|d| std::fs::write(d.join(ELECTION), b"{}").unwrap()),
    );
    invalid(
        "a BabyBear⁴ voting root",
        verify(&|d| {
            let narrow = zkv_core::statement::VotingRoot {
                election_id: id,
                root: zkv_core::Digest::ZERO,
                leaf_count: 3,
                tree_depth: DEPTH,
            };
            let narrow = Signed::sign(narrow, &admin).unwrap();
            std::fs::write(d.join(VOTING_ROOT), to_canonical_bytes(&narrow).unwrap()).unwrap();
        }),
    );
    invalid(
        "a root of another signer",
        verify(&|d| {
            let forged = Signed::sign(root.statement.clone(), &key(9)).unwrap();
            std::fs::write(d.join(VOTING_ROOT), to_canonical_bytes(&forged).unwrap()).unwrap();
        }),
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
