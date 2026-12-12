CREATE TABLE publications (
    task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
    receipt TEXT NOT NULL
);
PRAGMA user_version=2;
