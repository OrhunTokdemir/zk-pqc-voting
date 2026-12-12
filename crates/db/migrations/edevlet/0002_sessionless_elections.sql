-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- Phase 4 (docs/decisions.md, "Faz 4"):
--
-- 1. Registration is sessionless: every registration or status request carries the identity, the password
--    and K together, so there are no cookies. A cookie could otherwise ride along to the anonymous permit
--    endpoint and link an identity to a commitment C_e; it would also open the door to CSRF and session
--    theft. The login sessions table is therefore dropped.
--
-- 2. Elections e-Devlet was asked to build an eligibility tree for. The administration sends its signed
--    manifest; at the registration cutoff a background task builds and signs the tree and stores the
--    eligible-voter counts (by province and age band; small cells are hidden when served).

DROP TABLE sessions;

CREATE TABLE elections (
    election_id         bytea  PRIMARY KEY CHECK (octet_length(election_id) = 28),
    -- The administration's SignedManifest, canonical postcard bytes, exactly as received.
    signed_manifest     bytea  NOT NULL,
    -- Copy of the manifest's registration cutoff (Unix seconds, UTC), so the cutoff task can find due
    -- elections with a plain query. Election data, not voter data.
    registration_cutoff bigint NOT NULL,
    -- Eligible-voter counts computed at the cutoff: {"by_province": {...}, "by_age_band": {...}}.
    -- NULL until the tree is built.
    eligible_counts     jsonb
);

-- An eligibility tree always belongs to a known election.
ALTER TABLE eligibility_trees
    ADD CONSTRAINT eligibility_trees_election_fkey FOREIGN KEY (election_id) REFERENCES elections;
