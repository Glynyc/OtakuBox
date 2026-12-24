-- OtakuBox schema v7 (Phase 5a): DLsite's own IDs for circles, tags (genres) and voice actors,
-- so the Japanese and the English name of one are known to be the same. Only adds; no existing
-- row changes here. The columns are read from raw_ja and raw_en (dlsite/parse.rs) and filled
-- again when parse::NAMES_VERSION changes; a row without a raw answer keeps what it has.
ALTER TABLE dlsite_works ADD COLUMN circle_id TEXT;                          -- maker_id
-- JSON lists beside tags_ja, tags_en and voice_actors: one ID (or null) for each name. A list of
-- another length than its names means "not known".
ALTER TABLE dlsite_works ADD COLUMN tag_ids TEXT NOT NULL DEFAULT '[]';
ALTER TABLE dlsite_works ADD COLUMN tag_ids_en TEXT NOT NULL DEFAULT '[]';
ALTER TABLE dlsite_works ADD COLUMN voice_actor_ids TEXT NOT NULL DEFAULT '[]';
