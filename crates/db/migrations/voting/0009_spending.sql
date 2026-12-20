-- SPDX-License-Identifier: MIT OR Apache-2.0
-- What each election spent (docs/decisions.md, "Faz 12": "Harcamaların kaydı"): every Ethereum transaction's
-- fee and every Arweave upload's Turbo credits, for the election report in the panel. The amounts are public
-- (they are on the chains); there is still no time column and no address column (crates/db/tests/migrations.rs).
--
-- Amounts are numeric: wei and winc do not always fit a bigint (9.2 ETH; 9.2 million Turbo credits). The
-- services pass them as decimal text, and read sums back the same way.

-- 1. Ethereum: one row per mined transaction of an election, written as soon as its receipt arrives (by the
--    aggregator's chain_write job, or by the owner's `aggregator chain write` when it reaches this database).
--    A repeated write sends only what the chain lacks, and the hash keeps a row from being recorded twice.
--    - `profile`: where it was mined (`anvil`, `sepolia`, `mainnet`).
--    - `kind`: what it did (`register`, `sstore2_write`, `nullifiers_record`, `nullifiers_close`, …; the
--      `kind` label of the chain metrics).
--    - `fee_wei` = `gas_used` × `gas_price_wei` (the effective gas price of its receipt).
CREATE TABLE chain_transactions (
    id            bigint  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    election_id   bytea   NOT NULL REFERENCES elections,
    profile       text    NOT NULL CHECK (profile IN ('anvil', 'sepolia', 'mainnet')),
    kind          text    NOT NULL CHECK (kind ~ '^[a-z0-9_]{1,40}$'),
    tx_hash       bytea   NOT NULL UNIQUE CHECK (octet_length(tx_hash) = 32),
    gas_used      bigint  NOT NULL CHECK (gas_used >= 0),
    gas_price_wei numeric NOT NULL CHECK (gas_price_wei >= 0 AND gas_price_wei = trunc(gas_price_wei)),
    fee_wei       numeric NOT NULL CHECK (fee_wei = gas_used * gas_price_wei)
);
CREATE INDEX chain_transactions_election ON chain_transactions (election_id);

-- 2. Arweave: what uploading an item cost, set together with `index_id` by arweave-writer. Bytes and credits
--    count only the data items that this upload sent (one already on Arweave is not sent again, and costs
--    nothing). NULL for items uploaded before this migration.
ALTER TABLE arweave_items
    ADD COLUMN uploaded_bytes bigint  CHECK (uploaded_bytes >= 0),
    ADD COLUMN credits_winc   numeric CHECK (credits_winc >= 0 AND credits_winc = trunc(credits_winc)),
    ADD CHECK ((uploaded_bytes IS NULL) = (credits_winc IS NULL)),
    ADD CHECK (index_id IS NOT NULL OR uploaded_bytes IS NULL);
