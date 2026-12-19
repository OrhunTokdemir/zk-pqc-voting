// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the administration's tool refuses to sign, whatever a server sends. No services and no database:
//! the checks of `sign.rs` on good and altered input, and the signature of the OHTTP key configuration,
//! which needs no server at all.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use zk_pqc_voting_admin_cli::clients::Clients;
use zk_pqc_voting_admin_cli::commands::{App, KeySource};
use zk_pqc_voting_admin_cli::flow::Flow;
use zk_pqc_voting_admin_cli::keyfile;
use zk_pqc_voting_admin_cli::show;
use zk_pqc_voting_admin_cli::sign::{
    AnyResult, check_draft, check_eligibility, check_published, check_result, check_voting_root,
};
use zk_pqc_voting_admin_cli::text::Lang;
use zkv_api::admin::Draft;
use zkv_api::edevlet::EligibilityTree;
use zkv_api::images::CandidateImage;
use zkv_api::ohttp::{OhttpKeysResponse, verify_ohttp_keys};
use zkv_api::publication::BallotList;
use zkv_api::voting::{ElectionInfo, ElectionPhase, VotingLeaf, VotingTreeDraft};
use zkv_api::{API_VERSION, ImageBytes};
use zkv_circuits::publish::save_empty;
use zkv_core::codec::to_canonical_bytes;
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::EthProfile;
use zkv_core::statement::{ElectionResult, EligibilityRoot, Permit, Signed, VotingRoot};
use zkv_core::{Digest, ElectionId, EligibilityLeaf};
use zkv_net::client::{Client, Endpoint};
use zkv_ohttp::{GatewayKey, Kem, encode_list};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::SigningKey;

fn draft() -> Draft {
    Draft {
        v: API_VERSION,
        manifest: manifest(),
        images: vec![CandidateImage {
            number: 1,
            data: ImageBytes(PICTURE.to_vec()),
        }],
    }
}

type Change<'a, T> = (&'a str, Box<dyn Fn(&mut T) + 'a>);

#[test]
fn a_draft_with_anything_else_in_it_is_refused() {
    let id = manifest().election_id;
    check_draft(&draft(), &id, &trust(), START).unwrap();
    let other = key(9).public_key().clone();
    let changes: Vec<Change<Draft>> = vec![
        // Whoever holds these keys decides who may vote, what is signed and which ballots are receipted.
        (
            "e-Devlet's key",
            Box::new(|d| d.manifest.keys.e_devlet = other.clone()),
        ),
        (
            "the administration's key",
            Box::new(|d| d.manifest.keys.admin = other.clone()),
        ),
        (
            "the server's key",
            Box::new(|d| d.manifest.keys.server = other.clone()),
        ),
        (
            "another network",
            Box::new(|d| {
                d.manifest.ethereum.profile = EthProfile::Sepolia;
                d.manifest.ethereum.chain_id = 11_155_111;
            }),
        ),
        (
            "another election",
            Box::new(|d| d.manifest.election_id = ElectionId::from_bytes(&[6; 28]).unwrap()),
        ),
        ("a missing picture", Box::new(|d| d.images.clear())),
        ("another picture", Box::new(|d| d.images[0].data.0.push(0))),
        (
            "a picture of nobody",
            Box::new(|d| {
                let mut extra = d.images[0].clone();
                extra.number = 2;
                d.images.push(extra);
            }),
        ),
        (
            "an impossible schedule",
            Box::new(|d| d.manifest.schedule.voting_end = d.manifest.schedule.voting_start),
        ),
        (
            "a past cutoff",
            Box::new(|d| {
                d.manifest.schedule.registration_cutoff = START;
            }),
        ),
    ];
    for (what, change) in changes {
        let mut d = draft();
        change(&mut d);
        assert!(check_draft(&d, &id, &trust(), START).is_err(), "{what}");
    }
}

#[test]
fn a_published_manifest_must_be_the_administrations_own() {
    let id = manifest().election_id;
    let info = |signer| ElectionInfo {
        v: API_VERSION,
        manifest: manifest().sign(signer).unwrap(),
        phase: ElectionPhase::Preparation,
        preparation_end: None,
    };
    let own = admin();
    check_published(&info(&own), &id, &trust()).unwrap();
    let mut changed = info(&own);
    changed.manifest.manifest.name.push('!');
    assert!(check_published(&changed, &id, &trust()).is_err());
    let another = ElectionId::from_bytes(&[6; 28]).unwrap();
    assert!(check_published(&info(&own), &another, &trust()).is_err());
}

/// The voting tree of `voters`, each with a permit signed by `signer`.
fn voting_tree(voters: &[u8], signer: u8) -> VotingTreeDraft {
    let m = manifest();
    let mut leaves: Vec<VotingLeaf> = voters
        .iter()
        .map(|b| {
            let commitment = voter(*b).commitment(&m.election_id);
            let permit = Permit {
                election_id: m.election_id,
                commitment,
            };
            VotingLeaf {
                commitment,
                permit: Signed::sign(permit, &key(signer)).unwrap(),
            }
        })
        .collect();
    leaves.sort_by(|a, b| a.commitment.digest().cmp(b.commitment.digest()));
    let digests = leaves.iter().map(|l| *l.commitment.digest()).collect();
    let tree = MerkleTree::build_sorted(digests, usize::from(m.tree_depth)).unwrap();
    VotingTreeDraft {
        v: API_VERSION,
        root: VotingRoot {
            election_id: m.election_id,
            root: tree.root(),
            leaf_count: leaves.len() as u32,
            tree_depth: m.tree_depth,
        },
        leaves,
    }
}

#[test]
fn a_voting_tree_with_a_stranger_in_it_is_refused() {
    let m = manifest();
    let edevlet = key(1).public_key().clone();
    let check = |d: &VotingTreeDraft| check_voting_root(d, &m.election_id, m.tree_depth, &edevlet);
    check(&voting_tree(&[1, 2, 3], 1)).unwrap();
    // Permits that e-Devlet did not sign: voters added by the server.
    assert!(check(&voting_tree(&[1, 2, 3], 3)).is_err());
    // A left-out voter, with the root and the count of the whole tree.
    let mut short = voting_tree(&[1, 2, 3], 1);
    short.leaves.pop();
    assert!(check(&short).is_err());
    let mut swapped = voting_tree(&[1, 2, 3], 1);
    swapped.root.root = voting_tree(&[1, 2], 1).root.root;
    assert!(check(&swapped).is_err());
}

#[test]
fn the_number_of_eligible_voters_comes_from_e_devlets_signature() {
    let m = manifest();
    let mut leaves: Vec<EligibilityLeaf> = [1u8, 2, 3]
        .iter()
        .map(|b| {
            voter(*b)
                .registration_key()
                .eligibility_leaf(&m.election_id)
        })
        .collect();
    leaves.sort_by(|a, b| a.digest().cmp(b.digest()));
    let digests = leaves.iter().map(|l| *l.digest()).collect();
    let tree = MerkleTree::build_sorted(digests, usize::from(m.tree_depth)).unwrap();
    let signed = |signer: u8, leaf_count: u32| EligibilityTree {
        v: API_VERSION,
        root: Signed::sign(
            EligibilityRoot {
                election_id: m.election_id,
                root: tree.root(),
                leaf_count,
                tree_depth: m.tree_depth,
            },
            &key(signer),
        )
        .unwrap(),
        leaves: leaves.clone(),
    };
    let edevlet = key(1).public_key().clone();
    let check = |t: &EligibilityTree| check_eligibility(t, &m.election_id, m.tree_depth, &edevlet);
    assert_eq!(check(&signed(1, 3)), Ok(3));
    assert!(check(&signed(3, 3)).is_err());
    assert!(check(&signed(1, 4)).is_err());
}

#[test]
fn a_result_that_its_folder_does_not_show_is_refused() {
    let m = manifest();
    let id = m.election_id;
    let folder = Folder::new();
    let root = |leaf_count: u32, signer: &SigningKey| {
        let mut root = voting_tree(&[1, 2], 1).root;
        root.leaf_count = leaf_count;
        to_canonical_bytes(&Signed::sign(root, signer).unwrap()).unwrap()
    };
    let save = |m: &zkv_core::manifest::Manifest, root: &[u8]| {
        let _ = std::fs::remove_dir_all(folder.path());
        save_empty(
            folder.path(),
            &m.clone()
                .sign(&admin())
                .unwrap()
                .to_canonical_bytes()
                .unwrap(),
            root,
            &BallotList::new(id, vec![]).unwrap().to_bytes(),
        )
        .unwrap();
    };
    let result = ElectionResult {
        election_id: id,
        tally: vec![0, 0, 0],
        eligible: 3,
        commitments: 2,
        valid_ballots: 0,
        receipt_commitment: Digest::ZERO,
    };
    save(&m, &root(2, &admin()));
    let check = |r: &ElectionResult| {
        check_result(
            folder.path(),
            &m,
            &AnyResult::Narrow(r.clone()),
            3,
            &mut |_| {},
        )
    };
    let lines = check(&result).unwrap();
    assert!(!lines.is_empty() && lines.iter().all(|l| l.starts_with("ok")));

    // A draft that claims something else.
    let changes: Vec<Change<ElectionResult>> = vec![
        ("votes", Box::new(|r| r.tally[0] = 1)),
        ("a count", Box::new(|r| r.valid_ballots = 1)),
        (
            "fewer choices",
            Box::new(|r| {
                r.tally.pop();
            }),
        ),
        ("more eligible voters", Box::new(|r| r.eligible = 4)),
        ("fewer prepared voters", Box::new(|r| r.commitments = 1)),
        (
            "another receipt commitment",
            Box::new(|r| r.receipt_commitment = Digest::from_bytes(&[5; 32]).unwrap()),
        ),
        (
            "another election",
            Box::new(|r| r.election_id = ElectionId::from_bytes(&[6; 28]).unwrap()),
        ),
    ];
    for (what, change) in changes {
        let mut r = result.clone();
        change(&mut r);
        assert!(check(&r).is_err(), "{what}");
    }

    // The folder of another manifest of the same election, and a voting root of another signer.
    let mut renamed = m.clone();
    renamed.name.push('!');
    save(&renamed, &root(2, &admin()));
    let e = check(&result).unwrap_err();
    assert!(e.contains("another manifest"), "{e}");
    save(&m, &root(2, &key(3)));
    assert!(check(&result).is_err());
}

/// A **BabyBear⁸** election (docs/decisions.md, "Faz 11b"): its wide voting tree, and a result that is signed
/// only as the recount of every ballot's own BabyBear⁸ proof in its folder. Real proofs of two ballots: a few
/// seconds.
#[test]
fn a_babybear8_election_is_signed_only_as_its_recount() {
    use zk_pqc_voting_admin_cli::sign::check_voting_root_wide;
    use zk_pqc_voting_verifier_cli::NULLIFIERS;
    use zkv_api::ProofBytes;
    use zkv_api::wide;
    use zkv_circuits::publish::{MANIFEST, VOTING_ROOT, ballot_path, save_ballots};
    use zkv_circuits::receipts::wide_receipt_commitment;
    use zkv_circuits::stark_bb8;
    use zkv_core::Vote;
    use zkv_core::statement::wide::{ElectionResult, Permit, VotingRoot};

    let mut m = manifest();
    m.proof_profile = zkv_core::manifest::ProofProfile::BabyBear8;
    let id = m.election_id;
    let edevlet = key(1).public_key().clone();

    // The wide voting tree, every C_e with e-Devlet's wide permit.
    let tree_of = |voters: &[u8], signer: u8| {
        let mut leaves: Vec<wide::VotingLeaf> = voters
            .iter()
            .map(|b| {
                let commitment = voter(*b).commitment_wide(&id);
                let permit = Permit {
                    election_id: id,
                    commitment,
                };
                wide::VotingLeaf {
                    commitment,
                    permit: Signed::sign(permit, &key(signer)).unwrap(),
                }
            })
            .collect();
        leaves.sort_by(|a, b| a.commitment.digest().cmp(b.commitment.digest()));
        let digests = leaves.iter().map(|l| *l.commitment.digest()).collect();
        let tree = MerkleTree::build_sorted(digests, usize::from(m.tree_depth)).unwrap();
        (
            wide::VotingTreeDraft {
                v: API_VERSION,
                root: VotingRoot {
                    election_id: id,
                    root: tree.root(),
                    leaf_count: leaves.len() as u32,
                    tree_depth: m.tree_depth,
                },
                leaves,
            },
            tree,
        )
    };
    let check_root =
        |d: &wide::VotingTreeDraft| check_voting_root_wide(d, &id, m.tree_depth, &edevlet);
    let (draft, tree) = tree_of(&[1, 2], 1);
    check_root(&draft).unwrap();
    assert!(
        check_root(&tree_of(&[1, 2], 3).0).is_err(),
        "permits of another signer"
    );
    let mut short = draft.clone();
    short.leaves.pop();
    assert!(check_root(&short).is_err(), "a left-out voter");

    // Both voters vote; the aggregator's folder: manifest, signed root, list, items, the SHA-256 N_e record.
    let mut items: Vec<wide::BallotProofItem> = [1u8, 2]
        .iter()
        .map(|b| {
            let secret = voter(*b);
            let vote = Vote(u32::from(*b) % m.choice_count());
            let path = tree
                .path(tree.position(&secret.commitment_wide(&id).0).unwrap())
                .unwrap();
            let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
                secret: &secret,
                election_id: &id,
                path: &path,
                voting_root: tree.root(),
                vote,
                choices: m.choice_count(),
            })
            .unwrap();
            wide::BallotProofItem {
                v: API_VERSION,
                election_id: id,
                nullifier: public.nullifier,
                vote,
                proof: ProofBytes(stark_bb8::serialize(&proof)),
            }
        })
        .collect();
    items.sort_by_key(|i| i.nullifier);
    let entries = items
        .iter()
        .map(|i| wide::BallotEntry {
            nullifier: i.nullifier,
            vote: i.vote,
        })
        .collect();
    let list = wide::BallotList::new(id, entries).unwrap();
    let folder = Folder::new();
    let signed_root = Signed::sign(draft.root.clone(), &admin()).unwrap();
    let write = || {
        let d = folder.path();
        let _ = std::fs::remove_dir_all(d);
        std::fs::create_dir_all(d).unwrap();
        let signed_manifest = m.clone().sign(&admin()).unwrap();
        std::fs::write(
            d.join(MANIFEST),
            signed_manifest.to_canonical_bytes().unwrap(),
        )
        .unwrap();
        std::fs::write(
            d.join(VOTING_ROOT),
            to_canonical_bytes(&signed_root).unwrap(),
        )
        .unwrap();
        let bytes: Vec<Vec<u8>> = items.iter().map(wide::BallotProofItem::to_bytes).collect();
        save_ballots(d, &list.to_bytes(), &bytes).unwrap();
        std::fs::write(d.join(NULLIFIERS), list.nullifier_record().concat()).unwrap();
    };
    write();

    let pairs: Vec<_> = list.entries.iter().map(|e| (e.nullifier, e.vote)).collect();
    let mut tally = vec![0u32; m.choice_count() as usize];
    for e in &list.entries {
        tally[e.vote.0 as usize] += 1;
    }
    let result = ElectionResult {
        election_id: id,
        tally,
        eligible: 3,
        commitments: 2,
        valid_ballots: 2,
        receipt_commitment: wide_receipt_commitment(&pairs),
    };
    let check = |r: &AnyResult| check_result(folder.path(), &m, r, 3, &mut |_| {});
    let lines = check(&AnyResult::Wide(result.clone())).unwrap();
    assert!(
        lines.iter().any(|l| l.contains("full recount")),
        "{lines:?}"
    );

    // What is shown before signing names the profile.
    let shown = printed(&show::result(
        Lang::En,
        &m,
        &AnyResult::Wide(result.clone()),
    ));
    assert!(shown.contains("BabyBear⁸"), "{shown}");

    // A draft that claims something else, or the other profile's result.
    let changes: Vec<Change<ElectionResult>> = vec![
        ("votes", Box::new(|r| r.tally.swap(0, 1))),
        ("a count", Box::new(|r| r.valid_ballots = 1)),
        ("more eligible voters", Box::new(|r| r.eligible = 4)),
        (
            "another receipt commitment",
            Box::new(|r| r.receipt_commitment = wide_receipt_commitment(&pairs[..1])),
        ),
    ];
    for (what, change) in changes {
        let mut r = result.clone();
        change(&mut r);
        assert!(check(&AnyResult::Wide(r)).is_err(), "{what}");
    }
    let narrow = zkv_core::statement::ElectionResult {
        election_id: id,
        tally: result.tally.clone(),
        eligible: 3,
        commitments: 2,
        valid_ballots: 2,
        receipt_commitment: Digest::ZERO,
    };
    assert!(
        check(&AnyResult::Narrow(narrow)).is_err(),
        "a BabyBear⁴ result"
    );

    // A folder whose ballot proof does not verify is not signed.
    let path = ballot_path(folder.path(), 0);
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert!(
        check(&AnyResult::Wide(result.clone())).is_err(),
        "a broken proof"
    );
    write();
    check(&AnyResult::Wide(result)).unwrap();
}

/// The lines as the terminal prints them.
fn printed(lines: &[show::Line]) -> String {
    let lines: Vec<String> = lines.iter().map(show::Line::terminal).collect();
    lines.join("\n")
}

#[test]
fn everything_signed_is_shown() {
    let m = manifest();
    let text = printed(&show::manifest(Lang::Tr, &m, &draft().images));
    for part in [
        "İmza aracı testi",
        &m.election_id.to_hex(),
        "1. Aday A",
        "Birinci aday",
        "JPEG",
        &hex::encode(m.candidates[0].image.unwrap().0),
        "2. Aday B",
        "resim yok",
        "Boş oy: var",
        "en az 18 yaş; bütün iller",
        "Kayıt kesimi: 2027-01-15 12:00:00",
        "en çok 8 seçmen",
        "anvil (chain id 31337)",
        "proof-registry",
        &zk_pqc_voting_admin_cli::keyfile::fingerprint(&m.keys.e_devlet),
    ] {
        assert!(text.contains(part), "{part:?} in:\n{text}");
    }
    // A name cannot draw over the lines around it.
    let mut hostile = m;
    hostile.candidates[0].name = "Aday A\u{1b}[1A\u{202E}".into();
    let text = printed(&show::manifest(Lang::En, &hostile, &[]));
    assert!(!text.contains('\u{1b}') && !text.contains('\u{202E}'));
}

/// The whole `sign ohttp-keys` command: nothing is written without the confirmation, what is written is what
/// a voter's device accepts, and a file that exists stays unless asked otherwise.
#[test]
fn the_gateways_key_configuration_is_signed_for_the_devices() {
    let folder = Folder::new();
    let key_file = folder.path().join("admin-key.json");
    keyfile::create_from(&key_file, PASSWORD, &ADMIN_SEED).unwrap();
    let config = GatewayKey::derive(Kem::XWing, &[7; 32])
        .unwrap()
        .config()
        .clone();
    let bytes = encode_list(std::slice::from_ref(&config));
    let input = folder.path().join("printed.txt");
    let printed = format!(
        "kem: {}\nkey_id: {}\nkey_configs: {}\nsha256: {}\n",
        config.kem.name(),
        config.key_id,
        hex::encode(&bytes),
        hex::encode(sha256(&bytes))
    );
    std::fs::write(&input, &printed).unwrap();
    let output = folder.path().join("signed.json");
    // Nothing listens there: this command asks no server.
    let nowhere = || {
        Client::new(
            Endpoint::parse("http://127.0.0.1:9").unwrap(),
            None,
            Duration::from_secs(1),
            1 << 20,
        )
        .unwrap()
    };
    let run = |terminal: &mut Scripted, days, replace| {
        App {
            lang: Lang::En,
            flow: Flow {
                trust: trust(),
                clients: Clients {
                    admin_api: nowhere(),
                    voting: nowhere(),
                    e_devlet: nowhere(),
                    e_devlet_anonymous: nowhere(),
                },
                clock: Arc::new(|| START),
            },
            key: KeySource::File(key_file.clone()),
            terminal,
        }
        .sign_ohttp_keys(&input, &output, days, replace)
    };
    let mut t = Scripted::refusing();
    assert!(run(&mut t, 30, false).is_err() && !output.exists());
    t.shows(&hex::encode(sha256(&bytes)));
    t.shows("Valid until: 2027-02-14 11:00:00 (30 days)");

    run(&mut Scripted::new(), 30, false).unwrap();
    let read = || -> OhttpKeysResponse {
        serde_json::from_slice(&std::fs::read(&output).unwrap()).unwrap()
    };
    let day = 86_400;
    let accepted = |now| verify_ohttp_keys(&read(), admin().public_key(), now).is_ok();
    assert!(accepted(START) && accepted(START + 29 * day) && !accepted(START + 31 * day));
    assert_eq!(read().signed.statement.key_configs.0, bytes);

    let e = run(&mut Scripted::new(), 60, false).unwrap_err();
    assert!(e.contains("--replace"), "{e}");
    assert!(!accepted(START + 31 * day));
    run(&mut Scripted::new(), 60, true).unwrap();
    assert!(accepted(START + 31 * day));

    // A configuration that was changed on the way here.
    std::fs::write(&input, printed.replacen("sha256: ", "sha256: 0", 1)).unwrap();
    let mut t = Scripted::new();
    assert!(run(&mut t, 30, true).is_err() && t.asked.is_empty());
}
