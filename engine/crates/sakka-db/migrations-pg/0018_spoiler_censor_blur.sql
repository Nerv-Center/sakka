INSERT INTO settings (key, value, updated_at) VALUES
    ('component.spoiler.censor_blur', '1.5', 0)
ON CONFLICT DO NOTHING;
