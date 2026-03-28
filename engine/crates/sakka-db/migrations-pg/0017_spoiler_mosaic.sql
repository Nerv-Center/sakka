INSERT INTO settings (key, value, updated_at) VALUES
    ('component.spoiler.mosaic_block_size', '10', 0)
ON CONFLICT DO NOTHING;
