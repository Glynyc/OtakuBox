-- The purchase list (Phase 4), keyed by product code: it outlives a removed work and a log out.
-- A sync only adds and updates. The details are DLsite Play's, and are shown only while
-- dlsite_works has no real metadata ('ok'). They're empty for works DLsite returned nothing for.
CREATE TABLE purchases (
  code         TEXT PRIMARY KEY,
  sales_date   TEXT,                        -- when it was bought, as the sales list says
  skipped      INTEGER NOT NULL DEFAULT 0,  -- left out in the review, or removed from the library
  first_seen   TEXT NOT NULL,
  -- Everything below is read from `raw` (dlsite/purchase.rs) and filled again when that changes.
  title_ja     TEXT,
  title_en     TEXT,
  circle_ja    TEXT,
  circle_en    TEXT,
  dlsite_type  TEXT,
  work_type    TEXT,
  age_rating   TEXT CHECK (age_rating IN ('all', 'r15', 'r18')),
  release_date TEXT,
  voice_actors TEXT NOT NULL DEFAULT '[]',
  cover_url    TEXT,
  downloadable INTEGER,
  is_playwork  INTEGER,
  inservice    INTEGER,
  raw          TEXT                         -- DLsite's answer about this work: known product fields only
);

-- DLsite's own is_dlsiteplay_only_work, from raw_ja. Only a "false" means anything.
ALTER TABLE dlsite_works ADD COLUMN play_only_flag INTEGER;

-- Which version of our reading rules filled the columns read from raw answers.
CREATE TABLE derived (
  name    TEXT PRIMARY KEY,
  version INTEGER NOT NULL
);
