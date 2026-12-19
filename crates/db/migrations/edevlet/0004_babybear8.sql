-- SPDX-License-Identifier: MIT OR Apache-2.0
-- The BabyBear⁸ proof profile (docs/decisions.md, "Faz 11b"): a registration carries two keys from the same
-- secret, K of the BabyBear⁴ profile (32 bytes) and K of the BabyBear⁸ profile (60 bytes), so one registration
-- serves elections of both profiles. Like K, the wide K is never registered twice. Rows from before this
-- migration have none: such a registration takes part only in BabyBear⁴ elections until the voter registers
-- again (development data only).
ALTER TABLE registrations
    ADD COLUMN registration_key_wide bytea UNIQUE CHECK (octet_length(registration_key_wide) = 60);

-- An eligibility tree's leaves are of its election's profile: 32 or 60 bytes each. Names of the replaced
-- constraints are PostgreSQL's defaults.
ALTER TABLE eligibility_trees DROP CONSTRAINT eligibility_trees_check;
ALTER TABLE eligibility_trees ADD CONSTRAINT eligibility_trees_leaves_length
    CHECK (octet_length(leaves) IN (32 * leaf_count, 60 * leaf_count));

ALTER TABLE approvals DROP CONSTRAINT approvals_commitment_check;
ALTER TABLE approvals ADD CONSTRAINT approvals_commitment_check
    CHECK (octet_length(commitment) IN (32, 60));
