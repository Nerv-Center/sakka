-- baitai's OWN API keys, decoupled from Sakka's user-scoped api_tokens. A key
-- authenticates a CLIENT of baitai by ROLE, not by Sakka user:
--   'submit' = may POST jobs + read status (e.g. Sakka, a CLI)
--   'worker' = may claim jobs + report results
-- key_hash = hex(sha256(raw_key)); raw keys are shown once at creation.
CREATE TABLE baitai_api_keys (
    id           BIGSERIAL PRIMARY KEY,
    key_hash     TEXT    NOT NULL UNIQUE,
    role         TEXT    NOT NULL,
    label        TEXT    NOT NULL,
    created_at   BIGINT  NOT NULL,
    last_used_at BIGINT,
    revoked      BOOLEAN NOT NULL DEFAULT FALSE
);
