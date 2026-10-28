-- Require a new generation after an upgrade before serving public output.
ALTER TABLE public_build_state ADD COLUMN privacy_revision BIGINT NOT NULL DEFAULT 0;
ALTER TABLE public_build_state ADD COLUMN published_revision BIGINT NOT NULL DEFAULT -1;
UPDATE public_build_state SET privacy_revision = revision WHERE id = 1;
