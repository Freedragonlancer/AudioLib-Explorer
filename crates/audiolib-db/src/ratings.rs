// crates/audiolib-db/src/ratings.rs
//! Optional per-library annotations. Old snapshots are valid and have no ratings.
use super::*;
use audiolib_core::ratings::{Change, Kind, Rating, Ratings};

// Identifiers are fixed here. Never derive SQL identifiers from the supplied path or name.
fn tables(kind: Kind) -> (&'static str, &'static str, &'static str) {
    match kind {
        Kind::Folder => (
            "audiolib_folder_ratings",
            "audiolib_ai_folder_ratings",
            "folders",
        ),
        Kind::Album => (
            "audiolib_album_ratings",
            "audiolib_ai_album_ratings",
            "albums",
        ),
    }
}

fn definition(name: &str, parent: &str) -> String {
    format!(
        "CREATE TABLE {name} (
            id INTEGER PRIMARY KEY REFERENCES {parent}(id) ON DELETE CASCADE,
            tenths INTEGER NOT NULL CHECK(typeof(tenths)='integer' AND tenths BETWEEN 0 AND 100))"
    )
}

fn present(conn: &Connection, name: &str, ddl: &str) -> Result<bool> {
    let exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=? COLLATE NOCASE)",
            [name],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if exists && !schema::definition::matches_sql(conn, name, "table", name, ddl)? {
        return Err(Error::Validation(format!("Unknown ratings table: {name}")));
    }
    Ok(exists)
}

pub(super) fn read(conn: &Connection) -> Result<Ratings> {
    // Read both tables from one snapshot, including when a concurrent editor
    // replaces the only legacy value with a shared rating.
    let tx = conn.unchecked_transaction().map_err(db_error)?;
    let mut ratings = Ratings::default();
    for (kind, dest) in [
        (Kind::Folder, &mut ratings.folders),
        (Kind::Album, &mut ratings.albums),
    ] {
        // Old development snapshots had a separate fallback. Preserve the value
        // shown by the previous UI, including zero, even on read-only snapshots.
        let (primary, legacy, parent) = tables(kind);
        for name in [primary, legacy] {
            if !present(&tx, name, &definition(name, parent))? {
                continue;
            }
            let mut stmt = tx
                .prepare(&format!("SELECT id,tenths FROM {name}"))
                .map_err(db_error)?;
            let rows = stmt
                .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u8>(1)?)))
                .map_err(db_error)?;
            for row in rows {
                let (id, value) = row.map_err(db_error)?;
                if id <= 0 || value > 100 {
                    return Err(Error::Validation("Invalid stored rating".into()));
                }
                dest.entry(id).or_insert(value);
            }
        }
    }
    tx.commit().map_err(db_error)?;
    Ok(ratings)
}

pub(super) fn write(
    conn: &mut Connection,
    change: &Change,
    expected: Option<bool>,
) -> Result<bool> {
    change.validate()?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(db_error)?;
    let lookup = match change.kind {
        Kind::Folder => "SELECT folder_path FROM folders WHERE id=?",
        Kind::Album => "SELECT name FROM albums WHERE id=? AND album_key NOT LIKE 'retired:%'",
    };
    let identity: Option<String> = tx
        .query_row(lookup, [change.id], |r| r.get(0))
        .optional()
        .map_err(db_error)?;
    if identity.as_ref() != Some(&change.identity) {
        return Err(Error::Validation(
            "Rating target changed. Refresh the library.".into(),
        ));
    }
    let (name, legacy, parent) = tables(change.kind);
    let ddl = definition(name, parent);
    let exists = present(&tx, name, &ddl)?;
    let mut changed = match change.rating {
        Rating::Clear if !exists => false,
        Rating::Clear => {
            tx.execute(&format!("DELETE FROM {name} WHERE id=?"), [change.id])
                .map_err(db_error)?
                != 0
        }
        Rating::Set(score) => {
            if !exists {
                tx.execute_batch(&ddl).map_err(db_error)?;
            }
            tx.execute(
                &format!(
                    "INSERT INTO {name}(id,tenths) VALUES(?,?)
                ON CONFLICT(id) DO UPDATE SET tenths=excluded.tenths WHERE tenths<>excluded.tenths"
                ),
                params![change.id, score],
            )
            .map_err(db_error)?
                != 0
        }
    };
    // Retire the old fallback for this exact target atomically. In particular,
    // clearing a rating must never expose a previously shadowed value.
    if present(&tx, legacy, &definition(legacy, parent))? {
        changed |= tx
            .execute(&format!("DELETE FROM {legacy} WHERE id=?"), [change.id])
            .map_err(db_error)?
            != 0;
    }
    if expected.is_some_and(|remote| remote != changed) {
        return Err(Error::Validation("Rating cache diverged".into()));
    }
    tx.commit().map_err(db_error)?;
    Ok(changed)
}

impl SqliteProvider {
    /// Replay one acknowledged mutation only in an owned, revision-matched snapshot.
    pub fn apply_snapshot_rating(path: &Path, change: &Change, changed: bool) -> Result<()> {
        Self::with_snapshot_annotation(path, |conn| write(conn, change, Some(changed)).map(|_| ()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_ratings_keep_visible_values_and_cannot_resurface_after_clear() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE folders(id INTEGER PRIMARY KEY, folder_path TEXT);
             CREATE TABLE albums(id INTEGER PRIMARY KEY, name TEXT, album_key TEXT);
             INSERT INTO folders VALUES(1,'/rain'),(2,'/wind');
             INSERT INTO albums VALUES(1,'Rain','rain');",
        )
        .unwrap();
        for kind in [Kind::Folder, Kind::Album] {
            let (_, legacy, parent) = tables(kind);
            conn.execute_batch(&definition(legacy, parent)).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO audiolib_ai_folder_ratings VALUES(1,85),(2,77);
             INSERT INTO audiolib_ai_album_ratings VALUES(1,93);",
        )
        .unwrap();
        let (name, _, parent) = tables(Kind::Folder);
        conn.execute_batch(&definition(name, parent)).unwrap();
        conn.execute("INSERT INTO audiolib_folder_ratings VALUES(1,0)", [])
            .unwrap();
        let ratings = read(&conn).unwrap();
        assert_eq!(ratings.score(Kind::Folder, 1), Some(0.0));
        assert_eq!(ratings.score(Kind::Folder, 2), Some(7.7));
        assert_eq!(ratings.score(Kind::Album, 1), Some(9.3));
        let clear = Change {
            kind: Kind::Folder,
            id: 1,
            identity: "/rain".into(),
            rating: Rating::Clear,
        };
        assert!(write(&mut conn, &clear, Some(false)).is_err());
        assert_eq!(read(&conn).unwrap(), ratings);
        assert!(write(&mut conn, &clear, None).unwrap());
        assert!(!write(&mut conn, &clear, None).unwrap());
        let album = Change {
            kind: Kind::Album,
            id: 1,
            identity: "Rain".into(),
            rating: Rating::Set(62),
        };
        assert!(write(&mut conn, &album, None).unwrap());
        assert!(!write(&mut conn, &album, None).unwrap());
        let ratings = read(&conn).unwrap();
        assert_eq!(ratings.score(Kind::Folder, 1), None);
        assert_eq!(ratings.score(Kind::Folder, 2), Some(7.7));
        assert_eq!(ratings.score(Kind::Album, 1), Some(6.2));
    }
}
