-- OtakuBox schema v1.
-- works, installs, library_roots and settings hold user data. dlsite_works is the metadata
-- cache, keyed by product code: it outlives a removed work, so adding it back needs no request.
-- Timestamps are RFC 3339 UTC. Paths are raw bytes plus a display string, because folder names
-- from Japanese archives aren't always valid UTF-8.

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL            -- JSON
);

CREATE TABLE library_roots (
  id           INTEGER PRIMARY KEY,
  path         BLOB NOT NULL UNIQUE,
  path_display TEXT NOT NULL,
  added_at     TEXT NOT NULL,
  last_scan_at TEXT
);

CREATE TABLE works (
  id           INTEGER PRIMARY KEY,
  code         TEXT NOT NULL UNIQUE,
  date_added   TEXT NOT NULL,
  -- Set by hand for works DLsite doesn't offer. A fetch never writes these.
  custom_title TEXT,
  custom_cover TEXT              -- file name in <data>/covers/custom/
);

CREATE TABLE installs (
  id           INTEGER PRIMARY KEY,
  work_id      INTEGER NOT NULL REFERENCES works(id) ON DELETE CASCADE,
  path         BLOB NOT NULL UNIQUE,
  path_display TEXT NOT NULL,
  is_file      INTEGER NOT NULL DEFAULT 0,
  missing      INTEGER NOT NULL DEFAULT 0,
  date_added   TEXT NOT NULL
);
CREATE INDEX installs_work ON installs(work_id);

CREATE TABLE dlsite_works (
  code           TEXT PRIMARY KEY,
  -- pending: never fetched. ok: metadata cached. unavailable: DLsite answered with nothing.
  -- failed: the request or the answer was broken. Only 'pending' is ever fetched by itself.
  state          TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'ok', 'unavailable', 'failed')),
  title_ja       TEXT,
  title_en       TEXT,
  circle_ja      TEXT,
  circle_en      TEXT,
  tags_ja        TEXT NOT NULL DEFAULT '[]',
  tags_en        TEXT NOT NULL DEFAULT '[]',
  voice_actors   TEXT NOT NULL DEFAULT '[]',
  description_ja TEXT,
  description_en TEXT,
  dlsite_type    TEXT,           -- DLsite's own code, e.g. SOU
  work_type      TEXT NOT NULL DEFAULT 'other',
  age_rating     TEXT CHECK (age_rating IN ('all', 'r15', 'r18')),
  release_date   TEXT,
  cover_url      TEXT,           -- as DLsite returned it (may belong to another code)
  cover_file     TEXT,           -- file name in <data>/covers/
  cover_file_url TEXT,           -- where cover_file came from
  cover_pending  INTEGER NOT NULL DEFAULT 0, -- first cover download still to do
  raw_ja         TEXT,
  raw_en         TEXT,
  fetched_at     TEXT,
  last_error     TEXT            -- the last attempt's problem; NULL after a success
);
