-- Heavy media-conversion job queue. The main process enqueues AVIF/JXL
-- (and, in a later increment, video) jobs; the standalone sakka-convert
-- worker claims and processes them. WebP stays inline and is never queued.
CREATE TABLE convert_jobs (
    id              BIGSERIAL PRIMARY KEY,
    media_filename  TEXT    NOT NULL,
    space           TEXT,
    backend         TEXT    NOT NULL,
    kind            TEXT    NOT NULL,                       -- 'avif' | 'jxl' | 'video'
    quality         INTEGER NOT NULL DEFAULT 80,
    status          TEXT    NOT NULL DEFAULT 'pending',     -- pending|processing|done|failed
    progress        INTEGER NOT NULL DEFAULT 0,
    attempts        INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT,
    claimed_by      BIGINT  REFERENCES api_tokens(id) ON DELETE SET NULL,
    claimed_at      BIGINT,
    created_at      BIGINT  NOT NULL,
    completed_at    BIGINT
);

-- The claim query scans for the oldest pending (or stale-processing) job.
CREATE INDEX idx_convert_jobs_status ON convert_jobs(status, created_at);
