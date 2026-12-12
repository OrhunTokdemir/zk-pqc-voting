-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- Phase 5 (docs/decisions.md, "Faz 5"): the voting server and the verifier worker.
--
-- Still true after this migration: no column records WHEN a voter did something, and no column holds an
-- address or identity (crates/db/tests/migrations.rs). The times added here are the manifest's public
-- schedule, the same for every voter.

-- 1. The manifest's schedule (Unix seconds, UTC), copied out of the signed manifest so that the voting
--    server's scheduler finds due elections with plain queries. The manifest validation guarantees the
--    order; the CHECK repeats it. The election tables hold no rows before this phase, so NOT NULL is safe.
--    The e-Devlet eligibility tree the voting server fetched and checked after the registration cutoff:
--    its signed root is `eligibility_root` (phase 3); the leaves (32 bytes each, sorted, no padding) are
--    stored next to it, for the Arweave upload.
ALTER TABLE elections
    ADD COLUMN registration_cutoff bigint NOT NULL,
    ADD COLUMN preparation_start   bigint NOT NULL,
    ADD COLUMN preparation_end     bigint NOT NULL,
    ADD COLUMN voting_start        bigint NOT NULL,
    ADD COLUMN voting_end          bigint NOT NULL,
    ADD COLUMN eligibility_leaves  bytea CHECK (octet_length(eligibility_leaves) % 32 = 0),
    ADD CONSTRAINT elections_schedule_order CHECK (
        registration_cutoff <= preparation_start AND preparation_start < preparation_end
        AND preparation_end <= voting_start AND voting_start < voting_end),
    ADD CONSTRAINT elections_eligibility_together CHECK (
        (eligibility_root IS NULL) = (eligibility_leaves IS NULL));

-- 2. The voting tree, frozen once preparation has ended and no commitment is pending any more: the
--    accepted C_e, sorted, without padding (32 bytes each), and the unsigned root the administration is
--    asked to sign (canonical postcard bytes of crates/core VotingRoot). The signed root goes into
--    `elections.voting_root` when it arrives and must be this exact statement. Never changes once written.
CREATE TABLE voting_trees (
    election_id bytea PRIMARY KEY REFERENCES elections,
    draft       bytea NOT NULL,
    leaves      bytea NOT NULL CHECK (octet_length(leaves) % 32 = 0)
);

-- 3. Ballots: verification and decision are separate steps (docs/decisions.md, "Faz 5", the decision
--    chain). The worker first records whether the proof verifies (`proof_valid`), then decides the
--    pending ballots of that N_e in sequence order; a ballot whose smaller-numbered predecessor is not
--    verified yet waits as `pending`. A counted ballot always has a valid proof and a receipt; a pending
--    or rejected one never has a receipt. (`IS TRUE`, not plain `proof_valid`: a CHECK whose expression is
--    NULL passes, so an unverified proof would slip through.)
ALTER TABLE ballots
    ADD COLUMN proof_valid boolean,
    ADD CONSTRAINT ballots_counted_are_valid CHECK (
        state IN ('pending', 'rejected') OR proof_valid IS TRUE),
    ADD CONSTRAINT ballots_receipt_when_counted CHECK (
        (state IN ('pending', 'rejected')) = (receipt IS NULL));

-- 4. Counting what is pending (the cheap checks cap pending rows per election and per N_e; the scheduler
--    waits until nothing is pending before freezing the tree or closing the election).
CREATE INDEX commitments_pending ON commitments (election_id) WHERE state = 'pending';
CREATE INDEX ballots_pending ON ballots (election_id, nullifier) WHERE state = 'pending';

-- 5. A decision wakes the request that is waiting for it (the voting server answers within about a
--    second when it can): NOTIFY on `zkv_decided_<schema>` with '<table>:<row id>' when a commitment or
--    a ballot leaves `pending`. Like the job queue's channel, the schema is part of the name so the tests
--    (one schema each) do not wake each other; the payload is an internal row id and never leaves the
--    system. Delivered on commit.
CREATE FUNCTION decided_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF TG_TABLE_NAME = 'ballots' THEN
        PERFORM pg_notify('zkv_decided_' || TG_TABLE_SCHEMA, 'ballots:' || NEW.seq);
    ELSE
        PERFORM pg_notify('zkv_decided_' || TG_TABLE_SCHEMA, 'commitments:' || NEW.id);
    END IF;
    RETURN NULL;
END;
$$;
CREATE TRIGGER ballots_decided AFTER UPDATE OF state ON ballots
    FOR EACH ROW WHEN (OLD.state = 'pending' AND NEW.state <> 'pending')
    EXECUTE FUNCTION decided_notify();
CREATE TRIGGER commitments_decided AFTER UPDATE OF state ON commitments
    FOR EACH ROW WHEN (OLD.state = 'pending' AND NEW.state <> 'pending')
    EXECUTE FUNCTION decided_notify();
