-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- Voting database (owner and only user: the `voting` role). Used by the voting server, the verifier
-- worker, the aggregator, the admin API and arweave-writer. The e-Devlet mock has its own database that
-- this role cannot even connect to (deploy/postgres/init/01-init.sh).
--
-- Privacy rules that shape this schema:
--   * No column records WHEN a voter did something. Timestamps exist only in `audit_log`,
--     `admin_sessions` and `wallets`, which hold no voter data. Ballots are ordered by a sequence
--     number instead of a time (crates/db/tests/migrations.rs checks this).
--   * No IP address, user agent or identity column anywhere.
--
-- Encodings (crates/core):
--   * election id: 28 bytes (7 BabyBear elements, 7 x u32 little-endian);
--   * digests (C_e, N_e, tree roots, receipt leaves): 32 bytes (8 BabyBear elements);
--   * signed statements (manifest, permit, roots, receipt, result): their canonical postcard bytes.
--
-- State and reason columns are `text` with a CHECK list rather than Postgres ENUM types: the values are
-- the snake_case names of the enums in crates/api, Node (arweave-writer) reads them as plain strings,
-- and adding a value later is a one-line migration. A unit test in crates/db/src/migrate.rs keeps the
-- lists in step with crates/api.

-- One row per published election.
CREATE TABLE elections (
    election_id      bytea PRIMARY KEY CHECK (octet_length(election_id) = 28),
    -- The administration's SignedManifest. Never changes after publication.
    manifest         bytea NOT NULL,
    -- Where the election is (crates/api ElectionPhase).
    phase            text  NOT NULL DEFAULT 'registration'
                     CHECK (phase IN ('registration', 'preparation', 'voting', 'counting', 'final')),
    -- e-Devlet's Signed<EligibilityRoot>, once the registration cutoff has passed.
    eligibility_root bytea,
    -- The administration's Signed<VotingRoot>, once the voting tree is frozen and signed.
    voting_root      bytea
);

-- The candidates of an election, in ballot order (a copy of the manifest's list, for queries and the
-- admin panel). `idx` is the vote value: Vote(idx) is this candidate.
CREATE TABLE candidates (
    election_id bytea   NOT NULL REFERENCES elections,
    idx         integer NOT NULL CHECK (idx BETWEEN 0 AND 254),
    -- Number printed on the ballot (1, 2, ...).
    number      integer NOT NULL CHECK (number > 0),
    name        text    NOT NULL,
    description text    NOT NULL DEFAULT '',
    PRIMARY KEY (election_id, idx)
);

-- Commitments C_e sent during preparation, each with e-Devlet's permit and the eligibility proof.
-- A row is written as `pending` first and verified afterwards by a `verify_commitment` job.
CREATE TABLE commitments (
    id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    election_id   bytea  NOT NULL REFERENCES elections,
    commitment    bytea  NOT NULL CHECK (octet_length(commitment) = 32),
    -- e-Devlet's Signed<Permit> on (election id, C_e).
    permit        bytea  NOT NULL,
    -- The eligibility proof (proof 1). Never published; only the audit institution re-verifies it.
    proof         bytea,
    state         text   NOT NULL DEFAULT 'pending'
                  CHECK (state IN ('pending', 'accepted', 'rejected')),
    -- Why it was rejected (crates/api CommitmentRejection); set exactly when state = 'rejected'.
    reject_reason text   CHECK (reject_reason IN
                      ('bad_permit', 'invalid_proof', 'wrong_root', 'duplicate', 'malformed')),
    CHECK ((state = 'rejected') = (reject_reason IS NOT NULL))
);
-- Uniqueness: a C_e is accepted into the voting tree at most once per election. Only accepted rows count,
-- so a repeated or invalid submission can sit next to the accepted one as pending/rejected.
CREATE UNIQUE INDEX commitments_accepted_once ON commitments (election_id, commitment)
    WHERE state = 'accepted';
-- Lookup by value (duplicate checks, the voter's status query).
CREATE INDEX commitments_by_value ON commitments (election_id, commitment);

-- Ballots. "Record first, verify afterwards" (docs/decisions.md): a ballot gets its sequence number from
-- the identity sequence and is written as `pending` BEFORE its proof is verified. Verification runs in
-- parallel, but the decision is sequential: among ballots with the same N_e, the valid one with the
-- smallest `seq` counts; an invalid proof does not use up N_e (phase 5 implements the rule).
CREATE TABLE ballots (
    -- Sequence number. It orders ballots without recording a time and never leaves the system.
    seq           bigint  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    election_id   bytea   NOT NULL REFERENCES elections,
    nullifier     bytea   NOT NULL CHECK (octet_length(nullifier) = 32),
    -- Index into the manifest's choices (at most 255 candidates plus the blank vote).
    vote          integer NOT NULL CHECK (vote BETWEEN 0 AND 255),
    -- The ballot proof (proof 2). Removed from rejected ballots after the election closes; the reason
    -- stays.
    proof         bytea,
    -- pending -> verified -> stored -> grouped -> final, or pending -> rejected (crates/api BallotState).
    state         text    NOT NULL DEFAULT 'pending'
                  CHECK (state IN ('pending', 'verified', 'stored', 'grouped', 'final', 'rejected')),
    -- crates/api BallotRejection; set exactly when state = 'rejected'.
    reject_reason text    CHECK (reject_reason IN
                      ('invalid_proof', 'wrong_root', 'wrong_election', 'invalid_vote', 'duplicate',
                       'election_closed', 'malformed')),
    -- The voting server's Signed<Receipt>, once the ballot is verified.
    receipt       bytea,
    CHECK ((state = 'rejected') = (reject_reason IS NOT NULL))
);
-- Uniqueness: at most one counted ballot per (election, N_e). Pending and rejected ballots are left out,
-- so a second ballot with the same N_e can be recorded, and an invalid one does not block a later valid
-- one. This index is the database's last line of defence behind the sequential decision rule.
CREATE UNIQUE INDEX ballots_counted_once ON ballots (election_id, nullifier)
    WHERE state NOT IN ('pending', 'rejected');
-- The decision rule and the status query look ballots up by N_e, in sequence order.
CREATE INDEX ballots_by_nullifier ON ballots (election_id, nullifier, seq);

-- Job queue (crates/db/src/queue.rs explains the protocol). A worker takes a job with
-- SELECT ... FOR UPDATE SKIP LOCKED and holds the row lock for as long as the job runs, so there is no
-- lease time to store. A finished job is deleted.
CREATE TABLE jobs (
    id         bigint  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind       text    NOT NULL CHECK (kind IN ('verify_commitment', 'verify_ballot', 'arweave_upload',
                                                'prove_group', 'merge_groups', 'chain_write')),
    -- What to work on, e.g. {"seq": 42} for verify_ballot. References rows; never carries request data.
    payload    jsonb   NOT NULL DEFAULT '{}',
    -- Failed attempts so far (a crash of the worker process is not counted: see queue.rs).
    attempts   integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    -- Set after the last allowed attempt failed; the job is then kept for the admin panel, not retried.
    failed     boolean NOT NULL DEFAULT false,
    -- Error kind of the last failed attempt: a fixed lowercase word, never a message with data in it.
    last_error text    CHECK (last_error ~ '^[a-z][a-z0-9_]{0,63}$')
);
-- What `take` scans: ready jobs of the wanted kinds, oldest first.
CREATE INDEX jobs_ready ON jobs (kind, id) WHERE NOT failed;

-- Wakes idle workers: NOTIFY on the channel `zkv_jobs_<schema>` with the job kind as payload, when a job
-- is added or released after a failed attempt. The schema name is part of the channel so the tests,
-- which each run in their own schema of the same database, do not wake each other. NOTIFY is delivered
-- when the transaction commits, so a worker never wakes up for a job it cannot see yet.
CREATE FUNCTION jobs_notify() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('zkv_jobs_' || TG_TABLE_SCHEMA, NEW.kind);
    RETURN NULL;
END;
$$;
CREATE TRIGGER jobs_notify_insert AFTER INSERT ON jobs
    FOR EACH ROW EXECUTE FUNCTION jobs_notify();
CREATE TRIGGER jobs_notify_retry AFTER UPDATE OF attempts ON jobs
    FOR EACH ROW WHEN (NOT NEW.failed) EXECUTE FUNCTION jobs_notify();

-- Aggregation tree. Level 0: one group proof over up to 32 counted ballots (sorted by N_e). Level 1 and
-- up: merge proofs, each over two proofs of the level below. Produced after the election closes.
CREATE TABLE groups (
    election_id  bytea    NOT NULL REFERENCES elections,
    level        smallint NOT NULL CHECK (level >= 0),
    idx          integer  NOT NULL CHECK (idx >= 0),
    -- Ballots covered by this proof (for a merge: by the whole subtree).
    ballot_count integer  NOT NULL CHECK (ballot_count > 0),
    -- The proof, once produced.
    proof        bytea,
    PRIMARY KEY (election_id, level, idx)
);

-- The result of an election (crates/core ElectionResult), filled in after aggregation.
CREATE TABLE results (
    election_id        bytea     PRIMARY KEY REFERENCES elections,
    -- Votes per choice in manifest order (the blank vote last, if the election has one).
    tally              integer[] NOT NULL,
    eligible           integer   NOT NULL CHECK (eligible >= 0),
    commitments        integer   NOT NULL CHECK (commitments >= 0),
    valid_ballots      integer   NOT NULL CHECK (valid_ballots >= 0),
    -- Commitment to every receipt leaf, as published by the aggregate proof.
    receipt_commitment bytea     NOT NULL CHECK (octet_length(receipt_commitment) = 32),
    -- The final aggregate proof, and the administration's Signed<ElectionResult> over this row.
    aggregate_proof    bytea,
    signed_result      bytea
);

-- Survey after the election: only (election id, N_e, answer), sent through the relay. No IP, no time.
-- One answer per N_e.
CREATE TABLE poll_responses (
    election_id bytea NOT NULL REFERENCES elections,
    nullifier   bytea NOT NULL CHECK (octet_length(nullifier) = 32),
    answer      text  NOT NULL CHECK (answer IN ('confirm', 'dispute')),
    PRIMARY KEY (election_id, nullifier)
);

-- Admin panel sessions (ML-DSA challenge login). Unrelated to voters, so it may hold times.
CREATE TABLE admin_sessions (
    -- SHA-256 of the 256-bit opaque session token. The token itself is never stored.
    token_hash bytea       PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    -- SHA-256 of the admin's ML-DSA public key.
    admin_key  bytea       NOT NULL CHECK (octet_length(admin_key) = 32),
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL,
    CHECK (expires_at > created_at)
);

-- Every admin action (and system actions such as gate changes). Unrelated to voters.
CREATE TABLE audit_log (
    id          bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at          timestamptz NOT NULL DEFAULT now(),
    -- SHA-256 of the acting admin's public key; NULL for actions taken by the system itself.
    actor       bytea       CHECK (octet_length(actor) = 32),
    -- What happened, e.g. 'publish_election' (a fixed word).
    action      text        NOT NULL CHECK (action ~ '^[a-z][a-z0-9_]{0,63}$'),
    -- The election concerned, if any. No foreign key, so a failed action can be logged too.
    election_id bytea       CHECK (octet_length(election_id) = 28),
    detail      jsonb       NOT NULL DEFAULT '{}'
);

-- The institution's wallets: PUBLIC information only (no key of any kind). The services that use a wallet
-- (chain writer, arweave-writer) report their address and what only they know (e.g. Turbo credit); the
-- admin API reads balances from public RPCs. Unrelated to voters.
CREATE TABLE wallets (
    -- Who uses the wallet, e.g. 'chain_writer', 'arweave_writer'.
    role       text        NOT NULL CHECK (role ~ '^[a-z][a-z0-9_-]{0,63}$'),
    chain      text        NOT NULL CHECK (chain IN ('ethereum', 'solana', 'arweave')),
    -- Network profile (crates/core profile names: anvil, sepolia, arlocal, turbo-dev, ...).
    profile    text        NOT NULL CHECK (profile ~ '^[a-z][a-z0-9-]{0,63}$'),
    address    text        NOT NULL,
    -- As reported, in the chain's smallest unit (wei, lamports, winston / winc). 78 digits hold 2^256.
    balance    numeric(78, 0) CHECK (balance >= 0),
    credit     numeric(78, 0) CHECK (credit >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (role, chain, profile)
);
