-- Application-computed Unicode route keys keep public reads scoped and portable.
-- Existing metadata is backfilled in bounded batches before serving reads.
ALTER TABLE post_document_heads ADD COLUMN category_key TEXT;
ALTER TABLE post_document_heads ADD COLUMN slug_key TEXT;
ALTER TABLE post_route_reservations ADD COLUMN category_key TEXT;
ALTER TABLE post_route_reservations ADD COLUMN slug_key TEXT;
CREATE INDEX post_document_portable_location ON post_document_heads(space,category_key,slug_key);
CREATE INDEX post_reservation_portable_location ON post_route_reservations(space,category_key,slug_key);
