-- Deleted posts must not release access bits still present in user masks.
CREATE TABLE post_access_allocator (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    next_bit BIGINT NOT NULL CHECK (next_bit >= 0)
);

INSERT INTO post_access_allocator (id, next_bit)
SELECT 1, GREATEST(
    COALESCE((SELECT MAX(bit_index) + 1 FROM posts), 0),
    COALESCE((SELECT MAX(OCTET_LENGTH(post_access)::BIGINT) * 8 FROM users), 0)
);
