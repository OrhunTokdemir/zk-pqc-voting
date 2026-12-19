// SPDX-License-Identifier: MIT OR Apache-2.0

//! A published election in memory: an Arweave gateway and an Ethereum node that hold real records (real
//! signatures, real ballot proofs), answer as the real ones do, and keep every request they got.
//!
//! The tests change single records. [`Net::publish`] posts under the publisher's account, [`Net::post`]
//! under anyone's, as anyone can on Arweave. Every key is a **public test value** from a fixed seed.

#![allow(dead_code)] // the test files need different parts

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use alloy_sol_types::SolCall as _;
use serde_json::{Value, json};
use zk_pqc_voting_verify::Transport;
use zk_pqc_voting_verify::arweave::owner_address;
use zk_pqc_voting_verify::ethereum::record_chain;
use zkv_api::edevlet::EligibilityTree;
use zkv_api::publication::{
    APP_NAME, BallotEntry, BallotList, BallotProofItem, ITEM_FORMAT, IndexChunk, ItemIndex, Kind,
    MAX_CHUNK_BYTES, Part, tag,
};
use zkv_api::voting::{VotingLeaf, VotingTree};
use zkv_api::{API_VERSION, ProofBytes};
use zkv_circuits::ballot::ElectionShape;
use zkv_circuits::receipts::{Receipts, receipt_commitment};
use zkv_circuits::stark::{BallotInput, prove_ballot, serialize};
use zkv_core::codec::to_canonical_bytes;
use zkv_core::field::Digest;
use zkv_core::manifest::{
    ArweaveSettings, Candidate, EthAddress, EthereumSettings, FORMAT_VERSION, Manifest,
    ManifestKeys, NamedAddress, Schedule, SolanaAddress, VoterCriteria, contract,
};
use zkv_core::merkle::MerkleTree;
use zkv_core::profile::{ArweaveProfile, EthProfile};
use zkv_core::statement::{ElectionResult, EligibilityRoot, Permit, Signed, VotingRoot};
use zkv_core::{
    CHAIN_PACKET_VERSION, ChainPacket, ElectionId, RESULT_PACKET_VERSION, ResultPacket, Secret,
    Vote,
};
use zkv_pq_crypto::hash::sha256;
use zkv_pq_crypto::mldsa::{Seed, SigningKey};

mod bindings {
    alloy_sol_types::sol!("../../contracts/src/interfaces/IProofRegistry.sol");
    alloy_sol_types::sol!("../../contracts/src/interfaces/INullifierRegistry.sol");
}
use bindings::{INullifierRegistry, IProofRegistry};

pub const DEPTH: u8 = 3;
pub const CHAIN: u64 = 31_337;
pub const PUBLISHER: SolanaAddress = SolanaAddress([7; 32]);
pub const INSTITUTION: [u8; 20] = [0xaa; 20];
const PROOFS: [u8; 20] = [0x01; 20];
const NULLIFIERS: [u8; 20] = [0x02; 20];

/// Public test keys: 1 = e-Devlet, 2 = administration, 3 = voting server, 9 = nobody in the election.
pub fn key(b: u8) -> SigningKey {
    SigningKey::from_seed(&Seed::from_bytes([b; 32])).unwrap()
}

/// One election and everything published about it, before it is published.
pub struct World {
    pub manifest: Manifest,
    pub eligibility: EligibilityTree,
    pub voting: VotingTree,
    /// Every counted ballot, in N_e order.
    pub ballots: Vec<BallotProofItem>,
    pub list: BallotList,
    pub packet: ChainPacket,
}

impl World {
    /// `voters` voters who all voted (voter i for choice i mod 3), in groups of `2^group_depth`. The
    /// packet's final proof is a placeholder: `tests/final_proof.rs` makes real ones.
    pub fn new(voters: u8, group_depth: u8) -> Self {
        let id = ElectionId::from_bytes(&[voters + 1; 28]).unwrap();
        let secrets: Vec<Secret> = (0..voters)
            .map(|i| Secret::from_bytes([i + 1; 32]))
            .collect();
        let manifest = manifest(id);
        let depth = usize::from(DEPTH);

        let mut leaves: Vec<_> = secrets
            .iter()
            .map(|s| s.registration_key().eligibility_leaf(&id))
            .collect();
        leaves.sort_by_key(|l| *l.digest());
        let tree =
            MerkleTree::build_sorted(leaves.iter().map(|l| *l.digest()).collect(), depth).unwrap();
        let root = EligibilityRoot {
            election_id: id,
            root: tree.root(),
            tree_depth: DEPTH,
            leaf_count: u32::from(voters),
        };
        let eligibility = EligibilityTree {
            v: API_VERSION,
            root: Signed::sign(root, &key(1)).unwrap(),
            leaves,
        };

        let mut leaves: Vec<VotingLeaf> = secrets
            .iter()
            .map(|s| {
                let commitment = s.commitment(&id);
                let permit = Permit {
                    election_id: id,
                    commitment,
                };
                VotingLeaf {
                    commitment,
                    permit: Signed::sign(permit, &key(1)).unwrap(),
                }
            })
            .collect();
        leaves.sort_by_key(|l| *l.commitment.digest());
        let digests = leaves.iter().map(|l| *l.commitment.digest()).collect();
        let tree = MerkleTree::build_sorted(digests, depth).unwrap();
        let root = VotingRoot {
            election_id: id,
            root: tree.root(),
            tree_depth: DEPTH,
            leaf_count: u32::from(voters),
        };
        let voting = VotingTree {
            v: API_VERSION,
            root: Signed::sign(root, &key(2)).unwrap(),
            leaves,
        };

        let ballots = prove_all(voters, &id, &secrets, &tree, manifest.choice_count());

        // Replaced by the count below.
        let nothing = ElectionResult {
            election_id: id,
            tally: vec![],
            eligible: 0,
            commitments: 0,
            valid_ballots: 0,
            receipt_commitment: Digest::ZERO,
        };
        let mut world = Self {
            list: list(id, &ballots),
            packet: ChainPacket {
                version: CHAIN_PACKET_VERSION,
                result: Signed::sign(nothing, &key(2)).unwrap(),
                group_depth,
                groups: 0,
                statement: vec![],
                proof: vec![],
            },
            manifest,
            eligibility,
            voting,
            ballots,
        };
        world.count();
        world
    }

    pub fn id(&self) -> ElectionId {
        self.manifest.election_id
    }

    pub fn shape(&self) -> ElectionShape {
        ElectionShape {
            voting_root: self.voting.root.statement.root,
            election_id: self.id(),
            tree_depth: usize::from(DEPTH),
            choices: self.manifest.choice_count(),
        }
    }

    /// The honest result of the current list, signed by the administration, in a packet.
    pub fn count(&mut self) {
        let n = self.list.entries.len();
        let slots = 1 << self.packet.group_depth;
        let mut tally = vec![0; self.manifest.choice_count() as usize];
        for e in &self.list.entries {
            tally[e.vote.0 as usize] += 1;
        }
        let roots: Vec<Digest> = self
            .list
            .pairs()
            .chunks(slots)
            .map(|g| Receipts::padded(g, slots).unwrap().root())
            .collect();
        self.sign_result(ElectionResult {
            election_id: self.id(),
            tally,
            eligible: self.eligibility.leaves.len() as u32,
            commitments: self.voting.leaves.len() as u32,
            valid_ballots: n as u32,
            receipt_commitment: receipt_commitment(&roots),
        });
        self.packet.groups = n.div_ceil(slots) as u32;
        // Placeholders; an election without a ballot has neither.
        (self.packet.statement, self.packet.proof) = if n == 0 {
            (vec![], vec![])
        } else {
            (vec![1; 57], vec![0xab; 60_000])
        };
    }

    pub fn sign_result(&mut self, result: ElectionResult) {
        self.packet.result = Signed::sign(result, &key(2)).unwrap();
    }

    /// Publishes everything honestly.
    pub fn net(&self) -> Net {
        let only = Part::Only;
        let mut net = Net::new(self.id());
        let manifest = self.manifest.clone().sign(&key(2)).unwrap();
        net.publish(Kind::Manifest, only, manifest.to_canonical_bytes().unwrap());
        let tree = to_canonical_bytes(&self.eligibility).unwrap();
        net.publish(Kind::EligibilityTree, only, tree);
        let tree = to_canonical_bytes(&self.voting).unwrap();
        net.publish(Kind::VotingTree, only, tree);
        for b in &self.ballots {
            net.publish(Kind::BallotProof, Part::Ballot(b.nullifier), b.to_bytes());
        }
        net.publish(Kind::BallotList, only, self.list.to_bytes());
        let packet = self.packet.to_bytes().unwrap();
        net.publish(Kind::AggregateProof, only, packet.clone());
        net.packet = Some(packet);
        net.recorded = self
            .list
            .entries
            .iter()
            .map(|e| e.nullifier.0.to_bytes())
            .collect();
        net
    }
}

/// A **BabyBear⁸** election (docs/decisions.md, "Faz 11b") and everything published about it: the wide trees,
/// real BabyBear⁸ ballot proofs, the wide list, the proofless result packet, and on Ethereum the SHA-256 of
/// each N_e.
pub struct WideWorld {
    pub manifest: Manifest,
    pub eligibility: zkv_api::wide::EligibilityTree,
    pub voting: zkv_api::wide::VotingTree,
    /// Every counted ballot, in N_e order.
    pub ballots: Vec<zkv_api::wide::BallotProofItem>,
    pub list: zkv_api::wide::BallotList,
    pub packet: ResultPacket,
    /// The voters, for their receipts (public test values).
    pub secrets: Vec<Secret>,
}

impl WideWorld {
    /// `voters` voters who all voted (voter i for choice i mod 3).
    pub fn new(voters: u8) -> Self {
        use zkv_api::wide::{EligibilityTree, VotingLeaf, VotingTree};
        use zkv_core::statement::wide::{EligibilityRoot, Permit, VotingRoot};

        let id = ElectionId::from_bytes(&[voters + 101; 28]).unwrap();
        let secrets: Vec<Secret> = (0..voters)
            .map(|i| Secret::from_bytes([i + 101; 32]))
            .collect();
        let mut manifest = manifest(id);
        manifest.proof_profile = zkv_core::manifest::ProofProfile::BabyBear8;
        let depth = usize::from(DEPTH);

        let mut leaves: Vec<_> = secrets
            .iter()
            .map(|s| s.registration_key_wide().eligibility_leaf(&id))
            .collect();
        leaves.sort_by_key(|l| *l.digest());
        let tree =
            MerkleTree::build_sorted(leaves.iter().map(|l| *l.digest()).collect(), depth).unwrap();
        let root = EligibilityRoot {
            election_id: id,
            root: tree.root(),
            tree_depth: DEPTH,
            leaf_count: u32::from(voters),
        };
        let eligibility = EligibilityTree {
            v: API_VERSION,
            root: Signed::sign(root, &key(1)).unwrap(),
            leaves,
        };

        let mut leaves: Vec<VotingLeaf> = secrets
            .iter()
            .map(|s| {
                let commitment = s.commitment_wide(&id);
                let permit = Permit {
                    election_id: id,
                    commitment,
                };
                VotingLeaf {
                    commitment,
                    permit: Signed::sign(permit, &key(1)).unwrap(),
                }
            })
            .collect();
        leaves.sort_by_key(|l| *l.commitment.digest());
        let digests = leaves.iter().map(|l| *l.commitment.digest()).collect();
        let tree = MerkleTree::build_sorted(digests, depth).unwrap();
        let root = VotingRoot {
            election_id: id,
            root: tree.root(),
            tree_depth: DEPTH,
            leaf_count: u32::from(voters),
        };
        let voting = VotingTree {
            v: API_VERSION,
            root: Signed::sign(root, &key(2)).unwrap(),
            leaves,
        };

        let ballots = prove_all_wide(voters, &id, &secrets, &tree, manifest.choice_count());
        let list = wide_list(id, &ballots);
        let nothing = zkv_core::statement::wide::ElectionResult {
            election_id: id,
            tally: vec![],
            eligible: 0,
            commitments: 0,
            valid_ballots: 0,
            receipt_commitment: zkv_core::field::WideDigest::ZERO,
        };
        let mut world = Self {
            packet: ResultPacket {
                version: RESULT_PACKET_VERSION,
                result: Signed::sign(nothing, &key(2)).unwrap(),
            },
            manifest,
            eligibility,
            voting,
            ballots,
            list,
            secrets,
        };
        world.count();
        world
    }

    pub fn id(&self) -> ElectionId {
        self.manifest.election_id
    }

    /// The honest result of the current list, signed by the administration: the receipt commitment folded over
    /// the list (`wide_receipt_commitment`).
    pub fn count(&mut self) {
        let mut tally = vec![0; self.manifest.choice_count() as usize];
        for e in &self.list.entries {
            tally[e.vote.0 as usize] += 1;
        }
        let pairs: Vec<_> = self
            .list
            .entries
            .iter()
            .map(|e| (e.nullifier, e.vote))
            .collect();
        self.sign_result(zkv_core::statement::wide::ElectionResult {
            election_id: self.id(),
            tally,
            eligible: self.eligibility.leaves.len() as u32,
            commitments: self.voting.leaves.len() as u32,
            valid_ballots: pairs.len() as u32,
            receipt_commitment: zkv_circuits::receipts::wide_receipt_commitment(&pairs),
        });
    }

    pub fn sign_result(&mut self, result: zkv_core::statement::wide::ElectionResult) {
        self.packet.result = Signed::sign(result, &key(2)).unwrap();
    }

    /// The server's signed receipt for voter `i`'s ballot with `vote`, as the voter application saves it.
    pub fn receipt(&self, i: usize, vote: Vote) -> Vec<u8> {
        let n = self.secrets[i].nullifier_wide(&self.id());
        let receipt = zkv_core::statement::wide::Receipt::new(self.id(), n, vote);
        serde_json::to_vec(&Signed::sign(receipt, &key(3)).unwrap()).unwrap()
    }

    /// Publishes everything honestly.
    pub fn net(&self) -> Net {
        let only = Part::Only;
        let mut net = Net::new(self.id());
        let manifest = self.manifest.clone().sign(&key(2)).unwrap();
        net.publish(Kind::Manifest, only, manifest.to_canonical_bytes().unwrap());
        let tree = to_canonical_bytes(&self.eligibility).unwrap();
        net.publish(Kind::EligibilityTree, only, tree);
        let tree = to_canonical_bytes(&self.voting).unwrap();
        net.publish(Kind::VotingTree, only, tree);
        for b in &self.ballots {
            net.publish(
                Kind::BallotProof,
                Part::BallotWide(b.nullifier),
                b.to_bytes(),
            );
        }
        net.publish(Kind::BallotList, only, self.list.to_bytes());
        let packet = self.packet.to_bytes().unwrap();
        net.publish(Kind::AggregateProof, only, packet.clone());
        net.packet = Some(packet);
        net.recorded = self.list.nullifier_record();
        net
    }
}

/// [`prove_all`] for a BabyBear⁸ election, proven once per number of voters and test program.
fn prove_all_wide(
    voters: u8,
    id: &ElectionId,
    secrets: &[Secret],
    tree: &MerkleTree<zkv_core::field::WideDigest>,
    choices: u32,
) -> Vec<zkv_api::wide::BallotProofItem> {
    use zkv_circuits::stark_bb8;
    static PROVEN: Mutex<Option<HashMap<u8, Vec<zkv_api::wide::BallotProofItem>>>> =
        Mutex::new(None);
    let mut proven = PROVEN.lock().unwrap_or_else(PoisonError::into_inner);
    let prove = || {
        let mut ballots: Vec<zkv_api::wide::BallotProofItem> = secrets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let vote = Vote(i as u32 % choices);
                let at = tree.position(&s.commitment_wide(id).0).unwrap();
                let (proof, public) = stark_bb8::prove_ballot(&stark_bb8::BallotInput {
                    secret: s,
                    election_id: id,
                    path: &tree.path(at).unwrap(),
                    voting_root: tree.root(),
                    vote,
                    choices,
                })
                .unwrap();
                zkv_api::wide::BallotProofItem {
                    v: API_VERSION,
                    election_id: *id,
                    nullifier: public.nullifier,
                    vote,
                    proof: ProofBytes(stark_bb8::serialize(&proof)),
                }
            })
            .collect();
        ballots.sort_by_key(|b| b.nullifier);
        ballots
    };
    proven
        .get_or_insert_default()
        .entry(voters)
        .or_insert_with(prove)
        .clone()
}

pub fn wide_list(
    id: ElectionId,
    ballots: &[zkv_api::wide::BallotProofItem],
) -> zkv_api::wide::BallotList {
    let entries = ballots
        .iter()
        .map(|b| zkv_api::wide::BallotEntry {
            nullifier: b.nullifier,
            vote: b.vote,
        })
        .collect();
    zkv_api::wide::BallotList::new(id, entries).unwrap()
}

/// Every voter's ballot with its proof, in N_e order. Proving is slow in a debug build and a world depends
/// only on its number of voters, so each is proven once per test program.
fn prove_all(
    voters: u8,
    id: &ElectionId,
    secrets: &[Secret],
    tree: &MerkleTree,
    choices: u32,
) -> Vec<BallotProofItem> {
    static PROVEN: Mutex<Option<HashMap<u8, Vec<BallotProofItem>>>> = Mutex::new(None);
    let mut proven = PROVEN.lock().unwrap_or_else(PoisonError::into_inner);
    let prove = || {
        let mut ballots: Vec<BallotProofItem> = secrets
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let vote = Vote(i as u32 % choices);
                let at = tree.position(&s.commitment(id).0).unwrap();
                let (proof, public) = prove_ballot(&BallotInput {
                    secret: s,
                    election_id: id,
                    path: &tree.path(at).unwrap(),
                    voting_root: tree.root(),
                    vote,
                    choices,
                })
                .unwrap();
                BallotProofItem {
                    v: API_VERSION,
                    election_id: *id,
                    nullifier: public.nullifier,
                    vote,
                    proof: ProofBytes(serialize(&proof)),
                }
            })
            .collect();
        ballots.sort_by_key(|b| b.nullifier);
        ballots
    };
    proven
        .get_or_insert_default()
        .entry(voters)
        .or_insert_with(prove)
        .clone()
}

pub fn list(id: ElectionId, ballots: &[BallotProofItem]) -> BallotList {
    let entries = ballots
        .iter()
        .map(|b| BallotEntry {
            nullifier: b.nullifier,
            vote: b.vote,
        })
        .collect();
    BallotList::new(id, entries).unwrap()
}

fn manifest(election_id: ElectionId) -> Manifest {
    let candidate = |number, name: &str| Candidate {
        number,
        name: name.into(),
        description: String::new(),
        image: None,
    };
    let address = |name: &str, a| NamedAddress {
        name: name.into(),
        address: EthAddress(a),
    };
    Manifest {
        format_version: FORMAT_VERSION,
        election_id,
        name: "Doğrulama testi".into(),
        candidates: vec![candidate(1, "Aday A"), candidate(2, "Aday B")],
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
        proof_profile: zkv_core::manifest::ProofProfile::BabyBear4 { group_size: 4 },
        ethereum: EthereumSettings {
            profile: EthProfile::Anvil,
            chain_id: CHAIN,
            contracts: vec![
                address(contract::NULLIFIER_REGISTRY, NULLIFIERS),
                address(contract::PROOF_REGISTRY, PROOFS),
                address(contract::SSTORE2_STORE, [0x03; 20]),
            ],
            institution_address: EthAddress(INSTITUTION),
        },
        arweave: ArweaveSettings {
            profile: ArweaveProfile::Arlocal,
            publisher: PUBLISHER,
        },
        keys: ManifestKeys {
            e_devlet: key(1).public_key().clone(),
            admin: key(2).public_key().clone(),
            server: key(3).public_key().clone(),
        },
    }
}

/// A data item on the gateway; its id is its position.
struct Stored {
    id: String,
    owner: String,
    tags: Vec<(String, String)>,
    data: Vec<u8>,
}

impl Stored {
    fn is(&self, name: &str, value: &str) -> bool {
        self.tags.iter().any(|(n, v)| n == name && v == value)
    }
}

/// The gateway and the node.
pub struct Net {
    election: String,
    stored: Vec<Stored>,
    /// The bytes the institution registered on Ethereum.
    pub packet: Option<Vec<u8>>,
    /// The 32-byte values it recorded (the N_e, or in a BabyBear⁸ election their SHA-256), and whether it
    /// closed the record.
    pub recorded: Vec<[u8; 32]>,
    pub closed: bool,
    pub chain_id: u64,
    /// Kinds the gateway finds but does not deliver.
    pub withheld: Vec<Kind>,
    pub gateway_down: bool,
    /// The gateway's lists go on forever, with entries nobody asked for.
    pub endless: bool,
    pub node_down: bool,
    /// Every request: what was asked, and the body.
    pub seen: RefCell<Vec<String>>,
}

impl Net {
    pub fn new(election: ElectionId) -> Self {
        Self {
            election: election.to_hex(),
            stored: Vec::new(),
            packet: None,
            recorded: Vec::new(),
            closed: true,
            chain_id: CHAIN,
            withheld: Vec::new(),
            gateway_down: false,
            endless: false,
            node_down: false,
            seen: RefCell::default(),
        }
    }

    pub fn publish(&mut self, kind: Kind, part: Part, bytes: Vec<u8>) {
        self.post(&owner_address(&PUBLISHER), kind, part, bytes);
    }

    /// Posts `bytes` as the item's chunks and index, signed by `owner`.
    pub fn post(&mut self, owner: &str, kind: Kind, part: Part, bytes: Vec<u8>) {
        let (proof_id, layer) = match part {
            Part::Only => (None, None),
            Part::Ballot(n) => (Some(n.0.to_hex()), None),
            Part::BallotWide(n) => (Some(n.0.to_hex()), None),
            Part::Layer(l) => (None, Some(l.to_string())),
        };
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        let mut common = vec![
            pair(tag::APP_NAME, APP_NAME),
            pair(tag::FORMAT, ITEM_FORMAT),
            pair(tag::ELECTION_ID, &self.election),
            pair(tag::KIND, kind.tag()),
        ];
        common.extend(proof_id.as_ref().map(|p| pair(tag::PROOF_ID, p)));
        common.extend(layer.as_ref().map(|l| pair(tag::LAYER, l)));
        let chunks = bytes
            .chunks(MAX_CHUNK_BYTES)
            .map(|c| {
                let mut tags = common.clone();
                tags.push(pair(tag::TYPE, tag::TYPE_CHUNK));
                IndexChunk {
                    id: self.store(owner, tags, c.to_vec()),
                    size: c.len() as u64,
                    sha256: hex::encode(sha256(c)),
                }
            })
            .collect();
        let index = ItemIndex {
            format: ITEM_FORMAT.into(),
            kind,
            election_id: self.election.clone(),
            proof_id,
            layer,
            size: bytes.len() as u64,
            sha256: hex::encode(sha256(&bytes)),
            chunks,
        };
        let mut tags = common;
        tags.push(pair(tag::TYPE, tag::TYPE_INDEX));
        tags.push(pair(tag::SHA256, &index.sha256));
        self.store(owner, tags, serde_json::to_vec(&index).unwrap());
    }

    fn store(&mut self, owner: &str, tags: Vec<(String, String)>, data: Vec<u8>) -> String {
        let id = format!("{:0>43}", self.stored.len());
        self.stored.push(Stored {
            id: id.clone(),
            owner: owner.to_owned(),
            tags,
            data,
        });
        id
    }

    /// Removes every data item of `kind` (emptied in place, since ids are positions).
    pub fn remove(&mut self, kind: Kind) {
        for s in &mut self.stored {
            if s.is(tag::KIND, kind.tag()) {
                s.tags.clear();
                s.data.clear();
            }
        }
    }

    /// Replaces the item of `kind`.
    pub fn replace(&mut self, kind: Kind, part: Part, bytes: Vec<u8>) {
        self.remove(kind);
        self.publish(kind, part, bytes);
    }

    /// Flips one bit in the last chunk of `kind`: a gateway that does not deliver what was posted.
    pub fn corrupt_chunk(&mut self, kind: Kind) {
        let chunk = self
            .stored
            .iter_mut()
            .rev()
            .find(|s| s.is(tag::KIND, kind.tag()) && s.is(tag::TYPE, tag::TYPE_CHUNK))
            .unwrap();
        *chunk.data.last_mut().unwrap() ^= 1;
    }

    /// The GraphQL search: owners and tags filter, pages of `first` after the cursor (a position).
    fn transactions(&self, v: &Value) -> Value {
        if self.endless {
            let junk =
                json!({"cursor": "1", "node": {"id": "", "owner": {"address": ""}, "tags": []}});
            let edges = vec![junk; v["first"].as_u64().unwrap() as usize];
            return json!({"pageInfo": {"hasNextPage": true}, "edges": edges});
        }
        let after: usize = v["after"].as_str().map_or(0, |c| c.parse().unwrap());
        let first = v["first"].as_u64().unwrap() as usize;
        let matches = |s: &Stored| {
            let owner = v["owners"]
                .as_array()
                .is_none_or(|owners| owners.iter().any(|o| *o == s.owner));
            let tags = v["tags"].as_array().unwrap().iter().all(|t| {
                let values = t["values"].as_array().unwrap();
                let name = t["name"].as_str().unwrap();
                values.iter().any(|v| s.is(name, v.as_str().unwrap()))
            });
            owner && tags
        };
        let found: Vec<(usize, &Stored)> = self
            .stored
            .iter()
            .enumerate()
            .skip(after)
            .filter(|(_, s)| matches(s))
            .collect();
        let edges: Vec<Value> = found
            .iter()
            .take(first)
            .map(|(i, s)| {
                let tags: Vec<Value> = s
                    .tags
                    .iter()
                    .map(|(n, v)| json!({"name": n, "value": v}))
                    .collect();
                json!({
                    "cursor": (i + 1).to_string(),
                    "node": {"id": s.id, "owner": {"address": s.owner}, "tags": tags},
                })
            })
            .collect();
        json!({"pageInfo": {"hasNextPage": found.len() > first}, "edges": edges})
    }

    /// The two registries' `get`, as the contracts answer.
    fn eth_call(&self, to: &[u8], data: &[u8], pointers: usize) -> Vec<u8> {
        if to == PROOFS {
            let ask = IProofRegistry::getCall::abi_decode(data).unwrap();
            let mine = ask.writer == INSTITUTION && hex::encode(ask.electionId) == self.election;
            let packet = self.packet.as_deref().filter(|_| mine);
            let record = IProofRegistry::Record {
                createdAt: u64::from(packet.is_some()),
                totalLength: packet.map_or(0, <[u8]>::len) as u32,
                packetSha256: packet.map_or([0; 32], sha256).into(),
                store: [0x03; 20].into(),
                pointers: (0..pointers).map(|i| [i as u8 + 1; 20].into()).collect(),
            };
            IProofRegistry::getCall::abi_encode_returns(&record)
        } else if to == NULLIFIERS {
            let ask = INullifierRegistry::getCall::abi_decode(data).unwrap();
            assert_eq!(ask.writer, INSTITUTION);
            let any = !self.recorded.is_empty();
            let record = INullifierRegistry::Election {
                mode: if any {
                    INullifierRegistry::Mode::Batch
                } else {
                    INullifierRegistry::Mode::None
                },
                closed: any && self.closed,
                count: self.recorded.len() as u32,
                last: [0; 32].into(),
                chain: record_chain(self.recorded.iter().copied()).into(),
            };
            INullifierRegistry::getCall::abi_encode_returns(&record)
        } else {
            Vec::new() // no contract there
        }
    }
}

impl Transport for Net {
    async fn graphql(&self, body: &str) -> Result<Vec<u8>, String> {
        self.seen.borrow_mut().push(format!("graphql {body}"));
        if self.gateway_down {
            return Err("no answer".into());
        }
        let body: Value = serde_json::from_str(body).unwrap();
        let answer = json!({"data": {"transactions": self.transactions(&body["variables"])}});
        Ok(answer.to_string().into_bytes())
    }

    async fn item(&self, id: &str) -> Result<Vec<u8>, String> {
        self.seen.borrow_mut().push(format!("item {id}"));
        let at: usize = id.parse().map_err(|_| "HTTP 400")?;
        let item = self.stored.get(at).ok_or("HTTP 404")?;
        if self.withheld.iter().any(|k| item.is(tag::KIND, k.tag())) {
            return Err("HTTP 404".into());
        }
        Ok(item.data.clone())
    }

    async fn rpc(&self, body: &str) -> Result<Vec<u8>, String> {
        self.seen.borrow_mut().push(format!("rpc {body}"));
        if self.node_down {
            return Err("no answer".into());
        }
        let body: Value = serde_json::from_str(body).unwrap();
        let bytes = |v: &Value| hex::decode(&v.as_str().unwrap()[2..]).unwrap();
        let text = |b: &[u8]| format!("0x{}", hex::encode(b));
        // The packet in chunks of 24,000 bytes, as the SSTORE2 store splits it; pointer i = [i + 1; 20].
        let chunks: Vec<&[u8]> = self.packet.iter().flat_map(|p| p.chunks(24_000)).collect();
        let result = match body["method"].as_str().unwrap() {
            "eth_chainId" => format!("0x{:x}", self.chain_id),
            "eth_getCode" => {
                let at = usize::from(bytes(&body["params"][0])[0]) - 1;
                // A STOP byte before the data.
                chunks
                    .get(at)
                    .map_or("0x".into(), |c| text(&[&[0], *c].concat()))
            }
            "eth_call" => {
                let call = &body["params"][0];
                text(&self.eth_call(&bytes(&call["to"]), &bytes(&call["input"]), chunks.len()))
            }
            other => panic!("unexpected method {other}"),
        };
        Ok(json!({"jsonrpc": "2.0", "id": 1, "result": result})
            .to_string()
            .into_bytes())
    }
}
