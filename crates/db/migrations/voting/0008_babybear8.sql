-- SPDX-License-Identifier: MIT OR Apache-2.0
-- The BabyBear⁸ proof profile (docs/decisions.md, "Faz 11b"): its digests (C_e, N_e, tree leaves, the receipt
-- commitment) are 15 field elements, 60 bytes, against the BabyBear⁴ profile's 32. Each election uses one
-- profile (its signed manifest says which), and the services check every value against it; the database only
-- refuses a length that neither profile has. Names of the replaced constraints are PostgreSQL's defaults.

ALTER TABLE commitments DROP CONSTRAINT commitments_commitment_check;
ALTER TABLE commitments ADD CONSTRAINT commitments_commitment_check
    CHECK (octet_length(commitment) IN (32, 60));

ALTER TABLE ballots DROP CONSTRAINT ballots_nullifier_check;
ALTER TABLE ballots ADD CONSTRAINT ballots_nullifier_check
    CHECK (octet_length(nullifier) IN (32, 60));

ALTER TABLE results DROP CONSTRAINT results_receipt_commitment_check;
ALTER TABLE results ADD CONSTRAINT results_receipt_commitment_check
    CHECK (octet_length(receipt_commitment) IN (32, 60));

ALTER TABLE poll_responses DROP CONSTRAINT poll_responses_nullifier_check;
ALTER TABLE poll_responses ADD CONSTRAINT poll_responses_nullifier_check
    CHECK (octet_length(nullifier) IN (32, 60));

-- A ballot proof's Arweave item is named by its N_e.
ALTER TABLE arweave_items DROP CONSTRAINT arweave_items_proof_id_check;
ALTER TABLE arweave_items ADD CONSTRAINT arweave_items_proof_id_check
    CHECK (octet_length(proof_id) IN (32, 60));

-- Concatenated leaves of one profile: a whole number of its digests.
ALTER TABLE elections DROP CONSTRAINT elections_eligibility_leaves_check;
ALTER TABLE elections ADD CONSTRAINT elections_eligibility_leaves_check
    CHECK (octet_length(eligibility_leaves) % 32 = 0 OR octet_length(eligibility_leaves) % 60 = 0);

ALTER TABLE voting_trees DROP CONSTRAINT voting_trees_leaves_check;
ALTER TABLE voting_trees ADD CONSTRAINT voting_trees_leaves_check
    CHECK (octet_length(leaves) % 32 = 0 OR octet_length(leaves) % 60 = 0);
