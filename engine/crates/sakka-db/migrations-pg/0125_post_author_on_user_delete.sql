-- Deleting an account keeps the posts it authored and clears their author.
-- Replace every foreign key from posts.author_id to users with one that sets
-- the reference to NULL.
DO $$
DECLARE constraint_name TEXT;
BEGIN
    FOR constraint_name IN
        SELECT c.conname FROM pg_constraint c
        JOIN pg_attribute a ON a.attrelid=c.conrelid AND a.attnum=ANY(c.conkey)
        WHERE c.contype='f' AND c.conrelid='posts'::regclass
          AND c.confrelid='users'::regclass AND a.attname='author_id'
    LOOP
        EXECUTE format('ALTER TABLE posts DROP CONSTRAINT %I', constraint_name);
    END LOOP;
END $$;
ALTER TABLE posts
    ADD CONSTRAINT posts_author_id_fkey
    FOREIGN KEY (author_id) REFERENCES users(id) ON DELETE SET NULL;
