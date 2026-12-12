CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL);
CREATE TABLE tasks (
  id TEXT PRIMARY KEY, identity TEXT NOT NULL, position INTEGER NOT NULL,
  state TEXT NOT NULL, spec TEXT NOT NULL, progress TEXT NOT NULL DEFAULT '{}',
  path TEXT, attempts INTEGER NOT NULL DEFAULT 0, retry_after INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX tasks_order ON tasks(state, position);
CREATE TABLE library (id TEXT PRIMARY KEY, identity TEXT NOT NULL, body TEXT NOT NULL);
CREATE INDEX library_identity ON library(identity);
CREATE TABLE log (id INTEGER PRIMARY KEY, stamp TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP, message TEXT NOT NULL);
PRAGMA user_version=1;
