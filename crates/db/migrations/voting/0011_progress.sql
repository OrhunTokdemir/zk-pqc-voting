-- SPDX-License-Identifier: MIT OR Apache-2.0
-- What the services are doing with an election right now, for the panel's live view (docs/decisions.md, "Panelde canlı
-- izleme"). The aggregator and arweave-writer add a row when a step of the work after closing moves on: a group of
-- ballots is proven, a transaction is mined, a part of the uploads is through, Turbo does not answer. The panel shows the
-- newest rows as bars and as a list with times.
--
-- Rows are notes for a person who watches: no service reads them back, and a row that could not be written changes
-- nothing. The state of an election is where it was before: `elections`, `ballots`, `arweave_items`, `results`.
--
-- This table has times, so nothing a voter did may be in it (crates/db/tests/migrations.rs lists every column with a
-- time). It holds fixed words and totals only. Uploads of ballot proofs happen after closing and in N_e order, and are
-- noted as "n of all", never one by one.
CREATE TABLE progress (
    id          bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    election_id bytea       NOT NULL REFERENCES elections,
    at          timestamptz NOT NULL DEFAULT now(),
    -- Which work: the uploads to Arweave, the count (aggregation, or the recount of a BabyBear⁸ election), the write to
    -- Ethereum.
    step        text        NOT NULL CHECK (step IN ('arweave', 'count', 'ethereum')),
    -- What happened: a fixed word, such as `started`, `group`, `transaction` (crates/db/src/progress.rs lists them).
    event       text        NOT NULL CHECK (event ~ '^[a-z][a-z_]{0,31}$'),
    -- What it happened to, for the uploads: the kind of Arweave item.
    item        text        CHECK (item ~ '^[a-z][a-z-]{0,31}$'),
    -- "done of total", where the step can be counted.
    done        integer     CHECK (done >= 0),
    total       integer     CHECK (total > 0),
    CHECK ((done IS NULL) = (total IS NULL) AND (done IS NULL OR done <= total))
);
CREATE INDEX progress_election ON progress (election_id, id DESC);
