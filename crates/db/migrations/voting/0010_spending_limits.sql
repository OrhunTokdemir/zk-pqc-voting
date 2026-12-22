-- SPDX-License-Identifier: MIT OR Apache-2.0
-- What each election may spend on Sepolia (docs/decisions.md, "Faz 14": "Sepolia harcama sınırı"). The
-- aggregator writes an election to Sepolia only up to its limit. When the next writes would pass it, the
-- chain_write job stops (`jobs.last_error` = 'spending_limit') and waits for the owner, who allows one more step
-- (SEPOLIA_BUDGET_ETH) on the terminal (scripts/e2e) or in the panel (POST …/allow-spending, in the audit log).
--
-- One row per election that reached the chain write on Sepolia; none for elections on Anvil. What was spent is
-- not here: it is the sum of the election's `chain_transactions` on Sepolia. Amounts are wei, passed as decimal
-- text like those of migration 0009. There is no time column; when a step was allowed is in the audit log.
CREATE TABLE spending_limits (
    election_id bytea   PRIMARY KEY REFERENCES elections,
    -- Allowed in total, over every attempt. 0 = nothing allowed yet.
    limit_wei   numeric NOT NULL CHECK (limit_wei >= 0 AND limit_wei = trunc(limit_wei)),
    -- Set while the write waits at the limit: what the remaining writes are estimated to cost (gas × the price
    -- then, with the margin). NULL = not waiting.
    needed_wei  numeric CHECK (needed_wei >= 0 AND needed_wei = trunc(needed_wei))
);
