use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};

use crate::error::AppResult;

/// Append-only. Never edit a migration that has shipped; add a new one.
const STEPS: &[M] = &[
    M::up(include_str!("sql/001_initial.sql")),
    M::up(include_str!("sql/002_games.sql")),
    M::up(include_str!("sql/003_audio.sql")),
    M::up(include_str!("sql/004_listen_positions.sql")),
    M::up(include_str!("sql/005_reader.sql")),
    M::up(include_str!("sql/006_purchases.sql")),
    M::up(include_str!("sql/007_name_ids.sql")),
    M::up(include_str!("sql/008_collections.sql")),
    M::up(include_str!("sql/009_last_read.sql")),
];

pub const MIGRATIONS: Migrations = Migrations::from_slice(STEPS);

/// Schema version this build understands (rusqlite_migration stores it in `user_version`).
pub const LATEST: u32 = STEPS.len() as u32;

pub fn user_version(conn: &Connection) -> AppResult<u32> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_are_valid() {
        MIGRATIONS.validate().unwrap();
    }
}
