-- Dissolve the render-dead per-space card-style columns.
--
-- All cards render through the universal CardSpec partial now: the container
-- picks the card_style (so cover_display's per-space style choice is gone), and
-- the goo is the `custom` card_style (so card_custom's per-space blob is gone).
-- The space's FACE is preserved in separate columns (cover, cover_video,
-- accent_color, card_label, card_source, card_animation) and is untouched here,
-- so no backfill is required.
ALTER TABLE spaces DROP COLUMN cover_display;
ALTER TABLE spaces DROP COLUMN card_custom;
