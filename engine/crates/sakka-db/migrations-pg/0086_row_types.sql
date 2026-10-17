-- Match the existing Rust row contracts without changing stored identities.
DROP INDEX posts_published;
DROP INDEX media_is_private;

ALTER TABLE posts
    ALTER COLUMN draft DROP DEFAULT,
    ALTER COLUMN sticky DROP DEFAULT,
    ALTER COLUMN draft TYPE BOOLEAN USING draft <> 0,
    ALTER COLUMN sticky TYPE BOOLEAN USING sticky <> 0,
    ALTER COLUMN draft SET DEFAULT FALSE,
    ALTER COLUMN sticky SET DEFAULT FALSE,
    ALTER COLUMN bit_index TYPE BIGINT;

ALTER TABLE users
    ALTER COLUMN public_contributions DROP DEFAULT,
    ALTER COLUMN public_contributions TYPE BOOLEAN USING public_contributions <> 0,
    ALTER COLUMN public_contributions SET DEFAULT FALSE;

ALTER TABLE media
    ALTER COLUMN is_private DROP DEFAULT,
    ALTER COLUMN is_private TYPE BOOLEAN USING is_private <> 0,
    ALTER COLUMN is_private SET DEFAULT FALSE,
    ALTER COLUMN size TYPE BIGINT;

ALTER TABLE invitations
    ALTER COLUMN max_uses TYPE BIGINT,
    ALTER COLUMN use_count TYPE BIGINT;
ALTER TABLE post_contributors ALTER COLUMN edit_count TYPE BIGINT;
ALTER TABLE post_shares ALTER COLUMN user_id TYPE BIGINT;
ALTER TABLE baitai_jobs
    ALTER COLUMN quality TYPE BIGINT,
    ALTER COLUMN progress TYPE BIGINT,
    ALTER COLUMN attempts TYPE BIGINT;

ALTER TABLE pages ALTER COLUMN id TYPE BIGINT;
ALTER SEQUENCE pages_id_seq AS BIGINT;
ALTER TABLE media_remixes ALTER COLUMN id TYPE BIGINT;
ALTER SEQUENCE media_remixes_id_seq AS BIGINT;
ALTER TABLE spaces ALTER COLUMN cover_remix_id TYPE BIGINT;

CREATE INDEX posts_published
    ON posts (space, category, date DESC) WHERE draft = FALSE;
CREATE INDEX media_is_private ON media(is_private) WHERE is_private = TRUE;
