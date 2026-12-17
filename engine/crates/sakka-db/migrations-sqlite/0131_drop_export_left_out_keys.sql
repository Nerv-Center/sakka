-- Exports are written as published even when they link to content the
-- build left out, so recovery no longer needs the keys a build left out.
ALTER TABLE space_export_generations DROP COLUMN left_out_json;
