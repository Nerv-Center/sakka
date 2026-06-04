-- CSS-extension addon placements: an addon *instance*.
--
-- Which addon (type, a file-package on disk like a theme) is placed on which
-- catalog slot, in which scope, with its parameter values. A missing row means
-- "no addon there". The composite PK allows several distinct addons on one slot
-- and one addon across several slots, but not the same addon twice on the same
-- slot in the same scope.

CREATE TABLE IF NOT EXISTS addon_placements (
    scope      TEXT    NOT NULL,   -- default | homepage | space.<slug>
    slot_id    TEXT    NOT NULL,   -- catalog slot id (e.g. "card")
    addon_id   TEXT    NOT NULL,   -- addon type id (the file-package)
    params     TEXT    NOT NULL DEFAULT '{}',  -- JSON parameter values
    updated_at BIGINT  NOT NULL,
    PRIMARY KEY (scope, slot_id, addon_id)
);
