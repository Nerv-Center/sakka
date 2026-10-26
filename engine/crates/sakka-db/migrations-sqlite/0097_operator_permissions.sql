CREATE TABLE operator_permissions (
    user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    assigned_at INTEGER NOT NULL
);
