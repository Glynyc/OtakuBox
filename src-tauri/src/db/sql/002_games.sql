-- OtakuBox schema v2 (Phase 3a): launching games and playtime. Only adds; no existing row changes.

-- How an install starts. No row: nothing chosen yet, so the suggestion and the defaults apply.
CREATE TABLE launch_configs (
  install_id      INTEGER PRIMARY KEY REFERENCES installs(id) ON DELETE CASCADE,
  runner          TEXT CHECK (runner IN ('native', 'umu', 'wine', 'custom')), -- NULL: by the file's type
  target          BLOB,                       -- the launch file, raw bytes like installs.path
  target_display  TEXT,
  args            TEXT NOT NULL DEFAULT '',
  custom_command  TEXT NOT NULL DEFAULT '',
  proton          TEXT,                       -- PROTONPATH; NULL: the default
  japanese_locale INTEGER                     -- NULL: on for Windows programs, off for native ones
);

-- Play sessions belong to a product code, not to a works row: playtime survives unlinking a
-- folder, and removing a work and adding it back.
CREATE TABLE sessions (
  id             INTEGER PRIMARY KEY,
  code           TEXT NOT NULL REFERENCES dlsite_works(code),
  install_id     INTEGER REFERENCES installs(id) ON DELETE SET NULL,
  started_at     TEXT NOT NULL,
  last_heartbeat TEXT NOT NULL,
  ended_at       TEXT,
  duration_s     INTEGER NOT NULL DEFAULT 0,
  -- cancelled: stopped while Proton or Wine was still preparing.
  status         TEXT NOT NULL CHECK (status IN ('running', 'ok', 'recovered', 'failed', 'cancelled')),
  marker         TEXT NOT NULL,              -- the OTAKUBOX_SESSION value its processes carry
  target_name    TEXT,                       -- the launch file's name: always counts as the game
  exit_code      INTEGER,
  error          TEXT,
  log_path       TEXT
);
CREATE INDEX sessions_code ON sessions(code, started_at);
CREATE INDEX sessions_running ON sessions(status) WHERE status = 'running';

ALTER TABLE works ADD COLUMN last_install_id INTEGER REFERENCES installs(id) ON DELETE SET NULL;
