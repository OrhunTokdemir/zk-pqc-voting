// SPDX-License-Identifier: MIT OR Apache-2.0

//! Prints the soundness estimates of every profile: `cargo run -p zk-pqc-voting-circuits --example security_table`.

use zk_pqc_voting_circuits::security::{
    PROFILES, ballot_shape, digest_bht_bits, digest_collision_bits, estimate, permit_shape,
    query_phase,
};

fn main() {
    println!(
        "Commitment hash (8 BabyBear elements): collision {:.1} bits (birthday / NIST view), BHT {:.1} (theoretical)",
        digest_collision_bits(),
        digest_bht_bits()
    );
    let shapes = [("ballot", ballot_shape()), ("permit", permit_shape())];
    for (name, shape) in &shapes {
        println!(
            "{name} AIR (from_air, deepest tree): width {}, {} constraints, degree {}, 2^{} rows",
            shape.main_width,
            shape.num_constraints,
            shape.max_constraint_degree,
            shape.log_trace_rows
        );
    }
    for p in PROFILES {
        let b = p.ballot;
        println!(
            "\n{} — voter proofs: BabyBear^{}, blowup 2^{}, {} queries, {}-bit query grinding, arity 2^{}, {} random codewords",
            p.name,
            b.extension_degree,
            b.fri.log_blowup,
            b.fri.num_queries,
            b.fri.query_pow_bits,
            b.fri.max_log_arity,
            b.hiding_random_codewords.unwrap_or(0)
        );
        for (proof, shape) in &shapes {
            let e = estimate(&b, shape);
            for (name, r) in [
                ("legacy", &e.legacy),
                ("conjectured", &e.conjectured),
                ("proven", &e.proven),
            ] {
                let terms: Vec<String> =
                    r.terms.iter().map(|(l, b)| format!("{l} {b:.1}")).collect();
                println!(
                    "  {proof} {name:<12} soundness {:>6.1} (binding: {}), quantum heuristic {:>5.1}, with hash cap {:>6.1} | {}",
                    r.soundness,
                    r.binding,
                    r.quantum_soundness(),
                    r.total(),
                    terms.join(", ")
                );
            }
        }
        let a = p.aggregation;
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
}
