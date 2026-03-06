-- Spoiler text customisation (i18n) and box overlay pattern/image support.
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
    ('component.spoiler.reveal_label',       '⚠ Spoiler — click to reveal', 0),
    ('component.spoiler.placeholder_pattern', 'none',                        0),
    ('component.spoiler.placeholder_image',  '',                             0);
