// SPDX-License-Identifier: MIT OR Apache-2.0

//! Cross-backend tests and official vectors (tests/vectors/README.md).
//!
//! `cargo test --workspace` builds this crate with both backends (the wasm crate enables `libcrux`),
//! so every test below runs in CI.

use super::*;

fn unhex(s: &str) -> Vec<u8> {
    hex::decode(s).expect("hex in test vector")
}

fn vectors(name: &str) -> serde_json::Value {
    let path = format!("{}/tests/vectors/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).expect("vector file")).expect("json")
}

fn tests_of(v: &serde_json::Value) -> &Vec<serde_json::Value> {
    v["tests"].as_array().expect("tests")
}

#[test]
fn domain_message_layout_and_validation() {
    assert_eq!(domain_message("ab", b"xyz").unwrap(), b"\x02abxyz");
    assert_eq!(domain_message("", b"x"), Err(Error::Domain));
    assert_eq!(domain_message("has space", b"x"), Err(Error::Domain));
    assert_eq!(domain_message("ç", b"x"), Err(Error::Domain));
    assert_eq!(domain_message(&"a".repeat(256), b"x"), Err(Error::Domain));
    assert!(domain_message(&"a".repeat(255), b"x").is_ok());
    // Length prefix: ("ab", "cd…") and ("abc", "d…") give different messages.
    assert_ne!(
        domain_message("ab", b"cd").unwrap(),
        domain_message("abc", b"d").unwrap()
    );
}

#[test]
fn byte_types_check_lengths_and_round_trip_through_serde() {
    assert!(matches!(
        PublicKey::from_slice(&[0u8; 1951]),
        Err(Error::Length {
            expected: 1952,
            got: 1951,
            ..
        })
    ));
    assert!(Signature::from_slice(&[0u8; 3310]).is_err());
    assert!(Seed::from_slice(&[0u8; 31]).is_err());
    assert_eq!(format!("{:?}", Seed::from_bytes([9; 32])), "Seed(..)");

    let pk = PublicKey::from_slice(&[0xab; 1952]).unwrap();
    let json = serde_json::to_string(&pk).unwrap();
    assert!(json.starts_with("\"q6ur"));
    assert_eq!(serde_json::from_str::<PublicKey>(&json).unwrap(), pk);
    let bin = postcard::to_allocvec(&pk).unwrap();
    assert_eq!(bin.len(), 2 + 1952); // varint length + bytes
    assert_eq!(postcard::from_bytes::<PublicKey>(&bin).unwrap(), pk);

    let short = serde_json::to_string(&"q6ur").unwrap();
    assert!(serde_json::from_str::<PublicKey>(&short).is_err());
    assert!(serde_json::from_str::<Signature>("\"not base64!\"").is_err());
}

#[cfg(all(feature = "aws-lc", feature = "libcrux"))]
mod cross {
    use super::super::libcrux::test_signer;
    use super::*;

    fn random_seed() -> [u8; 32] {
        let mut s = [0u8; 32];
        getrandom::fill(&mut s).unwrap();
        s
    }

    #[test]
    fn same_seed_same_public_key() {
        for seed in [[0u8; 32], [0xff; 32], random_seed(), random_seed()] {
            let aws = SigningKey::from_seed(&Seed::from_bytes(seed)).unwrap();
            let (lc, _) = test_signer::keygen(seed);
            assert_eq!(aws.public_key(), &lc);
        }
    }

    #[test]
    fn each_backend_verifies_the_others_signature() {
        let seed = random_seed();
        let aws = SigningKey::from_seed(&Seed::from_bytes(seed)).unwrap();
        let (pk, lc_sk) = test_signer::keygen(seed);
        let msg = domain_message("zk-pqc-voting/v1/test", b"oy").unwrap();

        let s_aws = aws.sign_raw(&msg).unwrap();
        libcrux::verify_raw(&pk, &msg, &s_aws).unwrap();
        aws::verify_raw(&pk, &msg, &s_aws).unwrap();

        let s_lc = test_signer::sign_hedged(&lc_sk, &msg);
        aws::verify_raw(&pk, &msg, &s_lc).unwrap();
        libcrux::verify_raw(&pk, &msg, &s_lc).unwrap();

        // Hedged signing: two signatures of the same message differ.
        assert_ne!(s_aws, aws.sign_raw(&msg).unwrap());
    }

    #[test]
    fn tampering_is_rejected_by_both_backends() {
        let k = SigningKey::from_seed(&Seed::from_bytes(random_seed())).unwrap();
        let pk = k.public_key().clone();
        let sig = k.sign("zk-pqc-voting/v1/test", b"message").unwrap();
        verify(&pk, "zk-pqc-voting/v1/test", b"message", &sig).unwrap();

        let both = |pk: &PublicKey, domain: &str, msg: &[u8], sig: &Signature| {
            let m = domain_message(domain, msg).unwrap();
            (
                aws::verify_raw(pk, &m, sig).is_ok(),
                libcrux::verify_raw(pk, &m, sig).is_ok(),
            )
        };
        assert_eq!(
            both(&pk, "zk-pqc-voting/v1/test", b"message", &sig),
            (true, true)
        );
        assert_eq!(
            both(&pk, "zk-pqc-voting/v1/test", b"messagf", &sig),
            (false, false)
        );
        assert_eq!(
            both(&pk, "zk-pqc-voting/v1/other", b"message", &sig),
            (false, false)
        );
        for i in [0, 100, 1000, 3308] {
            let mut b = sig.as_bytes().to_vec();
            b[i] ^= 0x01;
            let bad = Signature::from_slice(&b).unwrap();
            assert_eq!(
                both(&pk, "zk-pqc-voting/v1/test", b"message", &bad),
                (false, false),
                "sig byte {i}"
            );
        }
        for i in [0, 40, 1951] {
            let mut b = pk.as_bytes().to_vec();
            b[i] ^= 0x01;
            let bad = PublicKey::from_slice(&b).unwrap();
            assert_eq!(
                both(&bad, "zk-pqc-voting/v1/test", b"message", &sig),
                (false, false),
                "pk byte {i}"
            );
        }
        let other = SigningKey::from_seed(&Seed::from_bytes(random_seed())).unwrap();
        assert_eq!(
            both(
                other.public_key(),
                "zk-pqc-voting/v1/test",
                b"message",
                &sig
            ),
            (false, false)
        );
    }

    #[test]
    fn acvp_keygen() {
        let v = vectors("acvp_keygen_mldsa65.json");
        for t in tests_of(&v) {
            let seed: [u8; 32] = unhex(t["seed"].as_str().unwrap()).try_into().unwrap();
            let pk = unhex(t["pk"].as_str().unwrap());
            let aws = SigningKey::from_seed(&Seed::from_bytes(seed)).unwrap();
            assert_eq!(
                aws.public_key().as_bytes().as_slice(),
                pk,
                "aws tcId {}",
                t["tcId"]
            );
            assert_eq!(
                test_signer::keygen(seed).0.as_bytes().as_slice(),
                pk,
                "libcrux tcId {}",
                t["tcId"]
            );
        }
    }

    #[test]
    fn acvp_sigver() {
        let v = vectors("acvp_sigver_mldsa65.json");
        let mut aws_checked = 0;
        for t in tests_of(&v) {
            let id = &t["tcId"];
            let want = t["testPassed"].as_bool().unwrap();
            let pk = PublicKey::from_slice(&unhex(t["pk"].as_str().unwrap())).unwrap();
            let msg = unhex(t["message"].as_str().unwrap());
            let ctx = unhex(t["context"].as_str().unwrap());
            let sig = match Signature::from_slice(&unhex(t["signature"].as_str().unwrap())) {
                Ok(s) => s,
                Err(_) => {
                    assert!(!want, "tcId {id}");
                    continue;
                }
            };
            assert_eq!(
                libcrux::verify_with_context(&pk, &msg, &ctx, &sig).is_ok(),
                want,
                "libcrux tcId {id}"
            );
            if ctx.is_empty() {
                assert_eq!(
                    aws::verify_raw(&pk, &msg, &sig).is_ok(),
                    want,
                    "aws tcId {id}"
                );
                aws_checked += 1;
            }
        }
        assert!(aws_checked >= 1);
    }

    #[test]
    fn acvp_siggen_libcrux_reproduces_signatures() {
        let v = vectors("acvp_siggen_mldsa65.json");
        assert_eq!(tests_of(&v).len(), 20);
        for t in tests_of(&v) {
            let id = &t["tcId"];
            let sk = test_signer::signing_key_from_bytes(&unhex(t["sk"].as_str().unwrap()));
            let msg = unhex(t["message"].as_str().unwrap());
            let ctx = unhex(t["context"].as_str().unwrap());
            let rnd: [u8; 32] = unhex(t["rnd"].as_str().unwrap()).try_into().unwrap();
            let sig = test_signer::sign_with_rnd(&sk, &msg, &ctx, rnd).expect("signing");
            assert_eq!(
                hex::encode(sig.as_bytes()),
                t["signature"].as_str().unwrap().to_lowercase(),
                "tcId {id}"
            );
        }
    }

    #[test]
    fn wycheproof_verify() {
        let v = vectors("wycheproof_verify_mldsa65.json");
        let (mut n, mut aws_n) = (0, 0);
        for g in v["groups"].as_array().unwrap() {
            let pk_bytes = unhex(g["publicKey"].as_str().unwrap());
            for t in g["tests"].as_array().unwrap() {
                let id = &t["tcId"];
                let want = t["result"].as_str().unwrap() == "valid";
                let msg = unhex(t["msg"].as_str().unwrap());
                let ctx = unhex(t["ctx"].as_str().unwrap());
                n += 1;
                let (pk, sig) = match (
                    PublicKey::from_slice(&pk_bytes),
                    Signature::from_slice(&unhex(t["sig"].as_str().unwrap())),
                ) {
                    (Ok(pk), Ok(sig)) => (pk, sig),
                    _ => {
                        assert!(
                            !want,
                            "wrong-length key or signature marked valid: tcId {id}"
                        );
                        continue;
                    }
                };
                assert_eq!(
                    libcrux::verify_with_context(&pk, &msg, &ctx, &sig).is_ok(),
                    want,
                    "libcrux tcId {id}"
                );
                if ctx.is_empty() {
                    assert_eq!(
                        aws::verify_raw(&pk, &msg, &sig).is_ok(),
                        want,
                        "aws tcId {id}"
                    );
                    aws_n += 1;
                }
            }
        }
        assert_eq!(n, 210);
        assert!(aws_n > 190, "{aws_n}");
    }

    #[test]
    fn wycheproof_sign_seed() {
        let v = vectors("wycheproof_sign_seed_mldsa65.json");
        for g in v["groups"].as_array().unwrap() {
            let seed: [u8; 32] = unhex(g["privateSeed"].as_str().unwrap())
                .try_into()
                .unwrap();
            let pk_want = unhex(g["publicKey"].as_str().unwrap());
            let aws = SigningKey::from_seed(&Seed::from_bytes(seed)).unwrap();
            let (pk, sk) = test_signer::keygen(seed);
            assert_eq!(aws.public_key().as_bytes().as_slice(), pk_want);
            assert_eq!(pk.as_bytes().as_slice(), pk_want);
            for t in g["tests"].as_array().unwrap() {
                let id = &t["tcId"];
                let flags: Vec<&str> = t["flags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| f.as_str().unwrap())
                    .collect();
                if flags.contains(&"Internal") {
                    continue; // signs μ directly (internal interface), not a message
                }
                let msg = unhex(t["msg"].as_str().unwrap());
                let ctx = unhex(t["ctx"].as_str().unwrap());
                let valid = t["result"].as_str().unwrap() == "valid";
                if !valid {
                    // Only invalid case kept: a context longer than 255 bytes.
                    assert!(flags.contains(&"InvalidContext"), "tcId {id}");
                    assert!(
                        test_signer::sign_with_rnd(&sk, &msg, &ctx, [0; 32]).is_err(),
                        "tcId {id}"
                    );
                    continue;
                }
                let sig = Signature::from_slice(&unhex(t["sig"].as_str().unwrap())).unwrap();
                libcrux::verify_with_context(&pk, &msg, &ctx, &sig).unwrap();
                if ctx.is_empty() {
                    aws::verify_raw(&pk, &msg, &sig).unwrap();
                }
                if !flags.contains(&"Randomized") {
                    let det = test_signer::sign_with_rnd(&sk, &msg, &ctx, [0; 32]).unwrap();
                    assert_eq!(det, sig, "deterministic signature tcId {id}");
                }
            }
        }
    }
}
