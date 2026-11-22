-- The authority a background job was queued under, rechecked whenever the job
-- acts. Values: 'admin', 'uploader', 'submit_key', 'system'. Any other value
-- refuses the job.
ALTER TABLE baitai_jobs ADD COLUMN authority TEXT NOT NULL DEFAULT 'unrecorded';
-- Jobs routed to a remote hub keep a local row so their capabilities can be
-- checked here. The row is marked hub_routed when it is admitted, before the
-- hub assigns hub_job_id, and local workers never claim a marked row.
ALTER TABLE baitai_jobs ADD COLUMN hub_job_id TEXT;
ALTER TABLE baitai_jobs ADD COLUMN hub_routed INTEGER NOT NULL DEFAULT 0;

UPDATE baitai_jobs SET authority = CASE
    WHEN created_by_key IS NOT NULL THEN 'submit_key'
    WHEN created_by IS NULL THEN 'system'
    WHEN kind = 'blender' OR params_json LIKE '%"\_encoding"%' ESCAPE '\' THEN 'admin'
    ELSE 'uploader'
END;

-- Submit keys named their own space. Recompute it from the filename: a space
-- prefix of letters, digits, '-' and '_' (not starting with '_'), then one
-- filename that does not start with '.' and holds no '/' or '\'.
UPDATE baitai_jobs SET space = CASE
    WHEN instr(media_filename, '/') > 1
     AND substr(media_filename, 1, 1) <> '_'
     AND substr(media_filename, 1, instr(media_filename, '/') - 1)
         NOT GLOB '*[^A-Za-z0-9_-]*'
     AND substr(media_filename, instr(media_filename, '/') + 1) <> ''
     AND instr(substr(media_filename, instr(media_filename, '/') + 1), '/') = 0
     AND instr(substr(media_filename, instr(media_filename, '/') + 1), '\') = 0
     AND instr(substr(media_filename, instr(media_filename, '/') + 1), char(0)) = 0
     AND substr(media_filename, instr(media_filename, '/') + 1, 1) <> '.'
    THEN substr(media_filename, 1, instr(media_filename, '/') - 1)
    ELSE NULL
END
WHERE created_by_key IS NOT NULL;

-- A submit key reaches media only where its owner can read it and its scope
-- covers it. Keys without an owner are refused until re-created.
ALTER TABLE baitai_api_keys ADD COLUMN owner_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE baitai_api_keys ADD COLUMN instance_media INTEGER NOT NULL DEFAULT 0;

CREATE TABLE baitai_api_key_spaces (
    key_id INTEGER NOT NULL REFERENCES baitai_api_keys(id) ON DELETE CASCADE,
    space  TEXT    NOT NULL,
    PRIMARY KEY (key_id, space)
);
