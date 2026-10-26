CREATE TABLE operator_permissions (
    user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    assigned_at BIGINT NOT NULL
);
