-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- Phase 8 (docs/decisions.md, "Faz 8"): Arweave publication, aggregation and the chain write.
--
-- Still true after this migration: no column records WHEN a voter did something, and no column holds an
-- address or identity (crates/db/tests/migrations.rs).

-- 1. Job kinds. The whole aggregation of an election is one `aggregate` job (question "Kuyruk işleri"): the
--    per-group jobs planned in phase 3 (`prove_group`, `merge_groups`) were never used and go away, and so
--    does their table: the aggregator writes the group and merge proofs into the election's result folder,
--    which is what the verifier reads. Neither held a row.
ALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;
ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check CHECK (kind IN (
    'verify_commitment', 'verify_ballot', 'arweave_upload', 'aggregate', 'chain_write'));
DROP TABLE groups;

-- 2. What is published on Arweave: one row per logical item (crates/api publication). The voting server and
--    the aggregator write the canonical bytes here and enqueue `arweave_upload {"item": <id>}` in the same
--    transaction; arweave-writer (Node) only splits, signs and uploads them, and records the data item ids.
--    Ballot proofs are inserted at closing in N_e order, so neither the row ids nor the upload order follow
--    the order of voting.
--    - `proof_id`: the ballot's N_e, for `ballot-proof` only (its `Proof-Id` tag).
--    - `sha256`: of `payload`; stays after the upload (the index data item carries the same digest).
--    - `index_id`, `chunk_ids`: the uploaded data items (43 characters of base64url each), set together.
--      Once they are set the bytes are on Arweave and `payload` may be cleared to save space (a ballot's
--      proof is still in `ballots.proof`).
CREATE TABLE arweave_items (
    id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    election_id bytea  NOT NULL REFERENCES elections,
    kind        text   NOT NULL CHECK (kind IN ('manifest', 'eligibility-tree', 'voting-tree',
                                                'ballot-proof', 'ballot-list', 'aggregate-proof')),
    proof_id    bytea  CHECK (octet_length(proof_id) = 32),
    payload     bytea  CHECK (octet_length(payload) > 0),
    sha256      bytea  NOT NULL CHECK (octet_length(sha256) = 32),
    index_id    text   CHECK (index_id ~ '^[A-Za-z0-9_-]{43}$'),
    chunk_ids   text[] CHECK (cardinality(chunk_ids) > 0),
    CHECK ((kind = 'ballot-proof') = (proof_id IS NOT NULL)),
    CHECK ((index_id IS NULL) = (chunk_ids IS NULL)),
    CHECK (index_id IS NOT NULL OR payload IS NOT NULL)
);
-- One row per item: per election and kind, and per N_e for ballot proofs. (NULLS NOT DISTINCT makes the
-- one-per-election kinds, whose proof_id is NULL, unique too.)
CREATE UNIQUE INDEX arweave_items_once ON arweave_items (election_id, kind, proof_id) NULLS NOT DISTINCT;
-- The scheduler asks "is everything of this election uploaded yet?".
CREATE INDEX arweave_items_pending ON arweave_items (election_id) WHERE index_id IS NULL;

-- 3. The result's way to final: the aggregator writes the unsigned result (tally, counts, receipt
--    commitment) when the aggregation is done; the administration's signature arrives through
--    POST /v1/elections/{id}/result (`signed_result`); the `chain_write` job records the packet on Ethereum
--    and sets `chain_done`. The election is final once that is set and every item is on Arweave.
ALTER TABLE results ADD COLUMN chain_done boolean NOT NULL DEFAULT false;

-- 4. Where an election is published on Arweave, copied from its manifest at publication (like the schedule
--    columns of 0002): arweave-writer does not decode the manifest, and with these it refuses to upload under
--    another network profile or another key than the manifest names. Items signed by another key would not
--    be found: readers look them up by the manifest's publisher. NULL only for elections published before
--    this migration, which the writer refuses.
ALTER TABLE elections
    ADD COLUMN arweave_profile   text CHECK (arweave_profile IN ('arlocal', 'turbo-dev', 'arweave-mainnet')),
    -- Base58 Solana address (32 bytes: 32 to 44 characters of the Bitcoin alphabet).
    ADD COLUMN arweave_publisher text CHECK (arweave_publisher ~ '^[1-9A-HJ-NP-Za-km-z]{32,44}$');
