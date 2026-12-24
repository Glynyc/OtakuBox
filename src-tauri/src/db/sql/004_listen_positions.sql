-- OtakuBox schema v4: a stopped position for each version of a work, apart from the chosen
-- version. Before, one row held both, so an old position in one version undid the choice of
-- another. Only adds; no existing row changes.

-- A row means there's something to resume. From here on, listen_state only holds the chosen
-- version; its track and position_ms are no longer read or written.
CREATE TABLE listen_positions (
  code        TEXT NOT NULL REFERENCES dlsite_works(code),
  version     BLOB NOT NULL,              -- media/tracks.rs, raw bytes
  track       BLOB NOT NULL,              -- relative to the install, raw bytes
  position_ms INTEGER NOT NULL DEFAULT 0,
  updated_at  TEXT NOT NULL,
  PRIMARY KEY (code, version)
);

-- An old position belongs to the version its track is in, which needn't be the chosen one: the
-- track's folder, plus the format if the folder is split (then the chosen version says which).
WITH RECURSIVE
  cut(code, track, n) AS (
    SELECT code, track, length(track) FROM listen_state WHERE track IS NOT NULL
    UNION ALL
    SELECT code, track, n - 1 FROM cut WHERE n > 0 AND substr(track, n, 1) <> x'2F'
  ),
  folder(code, dir) AS (SELECT code, substr(track, 1, max(min(n) - 1, 0)) FROM cut GROUP BY code)
INSERT INTO listen_positions (code, version, track, position_ms, updated_at)
SELECT s.code,
       CASE WHEN substr(s.version, 1, length(f.dir)) = f.dir AND substr(s.version, length(f.dir) + 1, 1) = x'00'
            THEN s.version ELSE f.dir END,
       s.track, s.position_ms, s.updated_at
FROM listen_state s JOIN folder f ON f.code = s.code;
