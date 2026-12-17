-- SPDX-License-Identifier: MIT OR Apache-2.0
-- The proofs between the ballots and the final proof are published on Arweave (docs/decisions.md, "Faz 11",
-- "Ara katman ispatları"): without them nobody outside can check the final proof of an election with more
-- than one group. One row per proof, named by its place in the aggregation.

-- `<level>-<index>`, without leading zeros: level 0 holds the groups (its `Layer` tag).
ALTER TABLE arweave_items
    ADD COLUMN layer text CHECK (layer ~ '^(0|[1-9][0-9]{0,2})-(0|[1-9][0-9]{0,9})$');

ALTER TABLE arweave_items DROP CONSTRAINT arweave_items_kind_check;
ALTER TABLE arweave_items ADD CONSTRAINT arweave_items_kind_check CHECK (kind IN (
    'manifest', 'eligibility-tree', 'preparation-end', 'voting-tree', 'ballot-proof', 'ballot-list',
    'layer-proof', 'aggregate-proof'));
ALTER TABLE arweave_items ADD CONSTRAINT arweave_items_layer_kind CHECK (
    (kind = 'layer-proof') = (layer IS NOT NULL));

-- Still one row per item: now also per place for layer proofs.
DROP INDEX arweave_items_once;
CREATE UNIQUE INDEX arweave_items_once
    ON arweave_items (election_id, kind, proof_id, layer) NULLS NOT DISTINCT;
