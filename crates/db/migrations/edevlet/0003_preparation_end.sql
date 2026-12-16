-- SPDX-License-Identifier: MIT OR Apache-2.0
-- The administration may end an election's preparation before the announced time (docs/decisions.md,
-- "Faz 10", "Hazırlığı erken bitirme"), once per election. The signed order (canonical bytes of
-- Signed<PreparationEnd>): no permit is given from its time on.
ALTER TABLE elections
    ADD COLUMN preparation_end bytea;
