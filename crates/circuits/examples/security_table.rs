// SPDX-License-Identifier: MIT OR Apache-2.0

//! Prints the soundness estimates of every profile: `cargo run -p zk-pqc-voting-circuits --example security_table`.
//! Each profile is read off its own circuits (the BabyBear⁸ profile's are the wide suite's), with its own
//! commitment hash; the BabyBear⁸ profile's headline figure is the proven one (docs/decisions.md, "Faz 11b").

use zk_pqc_voting_circuits::security::{
    PROFILES, digest_bht_bits, digest_collision_bits, estimate, query_phase, shapes_of,
    wide_digest_collision_bits,
};

fn main() {
    println!(
        "In-circuit digests: narrow (8 elements) collision {:.1} bits (birthday / NIST view), BHT {:.1} \
         (theoretical); wide (15 elements) collision {:.1} bits. Poseidon2's algebraic analysis is for 128 bits.",
        digest_collision_bits(),
        digest_bht_bits(),
        wide_digest_collision_bits()
    );
    for p in PROFILES {
        let b = p.ballot;
        let (ballot, permit) = shapes_of(&p);
        println!(
            "\n{} — voter proofs: BabyBear^{}, blowup 2^{}, {} queries, {}-bit query grinding, arity 2^{}, {} random \
             codewords, {} salt elements ({:.1} bits), inner layer {:?} (collision {:.1}, capacity {:.1})",
            p.name,
            b.extension_degree,
            b.fri.log_blowup,
            b.fri.num_queries,
            b.fri.query_pow_bits,
            b.fri.max_log_arity,
            b.hiding_random_codewords.unwrap_or(0),
            b.salt_elems,
            b.salt_bits(),
            b.commitment_hash,
            b.commitment_hash.collision_bits(),
            b.commitment_hash.capacity_bits()
        );
        for (proof, shape) in [("ballot", ballot), ("permit", permit)] {
            println!(
                "  {proof} AIR (from_air, deepest tree): width {}, {} constraints, degree {}, 2^{} rows",
                shape.main_width,
                shape.num_constraints,
                shape.max_constraint_degree,
                shape.log_trace_rows
            );
            let e = estimate(&b, &shape);
            for (name, r) in [
                ("legacy", &e.legacy),
                ("conjectured", &e.conjectured),
                ("proven", &e.proven),
            ] {
                let terms: Vec<String> =
                    r.terms.iter().map(|(l, b)| format!("{l} {b:.1}")).collect();
                println!(
                    "  {proof} {name:<12} soundness {:>6.1} (binding: {}), halved (quantum) {:>5.1}, with hash cap {:>6.1} | {}",
                    r.soundness,
                    r.binding,
                    r.quantum_soundness(),
                    r.total(),
                    terms.join(", ")
                );
            }
        }
        match p.aggregation {
            Some(a) => {
                let (legacy, conj) = query_phase(&a);
                println!(
                    "  aggregation: BabyBear^{}, blowup 2^{}, {} queries, {}-bit grinding, arity 2^{}: query phase legacy {legacy:.1}, conjectured {conj:.1}",
                    a.extension_degree,
                    a.fri.log_blowup,
                    a.fri.num_queries,
                    a.fri.query_pow_bits,
                    a.fri.max_log_arity
                );
            }
            None => println!("  no aggregation: every ballot proof is verified on its own"),
        }
    }
}
