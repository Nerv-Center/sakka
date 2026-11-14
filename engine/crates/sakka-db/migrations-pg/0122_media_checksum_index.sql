-- Speed up matching existing media by checksum.
CREATE INDEX media_sha256 ON media(sha256);
