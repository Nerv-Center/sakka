-- DB-backed media manifest, replacing LocalBackend's .manifest.json file.
-- uploaded_by is SET NULL on user delete: files are kept, uploader identity forgotten.
CREATE TABLE media (
    filename      TEXT    PRIMARY KEY,
    content_type  TEXT    NOT NULL,
    size          INTEGER NOT NULL,
    sha256        TEXT    NOT NULL,
    uploaded_at   BIGINT  NOT NULL,
    uploaded_by   BIGINT  REFERENCES users(id) ON DELETE SET NULL
);
CREATE INDEX media_uploader ON media(uploaded_by);
CREATE INDEX media_date     ON media(uploaded_at DESC);
