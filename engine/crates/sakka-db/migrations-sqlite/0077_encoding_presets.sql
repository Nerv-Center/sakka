CREATE TABLE encoding_presets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    name        TEXT    NOT NULL,
    name_key    TEXT    NOT NULL UNIQUE,
    revision    INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    recipe_json TEXT    NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE encoding_defaults (
    kind      TEXT    PRIMARY KEY,
    -- NO ACTION keeps deletion protected while SQLite reports a foreign-key
    -- violation that callers can classify reliably.
    preset_id INTEGER NOT NULL
        REFERENCES encoding_presets(id) ON DELETE NO ACTION
);
