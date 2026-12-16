// crates/audiolib-db/src/timbre/tests.rs
use super::*;
use crate::{ScanCancellation, ScanOptions, ScanService};
use audiolib_core::{
    MetadataPatch,
    timbre::{Event, Feature, Options, Query, Reference},
};
use std::fs;
fn sample(path: &Path, tones: &[f32]) {
    let mut payload = vec![];
    for hz in tones {
        for i in 0..24000 {
            let sample = if (3000..12000).contains(&i) {
                (13000. * (i as f32 * std::f32::consts::TAU * hz / 16000.).sin()) as i16
            } else {
                0
            };
            payload.extend(sample.to_le_bytes());
        }
    }
    let mut b = b"RIFF".to_vec();
    b.extend((36 + payload.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    b.extend(16000u32.to_le_bytes());
    b.extend(32000u32.to_le_bytes());
    b.extend(b"\x02\0\x10\0data");
    b.extend((payload.len() as u32).to_le_bytes());
    b.extend(payload);
    fs::write(path, b).unwrap();
}
fn fixture() -> (tempfile::TempDir, Arc<SqliteProvider>) {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("clips");
    fs::create_dir(&p).unwrap();
    sample(&p.join("01.wav"), &[440.]);
    sample(&p.join("02.wav"), &[440., 444., 440., 1950.]);
    sample(&p.join("03.wav"), &[920.]);
    let db = Arc::new(SqliteProvider::open(&dir.path().join("library.db")).unwrap());
    ScanService::new(db.clone())
        .scan(
            &p,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    (dir, db)
}
fn open(s: &Source) -> Result<File> {
    local_file(s, &[])
}
fn query(db: &SqliteProvider) -> Query {
    let s = db
        .timbre_sources(None)
        .unwrap()
        .into_iter()
        .find(|s| s.path.ends_with("01.wav"))
        .unwrap();
    let mut q = Query::new(Options::default());
    q.refs.push(Reference {
        id: s.id,
        stamp: stamp(&s),
        range: Range::default(),
    });
    q
}
#[test]
fn incremental_reuse_rerank_identity_and_removal() {
    let (dir, db) = fixture();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    let p = index.build(&*db, open, &cancel).unwrap();
    assert_eq!(
        (p.updated, p.indexed, p.events, p.representatives),
        (3, 3, 6, 4)
    );
    let mut q = query(&db);
    let hits = index.search(&*db, &q, open, &cancel).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!((hits[0].matches.len(), hits[0].representatives), (4, 2));
    assert!(hits[0].matches[0].score > 0.98);
    let file = resolve(&*db, &hits[0]).unwrap();
    assert_eq!(file.filename, "02.wav");
    q.options.strict_pitch = true;
    let pitch = index.search(&*db, &q, open, &cancel).unwrap();
    assert_eq!(pitch.len(), 1);
    assert_eq!(pitch[0].matches.len(), 3);
    q.options.strict_pitch = false;
    q.options.group_files = false;
    let flat = index.search(&*db, &q, open, &cancel).unwrap();
    assert_eq!(flat.len(), 5);
    assert!(flat.iter().all(|h| h.matches.len() == 1));
    db.update_metadata(
        file.id,
        &MetadataPatch {
            notes: Some("keep".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let again = index
        .build(&*db, |_| panic!("unexpected second decode"), &cancel)
        .unwrap();
    assert_eq!(again.updated, 0);
    sample(&dir.path().join("clips/03.wav"), &[200., 310.]);
    assert!(
        index
            .search(&*db, &q, open, &cancel)
            .unwrap()
            .iter()
            .all(|h| h.id == file.id)
    );
    ScanService::new(db.clone())
        .scan(
            &dir.path().join("clips"),
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let rebuilt = index.build(&*db, open, &cancel).unwrap();
    assert_eq!((rebuilt.updated, rebuilt.events), (1, 7));
    assert_eq!(db.get_audio(file.id).unwrap().notes, "keep");
    db.delete_audio(file.id).unwrap();
    let removed = index.build(&*db, open, &cancel).unwrap();
    assert_eq!((removed.indexed, removed.events), (2, 3));
    assert!(Path::new(&file.file_path).exists());
    q.refs[0].stamp = "0".repeat(64);
    assert!(index.search(&*db, &q, open, &cancel).is_err());
    cancel.store(true, Ordering::Release);
    assert!(matches!(
        index.build(&*db, open, &cancel),
        Err(Error::Cancelled)
    ));
}
#[test]
fn local_and_server_automatic_migrations_preserve_library_and_fail_closed() {
    let (_dir, db) = fixture();
    let path = db.database_path().to_owned();
    let identity = db.album_namespace();
    let id = query(&db).refs[0].id;
    db.update_metadata(
        id,
        &MetadataPatch {
            favorite: Some(true),
            notes: Some("persist".into()),
            ..Default::default()
        },
    )
    .unwrap();
    drop(db);
    let cancel = AtomicBool::new(false);
    for server in [None, Some("test-server")] {
        let provider = if server.is_some() {
            SqliteProvider::open_server_existing(&path, &cancel, |_| {})
                .unwrap()
                .upgrade_server_on_startup(&cancel, |_| {})
                .unwrap()
        } else {
            SqliteProvider::open_existing(&path).unwrap()
        };
        assert_eq!(provider.album_namespace(), identity);
        assert!(provider.migrate_timbre(server).unwrap().is_none());
        let index = provider.timbre(server).unwrap();
        let p = index.build(&provider, open, &cancel).unwrap();
        assert_eq!(p.events, 6);
        let side = index.path.clone();
        let owner = index.owner.clone();
        drop(index);
        drop(provider);
        let reopen = || {
            if server.is_some() {
                SqliteProvider::open_server_existing(&path, &cancel, |_| {}).unwrap()
            } else {
                SqliteProvider::open_existing(&path).unwrap()
            }
        };
        {
            let c = Connection::open(&side).unwrap();
            // Convert only the synthetic, owned cache to the prior all-representative format.
            c.execute_batch(
                "ALTER TABLE sounds DROP COLUMN tails;
                ALTER TABLE timbre_meta DROP COLUMN enabled;
                ALTER TABLE timbre_meta DROP COLUMN files;
                ALTER TABLE timbre_meta DROP COLUMN head_bytes;
                ALTER TABLE timbre_meta DROP COLUMN tail_bytes;
                PRAGMA user_version=1;",
            )
            .unwrap();
        }
        let db = reopen();
        let upgraded = db.migrate_timbre(server).unwrap().unwrap();
        let p = upgraded.control(Action::Status).unwrap();
        assert_eq!((p.indexed, p.events, p.representatives), (0, 0, 0));
        assert!(upgraded.enabled().unwrap());
        assert_eq!(upgraded.build(&db, open, &cancel).unwrap().events, 6);
        assert_eq!(
            upgraded
                .search(&db, &query(&db), open, &cancel)
                .unwrap()
                .len(),
            2
        );
        drop(upgraded);
        drop(db);
        let update = |sql: &str| Connection::open(&side).unwrap().execute_batch(sql).unwrap();
        update(
            "ALTER TABLE timbre_meta DROP COLUMN enabled;
            ALTER TABLE timbre_meta DROP COLUMN files;
            ALTER TABLE timbre_meta DROP COLUMN head_bytes;
            ALTER TABLE timbre_meta DROP COLUMN tail_bytes;
            PRAGMA user_version=2;",
        );
        let db = reopen();
        let retained = db.migrate_timbre(server).unwrap().unwrap();
        let p = retained.control(Action::Status).unwrap();
        assert_eq!((p.indexed, p.events, p.representatives), (3, 6, 4));
        assert_eq!(
            retained
                .build(&db, |_| panic!("must reuse v2 data"), &cancel)
                .unwrap()
                .updated,
            0
        );
        drop(retained);
        drop(db);
        // Simulate the former 304-D row lengths. Do not apply the new byte-stride
        // validation until after stale data is invalidated.
        update("UPDATE timbre_meta SET feature=3,head_bytes=1344,tail_bytes=368");
        let db = reopen();
        let old = db.migrate_timbre(server).unwrap().unwrap();
        assert_eq!(old.control(Action::Status).unwrap().indexed, 0);
        assert!(old.enabled().unwrap());
        old.build(&db, open, &cancel).unwrap();
        drop(old);
        drop(db);
        update("PRAGMA user_version=500;");
        assert!(matches!(
            reopen().migrate_timbre(server),
            Err(Error::NewerDatabase { .. })
        ));
        let c = Connection::open(&side).unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM sounds", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
        c.pragma_update(None, "user_version", 3).unwrap();
        c.execute("UPDATE timbre_meta SET owner='foreign'", [])
            .unwrap();
        assert!(reopen().migrate_timbre(server).is_err());
        c.execute("UPDATE timbre_meta SET owner=?1", [owner])
            .unwrap();
        c.execute_batch(
            "CREATE TRIGGER foreign_trigger AFTER DELETE ON sounds BEGIN SELECT 1; END;",
        )
        .unwrap();
        assert!(reopen().migrate_timbre(server).is_err());
        let reader = SqliteProvider::open_read_only(&path).unwrap();
        assert_eq!(reader.get_audio(id).unwrap().notes, "persist");
        assert!(reader.get_audio(id).unwrap().favorite);
        let schema = Connection::open(&path)
            .unwrap()
            .pragma_query_value(None, "user_version", |r| r.get::<_, i32>(0))
            .unwrap();
        assert_eq!(schema, if server.is_some() { 9 } else { 8 });
    }
    assert!(SqliteProvider::open_existing(&path).is_err());
}
#[test]
fn codec_preserves_variants_and_rejects_corruption() {
    let sample = |i: u64| Event {
        range: Range {
            start: i * 16000,
            end: (i + 1) * 16000,
        },
        feature: Feature {
            duration_ms: 1000,
            peak_hz: 440,
            tone: [0xf0; 8],
            values: (0..timbre::DIMS as u64)
                .map(|k| if k == 0 { 255 } else { (k % 150 + i) as u8 })
                .collect(),
        },
    };
    let events: Vec<_> = (0..12).map(sample).collect();
    let mut bytes = codec::encode(&events, &AtomicBool::new(false)).unwrap();
    assert_eq!(bytes.heads.len(), codec::FULL);
    let result = codec::decode(&bytes.heads, &bytes.tails, 192000).unwrap();
    for item in result {
        let orig = &events[item.ordinal as usize - 1];
        assert_eq!(item.event.range, orig.range);
        assert!(
            item.event
                .feature
                .values
                .iter()
                .zip(&orig.feature.values)
                .all(|(&a, &b)| a.abs_diff(b) <= 1)
        );
    }
    *bytes.tails.last_mut().unwrap() = 255;
    assert!(codec::decode(&bytes.heads, &bytes.tails, 192000).is_err());
    assert!(codec::decode(&bytes.heads[..11], &[], 192000).is_err());
}
#[test]
fn cancelling_paused_build_releases_cross_process_lease() {
    let (_dir, db) = fixture();
    let second = SqliteProvider::open_existing(db.database_path()).unwrap();
    let index = db.timbre(None).unwrap();
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let (started, entered) = std::sync::mpsc::channel();
    index
        .start(db.clone(), move |s| {
            let _ = started.send(());
            let _ = rx.recv_timeout(Duration::from_secs(4));
            open(s)
        })
        .unwrap();
    entered.recv_timeout(Duration::from_secs(4)).unwrap();
    assert!(matches!(
        second
            .timbre(None)
            .unwrap()
            .build(&second, open, &AtomicBool::new(false)),
        Err(Error::Busy(_))
    ));
    assert!(index.control(Action::Pause).unwrap().paused);
    tx.send(()).unwrap();
    assert!(!index.control(Action::Resume).unwrap().paused);
    index.control(Action::Cancel).unwrap();
    drop(tx);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while index.control(Action::Status).unwrap().running {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(index.control(Action::Status).unwrap().cancelled);
    assert_eq!(
        index
            .build(&*db, open, &AtomicBool::new(false))
            .unwrap()
            .events,
        6
    );
}

#[test]
fn scan_during_build_rechecks_changed_sources_once() {
    let (dir, db) = fixture();
    let index = db.timbre(None).unwrap();
    let (start, started) = std::sync::mpsc::channel::<()>();
    let (resume, wait) = std::sync::mpsc::channel::<()>();
    let first = db.timbre_sources(None).unwrap()[0].clone();
    index
        .start(db.clone(), {
            let count = std::sync::atomic::AtomicUsize::new(0);
            move |s| {
                if count.fetch_add(1, Ordering::AcqRel) == 1 {
                    start.send(()).unwrap();
                    wait.recv_timeout(Duration::from_secs(10)).unwrap();
                }
                open(s)
            }
        })
        .unwrap();
    started.recv_timeout(Duration::from_secs(10)).unwrap();
    sample(Path::new(&first.path), &[200., 310., 400., 500., 700.]);
    ScanService::new(db.clone())
        .scan(
            &dir.path().join("clips"),
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    for _ in 0..2 {
        index.follow_scan(db.clone(), open).unwrap();
    }
    resume.send(()).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let p = index.control(Action::Status).unwrap();
        if !p.running {
            assert_eq!((p.checked, p.indexed, p.updated, p.failed), (6, 3, 4, 0));
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn transpose_applies_to_candidate_and_exploration_is_bounded() {
    let (dir, db) = fixture();
    let sounds = dir.path().join("clips");
    for (name, hz) in [
        ("hi", 880.),
        ("lo", 220.),
        ("alt", 523.25),
        ("middle", 660.),
        ("other", 310.),
    ] {
        sample(&sounds.join(format!("{name}.wav")), &[hz]);
    }
    ScanService::new(db.clone())
        .scan(
            &sounds,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    index.build(&*db, open, &cancel).unwrap();
    let mut q = query(&db);
    q.options.strict_pitch = true;
    let before = index.search(&*db, &q, open, &cancel).unwrap();
    assert!(
        before
            .iter()
            .flat_map(|h| &h.matches)
            .all(|m| m.semitones == 0)
    );
    q.options.transpose = true;
    q.options.mode = timbre::Mode::Custom;
    q.options.weights = timbre::Weights {
        overall: 0,
        timbre: 0,
        movement: 0,
        envelope: 0,
        pitch: 100,
    };
    let shifted = index.search(&*db, &q, open, &cancel).unwrap();
    for (name, want) in [
        ("hi.wav", -12),
        ("lo.wav", 12),
        ("alt.wav", -3),
        ("middle.wav", -7),
    ] {
        let hit = shifted
            .iter()
            .find(|h| db.get_audio(h.id).unwrap().filename == name)
            .unwrap();
        assert_eq!(hit.matches[0].semitones, want);
    }
    q.options.weights.pitch = 0;
    assert!(q.validate().is_err());
    q.options.weights.pitch = 101;
    assert!(q.validate().is_err());
    q.options = Options {
        explore: true,
        limit: 3,
        ..Default::default()
    };
    let next = index.search(&*db, &q, open, &cancel).unwrap();
    q.options.explore = false;
    let first = index.search(&*db, &q, open, &cancel).unwrap();
    assert_eq!(next.len(), 3);
    assert!(
        next.iter()
            .all(|h| h.id != q.refs[0].id && !first.iter().any(|item| item.id == h.id))
    );
    assert_eq!(index.build(&*db, open, &cancel).unwrap().updated, 0);
}

#[test]
fn style_leases_resume_and_reject_stale_files() {
    use audiolib_core::style::{MODEL, MapRequest, Search, Seed, Submit, Vector};
    let (dir, db) = fixture();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    index.build(&*db, open, &cancel).unwrap();
    let claim = || index.style_claim(&*db, 0, open, &cancel).unwrap();
    let batch = claim();
    assert_eq!((batch.spectra.len(), batch.skipped), (4, 0));
    assert!(claim().done);
    let mut job = Submit {
        model: MODEL.into(),
        token: batch.token,
        vectors: vec![],
    };
    let submit = |job: &Submit| index.style_submit(&*db, job, open);
    submit(&job).unwrap();
    assert_eq!(index.style_status().unwrap().leased, 0);
    let batch = claim();
    let mut v = vec![0; 128];
    v[1] = 127;
    v[3] = -17;
    let vector = Vector(v);
    job.vectors = vec![vector.clone(); 4];
    assert!(submit(&job).is_err());
    job.token = batch.token;
    index
        .style_connection()
        .unwrap()
        .execute(
            "UPDATE embeddings SET expires=1 WHERE token=?1",
            [&job.token],
        )
        .unwrap();
    assert_eq!(index.style_status().unwrap().leased, 0);
    assert!(submit(&job).is_err());
    let recovered = claim();
    assert_eq!(recovered.spectra.len(), 4);
    assert_ne!(recovered.token, job.token);
    assert!(submit(&job).is_err());
    job.token = recovered.token;
    job.vectors[1].0[3] = -128;
    assert!(submit(&job).is_err());
    assert_eq!(index.style_status().unwrap().indexed, 0);
    job.vectors[1] = vector.clone();
    assert_eq!(submit(&job).unwrap(), 4);
    assert!(submit(&job).is_err());
    assert!(claim().done);
    let refs = query(&db).refs;
    assert!(
        matches!(index.style_seed(&*db,&refs[0],open,&cancel).unwrap(),Seed::Indexed(v) if v==vec![vector.clone()])
    );
    let mut search = Search {
        model: MODEL.into(),
        vectors: vec![vector],
        exclude: refs,
        limit: 16,
        explore: false,
        group_files: false,
    };
    let hits = index.style_search(&*db, &search, open, &cancel).unwrap();
    assert_eq!(hits.len(), 5);
    let mut req = MapRequest {
        model: Some(MODEL.into()),
        points: hits
            .iter()
            .map(|h| Reference {
                id: h.id,
                stamp: h.stamp.clone(),
                range: h.matches[0].range,
            })
            .collect(),
    };
    assert_eq!(
        index
            .timbre_map(&*db, &req, open, &cancel)
            .unwrap()
            .nodes
            .len(),
        5
    );
    req.points[0].range.end += 1;
    assert!(index.timbre_map(&*db, &req, open, &cancel).is_err());
    search.group_files = true;
    search.explore = true;
    assert_eq!(
        index
            .style_search(&*db, &search, open, &cancel)
            .unwrap()
            .len(),
        1
    );
    search.explore = false;
    assert!(
        index
            .style_search(&*db, &search, open, &true.into())
            .is_err()
    );
    sample(&dir.path().join("clips/02.wav"), &[777.]);
    assert_eq!(
        index
            .style_search(&*db, &search, open, &cancel)
            .unwrap()
            .len(),
        1
    );
    ScanService::new(db.clone())
        .scan(
            &dir.path().join("clips"),
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    index.build(&*db, open, &cancel).unwrap();
    let coverage = index.style_status().unwrap();
    assert_eq!((coverage.indexed, coverage.total), (2, 3));
    let missing = claim();
    assert_eq!(missing.spectra.len(), 1);
    job.token = missing.token;
    job.vectors.truncate(1);
    sample(&dir.path().join("clips/02.wav"), &[777., 999.]);
    assert!(submit(&job).is_err());
    assert_eq!(index.style_status().unwrap().indexed, 2);
}

#[test]
fn style_batch_continues_inside_one_file() {
    use audiolib_core::style::{BATCH, MODEL, Submit, Vector};
    let (dir, db) = fixture();
    let root = dir.path().join("clips");
    let tones: Vec<_> = (0..50).map(|i| 100. * 1.088f32.powi(i)).collect();
    sample(&root.join("04.wav"), &tones);
    ScanService::new(db.clone())
        .scan(
            &root,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    index.build(&*db, open, &cancel).unwrap();
    let total = index.style_status().unwrap().total;
    assert!(total > 12);
    let mut after = 0;
    let mut count = 0;
    loop {
        let batch = index.style_claim(&*db, after, open, &cancel).unwrap();
        if batch.done {
            break;
        }
        assert!(batch.spectra.len() <= BATCH && batch.skipped == 0);
        after = batch.next;
        let job = Submit {
            model: MODEL.into(),
            token: batch.token,
            vectors: vec![Vector(vec![127; 128]); batch.spectra.len()],
        };
        count += index.style_submit(&*db, &job, open).unwrap() as u64;
        assert!(count <= total);
    }
    assert_eq!(count, total);
    assert_eq!(index.style_status().unwrap().indexed, total);
}
