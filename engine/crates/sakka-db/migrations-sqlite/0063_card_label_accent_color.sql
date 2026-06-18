-- 0063_card_label_accent_color.sql
-- Chapter card identity: a free-text kicker label and a per-space accent.
ALTER TABLE spaces ADD COLUMN card_label TEXT;
ALTER TABLE spaces ADD COLUMN accent_color TEXT;
