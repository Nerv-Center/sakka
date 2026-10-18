CREATE TABLE media_uploads (
    filename TEXT PRIMARY KEY,
    token TEXT NOT NULL,
    uploaded_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    pending BOOLEAN NOT NULL,
    verified BOOLEAN NOT NULL DEFAULT FALSE,
    retain_authority BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE INDEX idx_media_uploads_token ON media_uploads(token);
