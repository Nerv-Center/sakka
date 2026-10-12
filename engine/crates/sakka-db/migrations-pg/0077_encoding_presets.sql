CREATE TABLE encoding_presets (
    id          BIGSERIAL PRIMARY KEY,
    name        TEXT   NOT NULL,
    name_key    TEXT   NOT NULL UNIQUE,
    revision    BIGINT NOT NULL DEFAULT 1 CHECK (revision >= 1),
    recipe_json TEXT   NOT NULL,
    created_at  BIGINT NOT NULL,
    updated_at  BIGINT NOT NULL
);

CREATE TABLE encoding_defaults (
    kind      TEXT   PRIMARY KEY,
    -- Match SQLite's immediate, classifiable foreign-key failure contract.
    preset_id BIGINT NOT NULL
        REFERENCES encoding_presets(id) ON DELETE NO ACTION
);
