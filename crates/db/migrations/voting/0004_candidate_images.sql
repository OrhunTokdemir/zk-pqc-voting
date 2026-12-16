-- SPDX-License-Identifier: MIT OR Apache-2.0
--
-- Phase 10 (docs/decisions.md, "Faz 10"): the candidates' pictures.
--
-- Still true after this migration: no column records WHEN a voter did something, and no column holds an
-- address or identity (crates/db/tests/migrations.rs).

-- 1. Manifests are format 2 from here on (the digest of each picture is signed in the manifest) and the
--    services read no other format. The canonical bytes start with the format version. A development
--    database that still holds elections of format 1 cannot be used any more: stop with a clear message
--    instead of failing at every request. There is no other data in format 1.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM elections WHERE get_byte(manifest, 0) <> 2) THEN
        RAISE EXCEPTION 'this database holds elections of an older manifest format; reset it (make db-reset)';
    END IF;
END
$$;

-- 2. The picture itself (JPEG or PNG, at most 100,000 bytes: crates/api images), checked against the signed
--    digest before it is stored. NULL: the candidate has none. Public, like the rest of the manifest; it is
--    not published on Arweave.
ALTER TABLE candidates
    ADD COLUMN image bytea CHECK (octet_length(image) BETWEEN 1 AND 100000);
