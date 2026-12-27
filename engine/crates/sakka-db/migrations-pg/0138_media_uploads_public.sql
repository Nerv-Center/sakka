-- Whether nothing but public uploads of the owner in this record may still
-- arrive under the name, and no file of theirs was published yet.
ALTER TABLE media_uploads ADD COLUMN public_upload BOOLEAN NOT NULL DEFAULT FALSE;
