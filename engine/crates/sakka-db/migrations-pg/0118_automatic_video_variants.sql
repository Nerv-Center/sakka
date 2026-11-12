INSERT INTO media_versions (filename, version)
SELECT filename, gen_random_uuid()::text FROM media
ON CONFLICT(filename) DO NOTHING;

ALTER TABLE baitai_jobs ADD COLUMN source_version TEXT;
UPDATE baitai_jobs SET source_version = (
    SELECT version FROM media_versions WHERE filename = baitai_jobs.media_filename
);

CREATE TABLE automatic_video_variants (
    filename TEXT PRIMARY KEY REFERENCES media(filename) ON DELETE CASCADE,
    backend TEXT NOT NULL,
    source_version TEXT NOT NULL,
    has_av1 BOOLEAN NOT NULL,
    job_created_at BIGINT NOT NULL,
    job_id BIGINT NOT NULL
);

-- Old optional parameter snapshots were not constrained to valid JSON.
CREATE FUNCTION sakka_migration_0118_video_params(raw TEXT) RETURNS JSONB
LANGUAGE plpgsql IMMUTABLE STRICT AS $$
BEGIN
    RETURN raw::jsonb;
EXCEPTION WHEN data_exception THEN
    RETURN NULL;
END;
$$;

WITH decoded AS (
    SELECT j.*, sakka_migration_0118_video_params(j.params_json) AS params
    FROM baitai_jobs j WHERE j.kind = 'video' AND j.status = 'done'
), candidates AS (
    SELECT j.media_filename, j.backend, j.source_version, j.created_at, j.id,
           COALESCE(j.params->'av1' = 'true'::jsonb, FALSE) AS has_av1,
           row_number() OVER (
               PARTITION BY j.media_filename ORDER BY j.created_at DESC, j.id DESC
           ) AS selection_rank
    FROM decoded j JOIN media m ON m.filename = j.media_filename AND m.backend = j.backend
    WHERE j.source_version IS NOT NULL
      AND NOT COALESCE(jsonb_typeof(j.params) = 'object' AND j.params ? '_encoding', FALSE)
)
INSERT INTO automatic_video_variants
    (filename, backend, source_version, has_av1, job_created_at, job_id)
SELECT media_filename, backend, source_version, has_av1, created_at, id
FROM candidates WHERE selection_rank = 1;

DROP FUNCTION sakka_migration_0118_video_params(TEXT);
