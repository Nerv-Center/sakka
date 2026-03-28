-- Per-post access control: bitfield + signed share tokens
--
-- Stable bit position for private posts (assigned on first visibility=private).
-- Never reused after deletion to avoid ghost access.
ALTER TABLE posts ADD COLUMN bit_index INTEGER;
CREATE UNIQUE INDEX posts_bit_index ON posts(bit_index) WHERE bit_index IS NOT NULL;

-- Per-user bitmask: bit N set = user can read the post with bit_index=N.
-- Grows dynamically (1 byte per 8 private posts). NULL = no private access.
ALTER TABLE users ADD COLUMN post_access BYTEA;

-- Per-post nonce for HMAC share tokens. Rotating this revokes all
-- outstanding share links for that post without touching any other table.
ALTER TABLE posts ADD COLUMN share_nonce TEXT;
