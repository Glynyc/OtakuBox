-- When a work was last read, as an imported file says (Phase 5d). Only adds; no existing row
-- changes. Pages read here have their own date in read_positions, but those name files, so an
-- export leaves them out and keeps only this date.
ALTER TABLE read_state ADD COLUMN last_read_at TEXT;
