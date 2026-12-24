-- Collections (Phase 5b): groups the user makes. Only adds; no existing row changes. A work is in
-- one by its product code, like sessions, so it's still there after removing it and adding it back.

CREATE TABLE collections (
  id         INTEGER PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
  created_at TEXT NOT NULL
);

CREATE TABLE collection_works (
  collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  code          TEXT NOT NULL REFERENCES dlsite_works(code),
  added_at      TEXT NOT NULL,
  PRIMARY KEY (collection_id, code)
);
CREATE INDEX collection_works_code ON collection_works(code);
