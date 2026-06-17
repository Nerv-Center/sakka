-- Per-job settings snapshot (video crf/av1/max_height/normalize/optimize).
-- Images keep using the `quality` column; video reads params_json.
ALTER TABLE baitai_jobs ADD COLUMN params_json TEXT;
