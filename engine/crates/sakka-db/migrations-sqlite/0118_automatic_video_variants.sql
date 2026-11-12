-- Media revisions are opaque identities, including for pre-versioned sources.
INSERT INTO media_versions (filename, version)
SELECT filename, lower(hex(randomblob(16))) FROM media WHERE 1
ON CONFLICT(filename) DO NOTHING;

ALTER TABLE baitai_jobs ADD COLUMN source_version TEXT;
UPDATE baitai_jobs SET source_version = (
    SELECT version FROM media_versions WHERE filename = baitai_jobs.media_filename
);

CREATE TABLE automatic_video_variants (
    filename TEXT PRIMARY KEY REFERENCES media(filename) ON DELETE CASCADE,
    backend TEXT NOT NULL,
    source_version TEXT NOT NULL,
    has_av1 INTEGER NOT NULL CHECK (has_av1 IN (0, 1)),
    job_created_at BIGINT NOT NULL,
    job_id BIGINT NOT NULL
);

-- Adopt the currently visible successful selection; future revisions fence it.
WITH candidates AS (
    SELECT j.media_filename, j.backend, j.source_version, j.created_at, j.id,
           CASE WHEN json_valid(j.params_json)
                THEN COALESCE(json_type(j.params_json, '$.av1') = 'true', 0)
                ELSE 0 END AS has_av1,
           row_number() OVER (
               PARTITION BY j.media_filename ORDER BY j.created_at DESC, j.id DESC
           ) AS selection_rank
    FROM baitai_jobs j JOIN media m ON m.filename = j.media_filename AND m.backend = j.backend
    WHERE j.kind = 'video' AND j.status = 'done' AND j.source_version IS NOT NULL
      AND CASE WHEN json_valid(j.params_json)
               THEN json_type(j.params_json, '$._encoding') IS NULL ELSE 1 END
)
INSERT INTO automatic_video_variants
    (filename, backend, source_version, has_av1, job_created_at, job_id)
SELECT media_filename, backend, source_version, has_av1, created_at, id
FROM candidates WHERE selection_rank = 1;
