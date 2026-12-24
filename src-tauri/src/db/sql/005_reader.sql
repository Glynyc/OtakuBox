-- OtakuBox schema v5 (Phase 3c): the reader's memory. Only adds; no existing row changes. Both
-- tables belong to the product code, like listen_state, so they survive unlinking a folder and
-- removing a work.

-- NULL: not chosen, so the default for the work's type applies.
CREATE TABLE read_state (
  code         TEXT PRIMARY KEY REFERENCES dlsite_works(code),
  version      BLOB,                      -- the chosen version (media/pages.rs), raw bytes
  layout       TEXT CHECK (layout IN ('single', 'double', 'scroll')),
  direction    TEXT CHECK (direction IN ('rtl', 'ltr')),
  fit          TEXT CHECK (fit IN ('width', 'height', 'original')),
  zoom         REAL,
  cover_offset INTEGER,
  finished_at  TEXT,
  updated_at   TEXT NOT NULL
);

-- The page the user is on in each version. No row: at the start.
CREATE TABLE read_positions (
  code       TEXT NOT NULL REFERENCES dlsite_works(code),
  version    BLOB NOT NULL,
  page       BLOB NOT NULL,               -- the file, or its name in the archive, raw bytes
  page_n     INTEGER NOT NULL,            -- for when that file is gone
  updated_at TEXT NOT NULL,
  PRIMARY KEY (code, version)
);
