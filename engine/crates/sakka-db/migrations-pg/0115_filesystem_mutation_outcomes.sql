CREATE TABLE filesystem_mutation_outcomes (
    operation_id TEXT PRIMARY KEY NOT NULL,
    outcome TEXT NOT NULL CHECK (outcome IN ('committed', 'aborted'))
);
