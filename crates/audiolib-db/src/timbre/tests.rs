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
    let before = db.timbre_inventory(None, &[]).unwrap();
    assert!(before.storage.dsp_memory > 0 && before.storage.dsp_disk > 0);
    assert_eq!(index.release_memory().unwrap().dsp_memory, 0);
    assert_eq!(
        db.timbre_inventory(None, &[]).unwrap().coverage,
        before.coverage
    );
    assert_eq!(
        index.search(&*db, &q, open, &cancel).unwrap()[0].id,
        hits[0].id
    );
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
    assert_eq!(db.timbre_coverage(None, &[]).unwrap().files, 2);
    let rebuilt = index.build(&*db, open, &cancel).unwrap();
    assert_eq!((rebuilt.updated, rebuilt.events), (1, 7));
    assert_eq!(db.timbre_coverage(None, &[]).unwrap().files, 3);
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
        let before = std::fs::read(&side).unwrap();
        assert!(
            matches!(db.inspect_timbre(server),Err(Error::Validation(ref message)) if message.starts_with("INDEX_UPGRADE_REQUIRED"))
        );
        assert!(db.timbre_inventory(server, &[]).is_err());
        assert!(db.existing_timbre(server).is_err());
        assert_eq!(std::fs::read(&side).unwrap(), before);
        let upgraded = db.migrate_timbre(server).unwrap().unwrap();
        let p = upgraded.control(Action::Status).unwrap();
        assert_eq!((p.indexed, p.events, p.representatives), (0, 0, 0));
        assert!(!upgraded.enabled().unwrap());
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
        assert!(!old.enabled().unwrap());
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
    let paused = index.control(Action::Pause).unwrap();
    assert!(paused.paused);
    tx.send(()).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    let held = index.control(Action::Status).unwrap();
    assert_eq!(held.elapsed_ms, paused.elapsed_ms);
    assert_eq!(held.checked, paused.checked);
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
    // The first publication now contains 16 files. Change a committed source,
    // never race an in-flight read just because another worker has started.
    let clips = dir.path().join("clips");
    for n in 4..=17 {
        sample(&clips.join(format!("{n:02}.wav")), &[500.]);
    }
    ScanService::new(db.clone())
        .scan(
            &clips,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let index = db.timbre(None).unwrap();
    let (start, started) = std::sync::mpsc::channel::<()>();
    let (resume, wait) = std::sync::mpsc::channel::<()>();
    let wait = Mutex::new(wait);
    let first = db.timbre_sources(None).unwrap()[0].clone();
    index
        .start_scoped(db.clone(), vec![], Scope::default(), {
            let last = db.timbre_sources(None).unwrap().last().unwrap().id;
            move |s| {
                if s.id == last {
                    start.send(()).unwrap();
                    wait.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_secs(10))
                        .unwrap();
                }
                open(s)
            }
        })
        .unwrap();
    started.recv_timeout(Duration::from_secs(10)).unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while index.control(Action::Status).unwrap().checked < 16 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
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
            assert_eq!((p.checked, p.indexed, p.updated, p.failed), (34, 17, 18, 0));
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
fn style_generations_preserve_the_other_sidecar_and_reject_foreign_vectors() {
    use audiolib_core::style::{self as api, Submit, Vector};
    let (_dir, db) = fixture();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    index.build(&*db, open, &cancel).unwrap();
    let (other, ext) = if api::legacy() {
        (api::MODEL, "style128-cc0-v1.db")
    } else {
        (api::LEGACY_MODEL, "style128.db")
    };
    let sibling = index.path.with_extension(ext);
    fs::write(&sibling, b"untouched").unwrap();
    assert_eq!(index.style_status().unwrap().indexed, 0);
    let batch = index.style_claim(&*db, 0, open, &cancel).unwrap();
    let mut job = Submit {
        model: other.into(),
        token: batch.token,
        vectors: vec![Vector(vec![127; 128]); batch.spectra.len()],
    };
    assert!(index.style_submit(&*db, &job, open).is_err());
    assert_eq!(index.style_status().unwrap().indexed, 0);
    job.model = api::active_model().into();
    assert_eq!(
        index.style_submit(&*db, &job, open).unwrap(),
        batch.spectra.len()
    );
    assert_eq!(fs::read(sibling).unwrap(), b"untouched");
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
    // A strong Style score cannot restore a candidate when pitch evidence is required
    // but the prompt has no stable peak.
    let mut feature = audiolib_audio::timbre::analyze(
        open(&db.timbre_sources(None).unwrap()[0]).unwrap(),
        Range::default(),
        500,
        &cancel,
    )
    .unwrap()
    .events
    .remove(0)
    .feature;
    feature.peak_hz = 0;
    let mut hybrid = audiolib_core::similarity::Request {
        query: Query::new(Options::default()),
        style: Some(audiolib_core::style::Search {
            exclude: vec![],
            ..search.clone()
        }),
        hints: Default::default(),
    };
    hybrid.query.features.push(feature);
    assert!(
        index
            .assist(&*db, &hybrid, open, &cancel)
            .unwrap()
            .style_count
            > 0
    );
    for mode in [timbre::Mode::Pitch, timbre::Mode::Custom] {
        hybrid.query.options.mode = mode;
        hybrid.query.options.weights = timbre::Weights {
            overall: 0,
            timbre: 0,
            movement: 0,
            envelope: 0,
            pitch: 100,
        };
        assert!(
            index
                .assist(&*db, &hybrid, open, &cancel)
                .unwrap()
                .results
                .is_empty()
        );
    }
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
    let external = Search {
        exclude: vec![],
        ..search.clone()
    };
    let unavailable = db
        .timbre_sources(None)
        .unwrap()
        .iter()
        .map(|s| s.id)
        .min()
        .unwrap();
    let remaining = index
        .style_search(
            &*db,
            &external,
            |s| {
                if s.id == unavailable {
                    Err(Error::Validation("offline".into()))
                } else {
                    open(s)
                }
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(remaining.len(), 1);
    assert_ne!(remaining[0].id, unavailable);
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
    let mut split_seen = false;
    let mut after = 0;
    let mut count = 0;
    loop {
        let batch = index.style_claim(&*db, after, open, &cancel).unwrap();
        if batch.done {
            break;
        }
        assert!(batch.spectra.len() <= BATCH && batch.skipped == 0);
        let partial:bool=index.style_connection().unwrap().query_row("SELECT EXISTS (SELECT 1 FROM embeddings WHERE token=?1 AND length(data)+quota*128<expected*128)",[&batch.token],|r|r.get(0)).unwrap();
        assert_eq!(batch.prefetch, !partial);
        split_seen |= partial;
        after = batch.next;
        let job = Submit {
            model: MODEL.into(),
            token: batch.token,
            vectors: vec![Vector(vec![127; 128]); batch.spectra.len()],
        };
        count += index.style_submit(&*db, &job, open).unwrap() as u64;
        assert!(count <= total);
    }
    assert!(split_seen);
    assert_eq!(count, total);
    assert_eq!(index.style_status().unwrap().indexed, total);
}

#[test]
fn coverage_ignores_indexed_files_without_representatives() {
    let (dir, db) = fixture();
    let root = dir.path().join("silent");
    fs::create_dir(&root).unwrap();
    sample(&root.join("zero.wav"), &[0.]);
    ScanService::new(db.clone())
        .scan(&root, &Default::default(), &Default::default(), |_| {})
        .unwrap();
    let progress = db
        .timbre(None)
        .unwrap()
        .build(&*db, open, &false.into())
        .unwrap();
    assert_eq!(progress.indexed, 4);
    assert_eq!(
        db.timbre_coverage(None, &[root]).unwrap(),
        Default::default()
    );
    let active = db.timbre_coverage(None, &[]).unwrap();
    assert_eq!((active.files, active.root_folders), (3, 1));
}

#[test]
fn combined_folder_and_album_exclude_unselected_files_in_both_channels() {
    let (dir, db) = fixture();
    let root = dir.path().join("clips");
    for name in ["wood", "water", "outside"] {
        fs::create_dir(root.join(name)).unwrap();
        sample(&root.join(name).join(format!("{name}.wav")), &[310.]);
    }
    ScanService::new(db.clone())
        .scan(
            &root,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let files = db.timbre_sources(None).unwrap();
    let album = |name: &str| {
        let id = files.iter().find(|s| s.path.ends_with(name)).unwrap().id;
        Scope {
            album_id: Some(db.get_audio(id).unwrap().album_id.unwrap()),
            folder_id: None,
        }
    };
    let wood = Scope {
        folder_id: Some(
            db.find_folder_by_path(&root.join("wood"))
                .unwrap()
                .unwrap()
                .id,
        ),
        album_id: None,
    };
    let index = db.timbre(None).unwrap();
    let choices = vec![wood, album("wood.wav"), album("water.wav")];
    for expected in [2, 0] {
        let p = index
            .start_scopes(db.clone(), vec![root.clone()], choices.clone(), open)
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while index.control(Action::Status).unwrap().running {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        }
        let done = index.control(Action::Status).unwrap();
        assert_eq!(p.job, done.job);
        assert_eq!(
            (
                done.scope_count,
                done.total,
                done.checked,
                done.updated,
                done.indexed
            ),
            (3, 2, 2, expected, 2)
        );
        let job = done.job.as_deref().unwrap();
        assert_eq!(index.style_status_in(Some(job)).unwrap().total, 2);
    }
}

#[test]
fn selected_folder_limits_both_channels_without_purging_sibling() {
    let (dir, db) = fixture();
    let cancel = AtomicBool::new(false);
    let index = db.timbre(None).unwrap();
    index.build(&*db, open, &cancel).unwrap();
    let root = dir.path().join("clips");
    let target = root.join("set");
    let sibling = root.join("set2");
    fs::create_dir_all(target.join("child")).unwrap();
    fs::create_dir_all(&sibling).unwrap();
    sample(&target.join("first.wav"), &[320.]);
    sample(&target.join("child/second.wav"), &[550.]);
    sample(&sibling.join("not-in-scope.wav"), &[520.]);
    ScanService::new(db.clone())
        .scan(
            &root,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let id = db.find_folder_by_path(&target).unwrap().unwrap().id;
    assert_eq!(
        db.timbre_plan(std::slice::from_ref(&target), Scope::default(), &cancel)
            .unwrap()
            .len(),
        2
    );
    assert!(
        db.timbre_plan(
            &[sibling],
            Scope {
                folder_id: Some(id),
                album_id: None
            },
            &cancel
        )
        .unwrap()
        .is_empty()
    );
    let start = index
        .start_in(db.clone(), vec![root], Some(id), move |s| {
            assert!(Path::new(&s.path).starts_with(&target));
            open(s)
        })
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let done = loop {
        let p = index.control(Action::Status).unwrap();
        if !p.running {
            break p;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(done.job, start.job);
    assert_eq!(
        (done.total, done.checked, done.updated, done.indexed),
        (2, 2, 2, 5)
    );
    let covered = db.timbre_coverage(None, &[]).unwrap();
    let detail = db.timbre_inventory(None, &[]).unwrap();
    assert!(detail.folders.contains(&(id, 2)));
    assert_eq!(detail.albums.iter().map(|(_, n)| n).sum::<u64>(), 5);
    assert_eq!((covered.root_folders, covered.files), (1, 5));
    let scoped = db
        .timbre_coverage(None, &[dir.path().join("clips/set")])
        .unwrap();
    assert_eq!((scoped.root_folders, scoped.files), (1, 2));
    assert!(done.input_bytes > 0);
    let job = done.job.as_deref().unwrap();
    assert_eq!(index.style_status_in(Some(job)).unwrap().total, 2);
    let batch = index
        .style_claim_in(&*db, 0, Some(job), open, &cancel)
        .unwrap();
    assert_eq!(batch.spectra.len(), 2);
    assert_eq!(index.style_status().unwrap().total, 6);
    assert!(
        index
            .style_claim_in(&*db, 0, Some("wrong-job"), open, &cancel)
            .is_err()
    );
}

#[test]
fn negative_files_never_supply_ranks_or_exploration_seeds() {
    use audiolib_core::similarity::{Channel, Hints, Request};
    let (_dir, db) = fixture();
    let cancel = AtomicBool::new(false);
    let idx = db.timbre(None).unwrap();
    idx.build(&*db, open, &cancel).unwrap();
    let mut req = Request {
        query: query(&db),
        style: None,
        hints: Hints {
            channel: Channel::Dsp384,
            ..Default::default()
        },
    };
    let direct = idx.assist(&*db, &req, open, &cancel).unwrap();
    assert_eq!(direct.results.len(), 2);
    let first = &direct.results[0].hit;
    req.hints.negative.push(Reference {
        id: first.id,
        stamp: first.stamp.clone(),
        range: first.matches[0].range,
    });
    let refined = idx.assist(&*db, &req, open, &cancel).unwrap();
    assert_eq!(refined.results.len(), 1);
    assert_eq!(refined.results[0].hit.id, direct.results[1].hit.id);
    assert_eq!(refined.results[0].evidence.dsp_rank, Some(1));
    // The only remaining file is the seed, so there is no other eligible result.
    req.query.options.explore = true;
    assert!(
        idx.assist(&*db, &req, open, &cancel)
            .unwrap()
            .results
            .is_empty()
    );
}

#[test]
fn assist_album_scope_keyword_feedback_and_bounded_previews() {
    use audiolib_core::similarity::{Channel, Clips, Hints, Request};
    let (dir, db) = fixture();
    let cancel = AtomicBool::new(false);
    let sibling = dir.path().join("other");
    fs::create_dir_all(&sibling).unwrap();
    sample(&sibling.join("water.wav"), &[443.]);
    let scan = ScanService::new(db.clone())
        .scan(&sibling, &Default::default(), &Default::default(), |_| {})
        .unwrap();
    let folder = scanned_folder(&*db, scan.session_id).unwrap();
    let get = |name: &str| {
        db.timbre_sources(None)
            .unwrap()
            .into_iter()
            .find(|s| s.path.ends_with(name))
            .unwrap()
    };
    let water = get("water.wav");
    let album = db.get_audio(water.id).unwrap().album_id.unwrap();
    assert_eq!(db.timbre_coverage(None, &[]).unwrap().files, 0);
    assert!(db.migrate_timbre(None).unwrap().is_none());
    let idx = db.timbre(None).unwrap();
    let scope = Scope {
        album_id: Some(album),
        folder_id: None,
    };
    let p = idx
        .build_scoped(&*db, vec![], scope, open, &cancel)
        .unwrap();
    assert_eq!((p.indexed, p.total, p.album_id), (1, 1, Some(album)));
    let initial = db.timbre_coverage(None, &[]).unwrap();
    assert_eq!(
        (initial.root_folders, initial.albums, initial.files),
        (1, 1, 1)
    );
    assert_eq!(idx.style_status_in(p.job.as_deref()).unwrap().total, 1);
    assert!(!idx.style_path().exists());
    idx.build(&*db, open, &cancel).unwrap();
    let all = db.timbre_coverage(None, &[]).unwrap();
    assert_eq!((all.root_folders, all.albums, all.files), (2, 2, 4));
    assert_eq!(
        db.timbre_coverage(None, std::slice::from_ref(&sibling))
            .unwrap(),
        initial
    );
    let mut req = Request {
        query: query(&db),
        style: None,
        hints: Hints {
            scope,
            channel: Channel::Dsp384,
            keyword: "WATER".into(),
            ..Default::default()
        },
    };
    let r = idx.assist(&*db, &req, open, &cancel).unwrap();
    assert_eq!(r.results.len(), 1);
    let best = &r.results[0];
    assert_eq!(best.hit.id, water.id);
    let mut bad = req.clone();
    bad.hints.positive_indices.push(req.query.features.len());
    assert!(bad.validate().is_err());
    assert!(
        serde_json::to_value(&req.hints)
            .unwrap()
            .get("positive_indices")
            .is_none()
    );
    assert!(
        serde_json::to_value(&req.hints)
            .unwrap()
            .get("negative_features")
            .is_none()
    );
    assert_eq!(best.evidence.keyword_fraction, 1.);
    assert!(best.evidence.summary.peak_hz.is_some());
    let seed = Reference {
        id: water.id,
        stamp: stamp(&water),
        range: best.hit.matches[0].range,
    };
    let mut preview = Clips {
        refs: vec![seed.clone()],
        preview_ms: Some(200),
    };
    let rendered = clips(&*db, &preview, open, &cancel).unwrap();
    assert_eq!(rendered[0].reference.range.end - seed.range.start, 3200);
    audiolib_audio::timbre::preview::validate(rendered[0].wav_base64.as_ref().unwrap(), 200)
        .unwrap();
    preview.refs[0].stamp = "a".repeat(64);
    assert!(clips(&*db, &preview, open, &cancel).is_err());
    req.hints.scope = Scope {
        folder_id: Some(folder),
        album_id: None,
    };
    req.hints.prefer = true;
    let preferred = idx.assist(&*db, &req, open, &cancel).unwrap();
    assert_eq!(preferred.results[0].hit.id, water.id);
    assert!(preferred.results.iter().any(|r| !r.evidence.in_scope));
    req.hints.negative = vec![seed.clone()];
    let neg = idx.assist(&*db, &req, open, &cancel).unwrap();
    assert!(
        !neg.results.is_empty()
            && neg
                .results
                .iter()
                .all(|r| r.hit.id != water.id && r.evidence.negative > 0.)
    );
    req.hints.positive = vec![seed.clone()];
    req.query.refs.push(seed);
    assert!(idx.assist(&*db, &req, open, &cancel).is_err());
    req.hints.negative.clear();
    assert!(
        idx.assist(&*db, &req, open, &cancel)
            .unwrap()
            .results
            .iter()
            .any(|r| r.evidence.positive > 0.)
    );
    req.hints.scope.album_id = Some(album);
    assert!(idx.assist(&*db, &req, open, &cancel).is_err());
}

#[test]
#[ignore = "timing probe with simulated per-open SMB delay, no network access"]
fn timbre_pipeline_probe() {
    use audiolib_core::style::{MODEL, Submit, Vector};
    use std::time::Instant;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("wav");
    fs::create_dir(&root).unwrap();
    for i in 0..32 {
        let hz = 230. + 20. * i as f32;
        sample(
            &root.join(format!("{i:02}.wav")),
            &vec![hz; if i % 11 == 0 { 10 } else { 1 }],
        );
    }
    let db = Arc::new(SqliteProvider::open(&dir.path().join("index.db")).unwrap());
    ScanService::new(db.clone())
        .scan(
            &root,
            &ScanOptions {
                workers: 1,
                ..Default::default()
            },
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    let slow = |s: &Source| {
        std::thread::sleep(Duration::from_millis(25));
        open(s)
    };
    let start = Instant::now();
    let (ready, gate) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel();
    let held = Mutex::new(Some(wait));
    let job = index
        .start_scoped(db.clone(), vec![], Scope::default(), move |s| {
            let first = held.lock().unwrap().take();
            if let Some(rx) = first {
                ready.send(()).unwrap();
                rx.recv_timeout(Duration::from_secs(10)).unwrap();
            }
            slow(s)
        })
        .unwrap()
        .job
        .unwrap();
    gate.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(
        index
            .style_claim_in(&*db, 0, Some(&job), slow, &cancel)
            .unwrap()
            .done
    );
    go.send(()).unwrap();
    while index.control(Action::Status).unwrap().running {
        assert!(start.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(10));
    }
    let p = index.control(Action::Status).unwrap();
    assert_eq!((p.indexed, p.failed), (32, 0));
    let dsp_ms = start.elapsed().as_millis();
    let mut spectra = Vec::new();
    let mut cursor = 0;
    let mut count = 0;
    loop {
        let batch = index
            .style_claim_in(&*db, cursor, Some(&job), slow, &cancel)
            .unwrap();
        assert_eq!(batch.skipped, 0);
        if batch.done {
            break;
        }
        cursor = batch.next;
        spectra.extend(batch.spectra.iter().cloned());
        let input = Submit {
            model: MODEL.into(),
            token: batch.token,
            vectors: vec![Vector(vec![127; 128]); batch.spectra.len()],
        };
        count += index.style_submit(&*db, &input, slow).unwrap();
    }
    let total = start.elapsed().as_millis();
    assert_eq!(count as u64, p.representatives);
    let conn = index.connection().unwrap();
    let mut items = db.timbre_sources(None).unwrap();
    items.sort_by_key(|s| s.id);
    assert_eq!(spectra.len(), items.len());
    let mut keyed = items.into_iter().zip(spectra).collect::<Vec<_>>();
    keyed.sort_by(|(a, _), (b, _)| a.path.cmp(&b.path));
    let mut digest = Sha256::new();
    for (source, spectrum) in keyed {
        let (heads, tails): (Vec<u8>, Vec<u8>) = conn
            .query_row(
                "SELECT heads,tails FROM sounds WHERE id=?1",
                [source.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(heads.len(), codec::FULL);
        digest.update(spectrum);
        digest.update(heads);
        digest.update(tails);
    }
    eprintln!(
        "probe files=32 vectors={count} dsp_ms={dsp_ms} style_ms={} total_ms={total} digest={:x}",
        total - dsp_ms,
        digest.finalize()
    );
}

#[test]
fn joint_handoff_preserves_spectra_rechecks_changed_files_and_drains() {
    let (dir, db) = fixture();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    let (dsp, ()) = index
        .build_joint(&*db, vec![], Scope::default(), open, &cancel, |job| {
            let deadline = std::time::Instant::now() + Duration::from_secs(15);
            while index.control(Action::Status)?.running {
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(10));
            }
            let sources = db.timbre_sources(None)?;
            assert_eq!(index.handoff().len(), 3);
            sample(&dir.path().join("clips/01.wav"), &[707., 200.]);
            let cached = index.style_claim_in(&*db, 0, Some(job), open, &cancel)?;
            assert_eq!((cached.skipped, cached.spectra.len()), (1, 3));
            assert_eq!(index.handoff().len(), 1);
            let missing = sources.iter().find(|s| s.path.ends_with("01.wav")).unwrap();
            assert!(
                index
                    .handoff()
                    .take(job, missing.id, "wrong-version", 0)
                    .is_none()
            );
            let release = |token| {
                index.style_submit(
                    &*db,
                    &audiolib_core::style::Submit {
                        token,
                        model: audiolib_core::style::MODEL.into(),
                        vectors: vec![],
                    },
                    open,
                )
            };
            release(cached.token)?;
            let uncached = index.style_claim_in(&*db, 0, Some(job), open, &cancel)?;
            assert_eq!(cached.spectra, uncached.spectra);
            release(uncached.token)?;
            Ok(())
        })
        .unwrap();
    assert_eq!(dsp.indexed, 3);
    assert_eq!(index.style_status().unwrap().leased, 0);
    assert_eq!(index.handoff().len(), 0);
}

#[test]
fn joint_consumer_failure_cancels_and_releases_the_local_job() {
    let (_dir, db) = fixture();
    let index = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    let fail = index.build_joint(
        &*db,
        vec![],
        Scope::default(),
        open,
        &cancel,
        |_| -> Result<()> { Err(Error::Validation("fixture model unavailable".into())) },
    );
    assert!(matches!(fail, Err(Error::Validation(_))));
    assert!(!index.control(Action::Status).unwrap().running);
    assert_eq!(index.build(&*db, open, &cancel).unwrap().indexed, 3);
    assert_eq!(index.handoff().len(), 0);
}

#[test]
fn quiet_head_slots_survive_release_and_preserve_exact_representative_alignment() {
    use audiolib_core::style::{MODEL, Submit, Vector};
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("sounds");
    fs::create_dir(&dir).unwrap();
    let file = dir.join("quiet.wav");
    let mut hz = vec![0.; 8];
    hz.extend([330., 0., 1200., 0.]);
    sample(&file, &hz);
    let db = Arc::new(SqliteProvider::open(&root.path().join("index.db")).unwrap());
    let scan = || {
        ScanService::new(db.clone())
            .scan(
                &dir,
                &ScanOptions::default(),
                &ScanCancellation::default(),
                |_| {},
            )
            .unwrap()
    };
    scan();
    let idx = db.timbre(None).unwrap();
    let cancel = AtomicBool::new(false);
    idx.build(&*db, open, &cancel).unwrap();
    let id = db.timbre_sources(None).unwrap()[0].id;
    // A continuous bed can have quiet representative windows. Use deterministic
    // head boundaries so the test does not depend on the DSP segmentation threshold.
    let conn = idx.connection().unwrap();
    let template: Vec<u8> = conn
        .query_row("SELECT heads FROM sounds WHERE id=?1", [id], |r| r.get(0))
        .unwrap();
    let mut heads = Vec::new();
    let mut ranges = Vec::new();
    for i in 0..12u16 {
        let mut h = template[..codec::FULL].to_vec();
        let start = u64::from(i) * 24000;
        h[..8].copy_from_slice(&start.to_le_bytes());
        h[8..12].copy_from_slice(&24000u32.to_le_bytes());
        h[12..14].copy_from_slice(&i.to_le_bytes());
        h[14..16].copy_from_slice(&i.to_le_bytes());
        heads.extend(h);
        ranges.push(Range {
            start,
            end: start + 24000,
        });
    }
    conn.execute(
        "UPDATE sounds SET heads=?1,tails=X'' WHERE id=?2",
        params![heads, id],
    )
    .unwrap();
    conn.execute(
        "UPDATE timbre_meta SET head_bytes=?1,tail_bytes=0",
        [heads.len() as i64],
    )
    .unwrap();
    drop(conn);
    let claim = || idx.style_claim(&*db, 0, open, &cancel).unwrap();
    let submit = |token, vectors| {
        idx.style_submit(
            &*db,
            &Submit {
                model: MODEL.into(),
                token,
                vectors,
            },
            open,
        )
    };
    let batch = claim();
    assert_eq!(batch.spectra.len(), 2);
    let coverage = idx.style_status().unwrap();
    assert_eq!(
        (coverage.total, coverage.quiet, coverage.leased),
        (2, 10, 2)
    );
    submit(batch.token, vec![]).unwrap();
    let again = claim();
    assert_eq!(again.spectra, batch.spectra);
    let a = Vector(vec![127; 128]);
    let b = Vector(vec![-127; 128]);
    submit(again.token, vec![a.clone(), b.clone()]).unwrap();
    assert!(claim().done);
    let c = idx.style_connection().unwrap();
    let row = style::indexed(&c, id).unwrap().unwrap();
    assert_eq!(row.vector(ranges[8]), Some(&a));
    assert_eq!(row.vector(ranges[9]), None);
    assert_eq!(row.vector(ranges[10]), Some(&b));
    assert!(row.vector(ranges[11]).is_none());
    drop(c);
    let hits = idx
        .style_search(
            &*db,
            &audiolib_core::style::Search {
                model: MODEL.into(),
                vectors: vec![b],
                exclude: vec![],
                limit: 10,
                explore: false,
                group_files: true,
            },
            open,
            &cancel,
        )
        .unwrap();
    assert_eq!(hits[0].matches[0].range, ranges[10]);
    assert_eq!(hits[0].matches.len(), 2);
    sample(&file, &[650.]);
    scan();
    idx.build(&*db, open, &cancel).unwrap();
    let next = claim();
    assert_eq!(next.spectra.len(), 1);
    assert_eq!(idx.style_status().unwrap().quiet, 0);
    submit(next.token, vec![a]).unwrap();
    assert_eq!(idx.style_status().unwrap().indexed, 1);
}
