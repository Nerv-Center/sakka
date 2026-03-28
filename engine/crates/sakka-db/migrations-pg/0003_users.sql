CREATE TABLE users (
    id            BIGSERIAL PRIMARY KEY,
    username      TEXT      NOT NULL UNIQUE,
    password_hash TEXT      NOT NULL,
    role          TEXT      NOT NULL DEFAULT 'author',
    created_at    BIGINT    NOT NULL,
    updated_at    BIGINT    NOT NULL
);
