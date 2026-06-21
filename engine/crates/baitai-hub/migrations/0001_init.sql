-- baitai-hub's own schema (sqlite-first; the hub is a single service). This is
-- the CONSOLIDATED form of the in-tree baitai_jobs/baitai_api_keys migration
-- history (sakka-db 0066/0068/0069/0070/0072/0073/0074). The in-tree copies are
-- retired in Phase 4. Note `claimed_by` references the hub's OWN api keys, not
-- Sakka's tokens — the hub has no users/api_tokens.

CREATE TABLE baitai_api_keys (
    id           INTEGER PRIMARY KEY,
    key_hash     TEXT    NOT NULL UNIQUE,
    role         TEXT    NOT NULL,          -- 'submit' | 'worker' | 'admin'
    label        TEXT    NOT NULL,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    revoked      INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE baitai_jobs (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    media_filename  TEXT    NOT NULL,
    space           TEXT,
    backend         TEXT    NOT NULL,
    kind            TEXT    NOT NULL,                  -- 'avif' | 'jxl' | 'video' | 'blender'
    quality         INTEGER NOT NULL DEFAULT 80,
    params_json     TEXT,                              -- VideoParams / BlenderParams snapshot
    status          TEXT    NOT NULL DEFAULT 'pending',-- pending|processing|done|failed|canceled
    progress        INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT,
    error_log       TEXT,                              -- JSON array of per-attempt failures
    claimed_by      INTEGER REFERENCES baitai_api_keys(id) ON DELETE SET NULL,
    claimed_at      INTEGER,
    created_at      INTEGER NOT NULL,
    completed_at    INTEGER,
    created_by      INTEGER,                           -- submit-key id (per-key quota basis)
    download_url    TEXT,                              -- submit-time source read-cap URL
    outputs_json    TEXT                               -- submit-time [{format,url}] write caps
);

-- Claim scans oldest pending / stale-processing; quota counts by (created_by, status).
CREATE INDEX idx_baitai_jobs_status ON baitai_jobs(status, created_at);
CREATE INDEX idx_baitai_jobs_created_by ON baitai_jobs(created_by, status);
