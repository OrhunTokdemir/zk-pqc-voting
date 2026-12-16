-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- Phase 10 (docs/decisions.md, "Faz 10"): the admin API's login links, sessions and drafts.
--
-- Still true after this migration: no column records WHEN a voter did something, and no column holds an
-- address or identity (crates/db/tests/migrations.rs). The time columns below are the administration's own.

-- 1. The one-use token a login gives (zkv_api::admin::AdminLoginResponse). Opening the session deletes the
--    row, so a token works once.
CREATE TABLE admin_login_links (
    -- SHA-256 of the token. The token itself is never stored.
    token_hash bytea       PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    -- SHA-256 of the admin's ML-DSA public key.
    admin_key  bytea       NOT NULL CHECK (octet_length(admin_key) = 32),
    expires_at timestamptz NOT NULL
);

-- 2. A session also ends after a while without use.
ALTER TABLE admin_sessions
    ADD COLUMN last_used_at timestamptz NOT NULL DEFAULT now();

-- 3. Elections the administration prepared in the panel and has not signed yet. The manifest is complete
--    (canonical bytes, unsigned); the administration's tool fetches it, checks it and signs it. A published
--    election has a row in `elections` with the same id.
CREATE TABLE election_drafts (
    election_id bytea       PRIMARY KEY CHECK (octet_length(election_id) = 28),
    manifest    bytea       NOT NULL,
    -- SHA-256 of the public key of the admin who made it.
    created_by  bytea       NOT NULL CHECK (octet_length(created_by) = 32),
    created_at  timestamptz NOT NULL
);

-- The draft's pictures (same limits as candidates.image).
CREATE TABLE election_draft_images (
    election_id bytea   NOT NULL REFERENCES election_drafts ON DELETE CASCADE,
    number      integer NOT NULL CHECK (number > 0),
    image       bytea   NOT NULL CHECK (octet_length(image) BETWEEN 1 AND 100000),
    PRIMARY KEY (election_id, number)
);
