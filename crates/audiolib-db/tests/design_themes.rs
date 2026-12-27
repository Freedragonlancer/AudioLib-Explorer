// crates/audiolib-db/tests/design_themes.rs
use audiolib_core::{DataProvider, MetadataPatch, SearchFilters, SearchRequest, design_theme::*};
use audiolib_db::SqliteProvider;
use std::sync::{Arc, atomic::AtomicBool};
const ID: &str = "321bb890-07ce-4031-8af6-43a5381a656f";

fn create(n: i64) -> (tempfile::TempDir, SqliteProvider) {
    let temp = tempfile::tempdir().unwrap();
    let db = SqliteProvider::open(&temp.path().join("design.db")).unwrap();
    let conn = rusqlite::Connection::open(db.database_path()).unwrap();
    audiolib_db::register_library_functions(&conn).unwrap();
    conn.execute("WITH RECURSIVE items(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM items WHERE i<?) INSERT INTO audio_files(id,file_path,path_key,filename,duration,favorite) SELECT i,i||'.wav',i||'.wav','effect'||i||'.wav',i,i=1 FROM items",[n]).unwrap();
    db.change_theme(&ThemeChange::Create {
        id: ID.into(),
        name: "场景一".into(),
    })
    .unwrap();
    (temp, db)
}
fn target() -> ThemeTarget {
    ThemeTarget {
        id: ID.into(),
        create_name: None,
    }
}
#[test]
fn built_in_list_keeps_its_identity_across_display_name_changes() {
    let (_root, db) = create(2);
    let check = || {
        let rows = db.design_themes(Some(1)).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, DEFAULT_THEME);
        assert_eq!(rows[0].name, "Default");
        assert!(rows[0].contains);
        assert_eq!(rows[1].id, ID);
        assert_eq!(
            db.favorite_labels(1).unwrap(),
            [(DEFAULT_THEME.into(), "Default".into())]
        );
    };
    check();
    assert!(
        db.change_theme(&ThemeChange::Rename {
            id: ID.into(),
            name: "  default  ".into()
        })
        .is_err()
    );
    let conn = rusqlite::Connection::open(db.database_path()).unwrap();
    conn.execute(
        "UPDATE design_themes SET name='默认收藏' WHERE id=?",
        [DEFAULT_THEME],
    )
    .unwrap();
    check();
}
#[test]
fn union_legacy_protection_rollback_and_orphan_transfer() {
    let (_root, db) = create(4);
    let add = |ids| {
        db.change_theme(&ThemeChange::Add {
            target: target(),
            ids,
        })
    };
    assert!(add(vec![2, 999]).is_err());
    assert!(!db.get_audio(2).unwrap().favorite);
    let report = add(vec![1, 2, 2, 3]).unwrap();
    assert_eq!((report.changed, report.skipped), (3, 1));
    assert_eq!(
        db.theme_members_in(ID, &[3, 4, 1, 3, 999]).unwrap(),
        [3, 1, 3]
    );
    assert_eq!(db.theme_members_in(DEFAULT_THEME, &[3, 2, 1]).unwrap(), [1]);
    assert!(db.theme_members_in(ID, &[]).unwrap().is_empty());
    assert!(db.theme_members_in("invalid", &[1]).is_err());
    assert_eq!(
        db.favorite_labels(1).unwrap(),
        [
            (DEFAULT_THEME.into(), "Default".into()),
            (ID.into(), "场景一".into())
        ]
    );
    assert_eq!(
        db.favorite_labels(2).unwrap(),
        [(ID.into(), "场景一".into())]
    );
    assert!(db.get_audio(2).unwrap().favorite);
    assert!(
        db.update_metadata(
            2,
            &MetadataPatch {
                favorite: Some(false),
                ..Default::default()
            }
        )
        .is_err()
    );
    db.change_theme(&ThemeChange::Remove {
        id: ID.into(),
        ids: vec![1, 2],
    })
    .unwrap();
    assert!(db.get_audio(1).unwrap().favorite);
    assert!(!db.get_audio(2).unwrap().favorite);
    assert!(db.favorite_labels(2).unwrap().is_empty());
    let req = SearchRequest {
        filters: SearchFilters {
            design_theme_id: Some(ID.into()),
            ..Default::default()
        },
        ..Default::default()
    };
    let result = db.search(&req).unwrap();
    assert_eq!(result.total_count, 1);
    assert_eq!(result.results[0].id, 3);
    db.change_theme(&ThemeChange::Delete { id: ID.into() })
        .unwrap();
    let rows = db.design_themes(Some(3)).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].count, 2);
    assert!(rows[0].contains);
    assert!(
        db.change_theme(&ThemeChange::Delete {
            id: DEFAULT_THEME.into()
        })
        .is_err()
    );
}
#[test]
fn all_results_stale_confirmation_cancellation_and_large_selection() {
    let (_root, db) = create(10002);
    let mut request = SearchRequest {
        limit: 200,
        offset: 200,
        ..Default::default()
    };
    let preview = |q: &SearchRequest| {
        db.preview_theme(&target(), q, Arc::new(AtomicBool::new(false)))
            .unwrap()
    };
    assert!(
        db.preview_theme(&target(), &request, Arc::new(AtomicBool::new(true)))
            .is_err()
    );
    for count in [0, 1, 200, 201, 7359, 10001] {
        request.filters.duration_max = Some(count as f64 + 0.1);
        assert_eq!(preview(&request).total, count);
    }
    let apply = |expected| {
        db.change_theme(&ThemeChange::AddSearch {
            target: target(),
            request: Box::new(request.clone()),
            expected,
        })
    };
    let previous = preview(&request);
    db.change_theme(&ThemeChange::Add {
        target: target(),
        ids: vec![3],
    })
    .unwrap();
    assert!(apply(previous).is_err());
    let report = apply(preview(&request)).unwrap();
    assert_eq!((report.changed, report.skipped), (10000, 1));
    assert_eq!(apply(preview(&request)).unwrap().changed, 0);
    assert!(!db.get_audio(10002).unwrap().favorite);
    let reader = SqliteProvider::open_read_only(db.database_path()).unwrap();
    assert_eq!(reader.design_themes(None).unwrap()[1].count, 10001);
}

#[test]
fn old_stars_migrate_once_and_restore_with_themes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("old.db");
    let old = rusqlite::Connection::open(&path).unwrap();
    audiolib_db::register_library_functions(&old).unwrap();
    old.execute_batch(include_str!("fixtures/schema-v5.sql"))
        .unwrap();
    old.execute("INSERT INTO audio_files(id,file_path,filename,favorite,user_notes) VALUES(1,'a.wav','a.wav',1,'kept')",[]).unwrap();
    drop(old);
    let db = SqliteProvider::open_existing(&path).unwrap();
    assert_eq!(db.design_themes(Some(1)).unwrap()[0].count, 1);
    db.change_theme(&ThemeChange::Add {
        target: ThemeTarget {
            id: ID.to_owned(),
            create_name: Some("Test".into()),
        },
        ids: vec![1],
    })
    .unwrap();
    let backup = temp.path().join("backup.db");
    db.backup_library(&backup).unwrap();
    db.change_theme(&ThemeChange::Delete { id: ID.to_owned() })
        .unwrap();
    db.restore_library(&backup).unwrap();
    drop(db);
    let db = SqliteProvider::open_existing(&path).unwrap();
    let rows = db.design_themes(Some(1)).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.contains && row.count == 1));
    assert_eq!(db.get_audio(1).unwrap().notes, "kept");
}
