CREATE TABLE page_drafts (
    page_id INTEGER PRIMARY KEY REFERENCES pages(id) ON DELETE CASCADE,
    draft_json TEXT NOT NULL,
    published_json TEXT,
    revision INTEGER NOT NULL DEFAULT 0,
    published_revision INTEGER
);
