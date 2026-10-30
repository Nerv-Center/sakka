-- Exact generation captures are serialized one bounded document at a time.
-- They are publication receipts, not editable authoring storage.
CREATE TABLE post_export_inputs (
 generation TEXT NOT NULL REFERENCES post_export_generations(generation) ON DELETE CASCADE,
 post_id TEXT NOT NULL, input_json TEXT NOT NULL,
 PRIMARY KEY(generation,post_id)
);
CREATE INDEX post_export_input_owner ON post_export_inputs(post_id);
