-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- e-Devlet mock database (owner and only user: the `edevlet` role). It is the only place where an
-- identity is linked to a registration key K. The voting services cannot connect to it
-- (deploy/postgres/init/01-init.sh; tested in crates/db/tests/access.rs).
--
-- Encodings as in the voting database: election id 28 bytes, digests (K, eligibility leaves, C_e) 32 bytes,
-- signed statements as canonical postcard bytes.

-- Mock accounts. Only `TEST-` identities exist: a real national identity number (11 digits) can never be
-- stored, even by mistake. Birth date and province are fake (the devtool generates them) and decide
-- eligibility.
CREATE TABLE credentials (
    identity      text     PRIMARY KEY CHECK (identity ~ '^TEST-[0-9A-Za-z-]{1,59}$'),
    -- Argon2id in PHC string format ($argon2id$v=19$m=...,t=...,p=...$salt$hash).
    password_hash text     NOT NULL CHECK (password_hash LIKE '$argon2id$%'),
    birth_date    date     NOT NULL,
    -- Province (plate) code 1-81.
    province      smallint NOT NULL CHECK (province BETWEEN 1 AND 81)
);

-- Registrations: identity <-> K. A voter has one active K; registering a new K revokes the old one
-- (the old row stays, marked revoked).
CREATE TABLE registrations (
    id               bigint  GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    identity         text    NOT NULL REFERENCES credentials,
    registration_key bytea   NOT NULL UNIQUE CHECK (octet_length(registration_key) = 32),
    revoked          boolean NOT NULL DEFAULT false
);
-- One active K per identity.
CREATE UNIQUE INDEX registrations_one_active ON registrations (identity) WHERE NOT revoked;

-- Eligibility tree of an election, built once at the registration cutoff: the leaves H(K, election id)
-- of the eligible voters, sorted by value.
CREATE TABLE eligibility_trees (
    election_id bytea    PRIMARY KEY CHECK (octet_length(election_id) = 28),
    -- e-Devlet's Signed<EligibilityRoot> (root, election id, leaf count, depth).
    signed_root bytea    NOT NULL,
    leaf_count  integer  NOT NULL CHECK (leaf_count >= 0),
    tree_depth  smallint NOT NULL CHECK (tree_depth BETWEEN 1 AND 16),
    -- The real (non-padding) leaves, sorted, 32 bytes each, concatenated.
    leaves      bytea    NOT NULL,
    CHECK (octet_length(leaves) = 32 * leaf_count),
    CHECK (leaf_count <= (1 << tree_depth))
);

-- Permits e-Devlet has issued: only (election id, C_e), so e-Devlet learns which C_e are eligible but
-- not whose they are. No identity, no IP, no time. The signed permit is kept because the same C_e must
-- always get the same signature back.
CREATE TABLE approvals (
    election_id bytea NOT NULL REFERENCES eligibility_trees,
    commitment  bytea NOT NULL CHECK (octet_length(commitment) = 32),
    -- Signed<Permit>.
    permit      bytea NOT NULL,
    PRIMARY KEY (election_id, commitment)
);

-- Login sessions of the mock (registration needs one; the permit endpoint does not).
CREATE TABLE sessions (
    -- SHA-256 of the 256-bit opaque session token. The token itself is never stored.
    token_hash bytea       PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    identity   text        NOT NULL REFERENCES credentials,
    expires_at timestamptz NOT NULL
);
