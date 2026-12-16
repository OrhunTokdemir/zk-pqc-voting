-- SPDX-License-Identifier: MIT OR Apache-2.0
-- The administration may end an election's preparation before the announced time (docs/decisions.md,
-- "Faz 10", "Hazırlığı erken bitirme"), once per election.

-- The signed order (canonical bytes of Signed<PreparationEnd>), as served and published. With it,
-- elections.preparation_end holds the order's time instead of the manifest's: the column is the end in
-- force, the manifest in the same row keeps the announced one.
ALTER TABLE elections
    ADD COLUMN preparation_end_signed bytea;

-- The order is published on Arweave, so everyone sees that the announced schedule was cut short.
ALTER TABLE arweave_items DROP CONSTRAINT arweave_items_kind_check;
ALTER TABLE arweave_items ADD CONSTRAINT arweave_items_kind_check CHECK (kind IN (
    'manifest', 'eligibility-tree', 'preparation-end', 'voting-tree', 'ballot-proof', 'ballot-list',
    'aggregate-proof'));
