-- OtakuBox schema v3 (Phase 3b): the user's own details, and the audio player. Only adds; no
-- existing row changes.

-- Set by hand, like custom_title and custom_cover. NULL: not set. A fetch never writes these.
ALTER TABLE works ADD COLUMN custom_circle TEXT;
ALTER TABLE works ADD COLUMN custom_voice_actors TEXT;  -- JSON list
ALTER TABLE works ADD COLUMN custom_tags TEXT;          -- JSON list
ALTER TABLE works ADD COLUMN custom_type TEXT CHECK (custom_type IN ('game', 'voice', 'manga', 'cg', 'video', 'other'));

-- Where the user is in a work. Belongs to the product code, like sessions, so it survives
-- unlinking a folder and removing a work.
CREATE TABLE listen_state (
  code        TEXT PRIMARY KEY REFERENCES dlsite_works(code),
  version     BLOB,                       -- the chosen version (media/tracks.rs), raw bytes
  track       BLOB,                       -- relative to the install, raw bytes; NULL: nothing to resume
  position_ms INTEGER NOT NULL DEFAULT 0,
  updated_at  TEXT NOT NULL
);

-- Listening time, apart from playtime (sessions). duration_s is only time sound was playing.
CREATE TABLE listen_sessions (
  id         INTEGER PRIMARY KEY,
  code       TEXT NOT NULL REFERENCES dlsite_works(code),
  started_at TEXT NOT NULL,
  last_at    TEXT NOT NULL,
  duration_s INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX listen_sessions_code ON listen_sessions(code);
