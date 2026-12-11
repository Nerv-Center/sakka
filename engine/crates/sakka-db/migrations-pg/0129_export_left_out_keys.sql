-- The content keys a build left out of the site, stored with its export
-- snapshot so recovery keeps the same export files that build kept.
ALTER TABLE space_export_generations ADD COLUMN left_out_json TEXT NOT NULL DEFAULT '[]';
