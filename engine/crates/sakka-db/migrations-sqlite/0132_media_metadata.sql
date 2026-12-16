-- Alt text, caption and focal point per media file. A file without any of
-- the three has no row. The focal point is two coordinates from 0 to 10000
-- along each axis, both set or both unset.
CREATE TABLE media_metadata (
    filename   TEXT PRIMARY KEY REFERENCES media(filename) ON DELETE CASCADE,
    alt_text   TEXT,
    caption    TEXT,
    focal_x    INTEGER,
    focal_y    INTEGER,
    updated_at INTEGER NOT NULL,
    updated_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    CHECK (
        (focal_x IS NULL AND focal_y IS NULL)
        OR (focal_x IS NOT NULL AND focal_y IS NOT NULL
            AND focal_x BETWEEN 0 AND 10000 AND focal_y BETWEEN 0 AND 10000)
    )
);
