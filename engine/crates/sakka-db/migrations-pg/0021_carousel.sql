-- Carousel component defaults
INSERT INTO settings (key, value, updated_at) VALUES
    ('component.carousel.transition_speed', '300',  0),
    ('component.carousel.show_arrows',      'true', 0),
    ('component.carousel.show_dots',        'true', 0),
    ('component.carousel.max_height',       '500',  0)
ON CONFLICT DO NOTHING;
