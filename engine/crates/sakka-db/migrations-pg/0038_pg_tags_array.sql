-- Convert tags from JSON text to native TEXT[] array.
-- Enables GIN indexing and native array operators (@>, &&, ANY).

-- Step 1: Add new column
ALTER TABLE posts ADD COLUMN tags_arr TEXT[] NOT NULL DEFAULT '{}';

-- Step 2: Migrate existing JSON data to array
UPDATE posts SET tags_arr = ARRAY(
    SELECT jsonb_array_elements_text(tags::jsonb)
) WHERE tags IS NOT NULL AND tags != '[]';

-- Step 3: Drop old column and rename
ALTER TABLE posts DROP COLUMN tags;
ALTER TABLE posts RENAME COLUMN tags_arr TO tags;

-- Step 4: GIN index for fast containment queries (WHERE 'rust' = ANY(tags))
CREATE INDEX posts_tags ON posts USING GIN(tags);
