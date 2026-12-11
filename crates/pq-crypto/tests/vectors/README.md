# ML-DSA-65 test vectors

ML-DSA-65 subsets of two public test-vector collections, reduced to the fields the tests read
(`crates/pq-crypto/src/mldsa/tests.rs`). Each file records its source in a `source` field.

| File | Source | Content |
|---|---|---|
| `acvp_keygen_mldsa65.json` | NIST [ACVP-Server](https://github.com/usnistgov/ACVP-Server) `c719d09`, `ML-DSA-keyGen-FIPS204` | seed → public key (25) |
| `acvp_sigver_mldsa65.json` | ACVP-Server `c719d09`, `ML-DSA-sigVer-FIPS204`, external/pure | verification, valid and invalid (15) |
| `acvp_siggen_mldsa65.json` | ACVP-Server `c719d09`, `ML-DSA-sigGen-FIPS204`, external/pure | deterministic (15) and hedged (5) signatures |
| `wycheproof_verify_mldsa65.json` | C2SP [Wycheproof](https://github.com/C2SP/wycheproof) `c0cfeee`, `mldsa_65_verify_test.json` | verification edge cases (210) |
| `wycheproof_sign_seed_mldsa65.json` | Wycheproof `c0cfeee`, `mldsa_65_sign_seed_test.json` | seed → public key, one valid signature per key and every invalid case |

Licences: ACVP-Server data is published by NIST (U.S. government work); Wycheproof is Apache-2.0.
To regenerate: download the files at the commits above and keep the ML-DSA-65 groups.
