 -- Add migration script here
CREATE TABLE comments
  (
     id            INTEGER PRIMARY KEY,
     comment       TEXT NOT NULL,
     publish_time  INTEGER,
     received_time INTEGER
  );

CREATE TABLE tasks
  (
     id            INTEGER PRIMARY KEY,
     comment       TEXT NOT NULL,
     timestamp     INTEGER,
     publish_time  INTEGER,
     received_time INTEGER
  );

CREATE TABLE reminders
  (
     id            INTEGER PRIMARY KEY,
     comment       TEXT NOT NULL,
     timestamp     INTEGER NOT NULL,
     publish_time  INTEGER,
     received_time INTEGER
  );

-- id: id in respective table.
-- folder: 't':tasks, 'c':comments, 'r':reminders
CREATE TABLE tags
  (
     id     INTEGER,
     folder TEXT,
     tag    TEXT
  );