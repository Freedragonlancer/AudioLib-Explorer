// server/audiolib-server/tests/timbre.rs
//! End-to-end identity-bound search against a temporary migrated server and its snapshot.
mod support;
use audiolib_core::{
    DataProvider,
    timbre::{self, Action, Options, Query, Range, Reference},
};
use audiolib_db::{ScanCancellation, ScanOptions, ScanService, SqliteProvider, timbre::stamp};
use audiolib_remote::{RemoteCache, RemoteClient, sync_library};
use audiolib_server::{
    AppState, ConnectionInfo, Listener, ServeOptions, ServerConfig, router, serve,
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use std::{
    fs,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};
use tower::ServiceExt;
const TEST_TOKEN: &str = "isolated-timbre-fixture-000000000000000000000000";

fn setup(manage: &str) -> (tempfile::TempDir, ServerConfig, AppState) {
    setup_count(manage, 3)
}
fn setup_count(manage: &str, count: usize) -> (tempfile::TempDir, ServerConfig, AppState) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("samples");
    fs::create_dir_all(&path).unwrap();
    for (i, freq) in [220., 222., 900.].iter().cycle().take(count).enumerate() {
        let samples: Vec<_> = (0..16000)
            .flat_map(|k| {
                ((6000. * (k as f32 * std::f32::consts::TAU * freq / 16000.).sin()) as i16)
                    .to_le_bytes()
            })
            .collect();
        let mut b = b"RIFF".to_vec();
        b.extend((36 + samples.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(16000u32.to_le_bytes());
        b.extend(32000u32.to_le_bytes());
        b.extend(b"\x02\0\x10\0data");
        b.extend((samples.len() as u32).to_le_bytes());
        b.extend(samples);
        fs::write(path.join(format!("{i}.wav")), b).unwrap();
    }
    let db = root.path().join("library.db");
    let writer = Arc::new(SqliteProvider::open(&db).unwrap());
    ScanService::new(writer)
        .scan(
            &path,
            &ScanOptions::default(),
            &ScanCancellation::default(),
            |_| {},
        )
        .unwrap();
    let cancel = AtomicBool::new(false);
    let server = SqliteProvider::open_server_existing(&db, &cancel, |_| {})
        .unwrap()
        .upgrade_server_on_startup(&cancel, |_| {})
        .unwrap();
    drop(server);
    let path = path.canonicalize().unwrap();
    let display = path.to_string_lossy();
    let cfg=ServerConfig::from_toml_str(&format!("bind='127.0.0.1:0'\nlibrary_db='library.db'\nsnapshot_dir='snapshots'\nmanage_mode='{manage}'\n[[roots]]\nname='samples'\nserver_path='{}'\n",display.strip_prefix(r"\\?\").unwrap_or(&display)),root.path()).unwrap();
    let state =
        AppState::open(&cfg, audiolib_server::BearerToken::new(TEST_TOKEN).unwrap()).unwrap();
    (root, cfg, state)
}
async fn request(state: &AppState, url: &str, id: Option<&str>, body: &str) -> StatusCode {
    let mut builder = support::modern(Request::post(format!("/api/v1/timbre/{url}")))
        .header("content-type", "application/json")
        .header("host", "localhost")
        .header("authorization", format!("Bearer {TEST_TOKEN}"));
    if let Some(id) = id {
        builder = builder.header("x-audiolib-library-id", id)
    }
    let mut req = builder.body(Body::from(body.to_string())).unwrap();
    req.extensions_mut().insert(ConnectionInfo {
        peer: "127.0.0.1:5514".parse().unwrap(),
        listener: Listener::Http,
        local: None,
    });
    router(state.clone()).oneshot(req).await.unwrap().status()
}
#[tokio::test]
async fn timbre_management_identity_and_rejection() {
    let (_root, _cfg, state) = setup("off");
    let id = Some(state.library_id());
    assert_eq!(
        request(&state, "jobs", id, r#"{"action":"build"}"#).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&state, "search", None, "{}").await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        request(&state, "search", Some("not-this-library"), "{}").await,
        StatusCode::CONFLICT
    );
    for write in ["style/claim", "style/submit"] {
        assert_eq!(
            request(&state, write, id, "{}").await,
            StatusCode::FORBIDDEN
        );
    }
    for read in ["style/seed", "style/search", "map", "assist", "clips"] {
        assert_eq!(
            request(&state, read, None, "{}").await,
            StatusCode::CONFLICT
        );
        assert_eq!(
            request(&state, read, Some("other"), "{}").await,
            StatusCode::CONFLICT
        );
        assert_eq!(
            request(&state, read, id, "{}").await,
            StatusCode::BAD_REQUEST
        );
    }
    for bad in [
        r#"{"version":4,"paths":["outside.wav"]}"#,
        r#"{"version":4,"features":[]}"#,
        r#"{"version":999}"#,
    ] {
        assert_eq!(
            request(&state, "search", id, bad).await,
            StatusCode::BAD_REQUEST
        )
    }
    state.shutdown(Duration::from_secs(4)).unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn timbre_remote_pause_holds_progress_and_resume_finishes_same_job() {
    let (_root, _cfg, state) = setup("all");
    for bad in [
        r#"{"action":"build","folder_id":null}"#,
        r#"{"action":"build","album_id":null}"#,
        r#"{"action":"build","scan_session_id":null}"#,
        r#"{"action":"build","scopes":null}"#,
        r#"{"action":"build","scopes":[]}"#,
        r#"{"action":"build","scopes":[{}]}"#,
        r#"{"action":"build","folder_id":1,"scopes":[{"album_id":1}]}"#,
    ] {
        assert_eq!(
            request(&state, "jobs", Some(state.library_id()), bad).await,
            StatusCode::BAD_REQUEST
        );
    }
    let id = Some(state.library_id());
    let db = state.provider().clone();
    assert!(db.migrate_timbre(id).unwrap().is_none());
    let index = db.timbre(id).unwrap();
    let (ready, opened) = std::sync::mpsc::channel();
    let (release, hold) = std::sync::mpsc::channel();
    let first = AtomicBool::new(true);
    // Hold the first read so even on a fast machine the pause request races no completion.
    let start = index
        .start(db, move |source| {
            if first.swap(false, std::sync::atomic::Ordering::AcqRel) {
                ready.send(()).unwrap();
                hold.recv_timeout(Duration::from_secs(10)).unwrap();
            }
            Ok(fs::File::open(&source.path)?)
        })
        .unwrap();
    opened.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(
        request(&state, "jobs", id, r#"{"action":"pause","folder_id":1}"#).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        request(&state, "jobs", id, r#"{"action":"pause"}"#).await,
        StatusCode::OK
    );
    let held = index.control(Action::Status).unwrap();
    assert!(held.running && held.paused);
    release.send(()).unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let now = index.control(Action::Status).unwrap();
    assert_eq!((now.checked, now.elapsed_ms), (0, held.elapsed_ms));
    assert_eq!(
        request(&state, "jobs", id, r#"{"action":"resume"}"#).await,
        StatusCode::OK
    );
    let done = tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            let p = index.control(Action::Status).unwrap();
            if !p.running {
                break p;
            }
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(done.job, start.job);
    assert_eq!(
        (done.checked, done.total, done.indexed, done.failed),
        (3, 3, 3, 0)
    );
    state.shutdown(Duration::from_secs(4)).unwrap();
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn timbre_http_real_snapshot_job_query_and_reopen() {
    roundtrip(false).await
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires local Style 128 model pack"]
async fn style_client_inference_over_http() {
    roundtrip(true).await
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires an isolated empty client directory, canonical server model and internet or pinned ORT archive"]
async fn download_style_pack_and_run_inference() {
    use audiolib_remote::style::{Encoder, install};
    assert!(std::env::var_os("AUDIOLIB_STYLE_DIR").is_some());
    assert!(!install::configured());
    assert!(std::env::var_os("AUDIOLIB_STYLE_SERVER_MODEL_FILE").is_some());
    assert!(std::env::var_os("AUDIOLIB_STYLE_MODEL_FILE").is_none());
    assert!(std::env::var_os("AUDIOLIB_STYLE_MODEL_URL").is_none());
    let (root, _, state) = setup("all");
    let id = state.library_id().to_owned();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let serving = tokio::spawn(serve(
        listener,
        router(state),
        async {
            let _ = stopped.await;
        },
        ServeOptions::default(),
    ));
    tokio::task::spawn_blocking(move || {
        let client = RemoteClient::new(&url, TEST_TOKEN)
            .unwrap()
            .with_library_id(&id)
            .unwrap();
        let cancel = AtomicBool::new(false);
        install::install(Some(&client), None, &cancel, |_, _| {}).unwrap();
        assert!(install::configured());
        install::install(None, None, &cancel, |_, _| panic!("already installed")).unwrap();
        let mut encoder = Encoder::open().unwrap();
        let sample = fs::read_dir(root.path().join("samples"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let spec = audiolib_audio::timbre::style::spectrum(
            fs::File::open(sample).unwrap(),
            Default::default(),
            &cancel,
        )
        .unwrap();
        let vector = encoder.encode(&spec).unwrap();
        vector.validate().unwrap();
        println!(
            "backend={}, dimensions={}",
            encoder.backend(),
            vector.0.len()
        );
    })
    .await
    .unwrap();
    let _ = stop.send(());
    serving.await.unwrap();
}

async fn roundtrip(real: bool) {
    let (root, cfg, state) = setup("all");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let serving = tokio::spawn(serve(
        listener,
        router(state.clone()),
        async {
            let _ = stopped.await;
        },
        ServeOptions {
            shutdown_grace: Duration::from_secs(2),
            ..Default::default()
        },
    ));
    let cache = RemoteCache::new(&root.path().join("client"));
    let result = tokio::task::spawn_blocking(move || {
        let client = RemoteClient::new(&url, TEST_TOKEN).unwrap();
        let cancel = AtomicBool::new(false);
        let snapshot = sync_library(&client, &cache, &mut |_| {}, &cancel, false)
            .unwrap()
            .state;
        let db = SqliteProvider::open_read_only(&cache.database_path(&snapshot)).unwrap();
        assert!(client.timbre_coverage().is_err());
        assert!(client.timbre_inventory().is_err());
        assert!(client.release_timbre_memory().is_err());
        assert!(
            client
                .clone()
                .with_library_id("other-library")
                .unwrap()
                .timbre_coverage()
                .is_err()
        );
        let client = client.with_library_id(&snapshot.library_id).unwrap();
        assert_eq!(client.timbre_control(Action::Status).unwrap().indexed, 0);
        assert_eq!(client.timbre_coverage().unwrap().files, 0);
        let folder = db
            .folders(None)
            .unwrap()
            .into_iter()
            .find(|f| f.path.ends_with("samples"))
            .unwrap();
        assert!(client.timbre_build(Some(i64::MAX)).is_err());
        let mut p = if real {
            client.timbre_build(Some(folder.id)).unwrap()
        } else {
            client.timbre_control(Action::Build).unwrap()
        };
        let job = p.job.clone().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(15);
        while p.running {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(30));
            p = client.timbre_control(Action::Status).unwrap();
        }
        assert_eq!((p.indexed, p.events, p.failed), (3, 3, 0));
        let coverage = client.timbre_coverage().unwrap();
        assert_eq!((coverage.root_folders, coverage.files), (1, 3));
        let inventory = client.timbre_inventory().unwrap();
        assert_eq!(inventory.coverage, coverage);
        assert!(inventory.folders.contains(&(folder.id, 3)));
        assert!(inventory.storage.dsp_disk > 0);
        assert_eq!(client.release_timbre_memory().unwrap().dsp_memory, 0);
        assert_eq!((p.total, p.checked), (3, 3));
        assert_eq!(p.folder_id, real.then_some(folder.id));
        assert_eq!(client.style_status_in(Some(&job)).unwrap().total, 3);
        assert!(
            client
                .style_claim_in(0, Some("not-the-current-job"))
                .is_err()
        );
        let source = db
            .timbre_sources(None)
            .unwrap()
            .into_iter()
            .find(|s| s.path.ends_with("0.wav"))
            .unwrap();
        let mut q = Query::new(Options::default());
        q.refs.push(Reference {
            id: source.id,
            stamp: stamp(&source),
            range: Range {
                start: 1600,
                end: 13200,
            },
        });
        let hits = client.timbre_search(&q).unwrap();
        assert_eq!(hits.len(), 2);
        let f = audiolib_db::timbre::resolve(&db, &hits[0]).unwrap();
        assert_eq!(f.filename, "1.wav");
        assert_eq!(hits[0].matches[0].range.end, 16000);
        q.options.mode = timbre::Mode::Custom;
        q.options.transpose = true;
        q.options.weights.timbre = 72;
        assert_eq!(client.timbre_search(&q).unwrap()[0].matches[0].semitones, 0);
        q.options.explore = true;
        let expanded = client.timbre_search(&q).unwrap();
        assert_eq!(expanded.len(), 1);
        assert!(expanded.iter().all(|h| h.id != source.id));
        q.options = Options::default();
        use audiolib_core::style::{MODEL, Submit, Vector};
        let worker = audiolib_remote::style::Target::Server(&client);
        assert_eq!(worker.map(&hits, false, &cancel).unwrap().nodes.len(), 2);
        assert_eq!(worker.status().unwrap().total, 3);
        if real {
            let work = worker.follow(&job, &cancel, &false.into(), |_| {}).unwrap();
            println!("Remote inference {work:?}");
            assert_eq!(work.processed, 3);
            assert!(work.clips_per_second.is_finite() && work.clips_per_second > 0.);
            assert!(matches!(work.backend, "CPU" | "CUDA"));
            if work.backend == "CPU" {
                assert!(work.gpu.is_none());
            }
            let custom = worker.search(&q, &[], Range::default(), &cancel).unwrap();
            assert_eq!(custom.len(), 2);
            let external = worker
                .search(
                    &Query::new(Options::default()),
                    &[source.path.clone().into()],
                    Range::default(),
                    &cancel,
                )
                .unwrap();
            assert_eq!(external[0].id, source.id);
        } else {
            let batch = client.style_claim(0).unwrap();
            assert_eq!(batch.spectra.len(), 3);
            assert_eq!(client.style_status().unwrap().leased, 3);
            assert!(client.style_claim(0).unwrap().done);
            let mut job = Submit {
                model: "other".into(),
                token: batch.token,
                vectors: vec![Vector(vec![127; 128]); 3],
            };
            assert!(client.style_submit(&job).is_err());
            job.model = MODEL.into();
            assert_eq!(client.style_submit(&job).unwrap(), 3);
            assert!(client.style_submit(&job).is_err());
        }
        q.refs[0].range = Range::default();
        // A separate client uses the server's published vectors without an encoder, even
        // for the unconfigured HTTP fixture. It must not lease or transfer another spectrum.
        let other = RemoteClient::new(&url, TEST_TOKEN)
            .unwrap()
            .with_library_id(&snapshot.library_id)
            .unwrap();
        let reader = audiolib_remote::style::Target::Server(&other);
        let reused = reader
            .build(&cancel, &false.into(), |_| panic!("unexpected inference"))
            .unwrap();
        assert_eq!(
            (
                reused.coverage.indexed,
                reused.processed,
                reused.spectrum_bytes
            ),
            (3, 0, 0)
        );
        assert_eq!(reused.backend, "idle");
        let style = reader.search(&q, &[], Range::default(), &cancel).unwrap();
        assert_eq!(style.len(), 2);
        assert!(style.iter().all(|h| h.id != source.id));
        assert_eq!(worker.map(&style, true, &cancel).unwrap().nodes.len(), 2);
        assert_eq!(worker.status().unwrap().indexed, 3);
        use audiolib_core::similarity::{Channel, Clips, Hints, Scope};
        use audiolib_remote::style::{FileReference, Role};
        let ranked = worker
            .assist_files(
                &Query::new(Options::default()),
                &[
                    FileReference {
                        path: source.path.clone().into(),
                        range: Range {
                            start: 1600,
                            end: 13200,
                        },
                        role: Role::Positive,
                    },
                    FileReference {
                        path: f.file_path.clone().into(),
                        range: Range::default(),
                        role: Role::Negative,
                    },
                ],
                Hints {
                    channel: if real { Channel::Both } else { Channel::Dsp384 },
                    ..Default::default()
                },
                &cancel,
            )
            .unwrap();
        assert!(ranked.results.iter().any(|r| r.evidence.positive > 0.));
        assert!(ranked.results.iter().any(|r| r.evidence.negative > 0.));
        if real {
            assert!(ranked.style_count > 0);
        }
        let album_id = db.get_audio(source.id).unwrap().album_id.unwrap();
        let scope = Scope {
            folder_id: None,
            album_id: Some(album_id),
        };
        let mut hints = Hints {
            scope,
            channel: Channel::Both,
            keyword: "1.wav".to_string(),
            ..Default::default()
        };
        let hybrid = worker
            .assist(&q, &[], Range::default(), hints.clone(), &cancel)
            .unwrap();
        assert_eq!(hybrid.results.len(), 2);
        let item = &hybrid.results[0];
        assert_eq!(item.evidence.keyword_fraction, 1.);
        assert!(
            item.evidence.in_scope
                && item.evidence.dsp_rank.is_some()
                && item.evidence.style_rank.is_some()
        );
        // The Style shortlist includes the 900 Hz distractor. Even a perfect keyword
        // match must not bring it back when a 220 Hz reference requires similar pitch.
        let mut strict = q.clone();
        strict.options.strict_pitch = true;
        let mut strict_hints = hints.clone();
        strict_hints.keyword = "2.wav".into();
        let filtered = worker
            .assist(&strict, &[], Range::default(), strict_hints, &cancel)
            .unwrap();
        assert_eq!(filtered.results.len(), 1);
        assert_eq!(filtered.results[0].hit.id, item.hit.id);
        assert!(filtered.results[0].evidence.dsp_rank.is_some());
        let hit = &item.hit;
        let feedback = Reference {
            id: hit.id,
            stamp: hit.stamp.clone(),
            range: hit.matches[0].range,
        };
        let mut req = Clips {
            refs: vec![feedback.clone(), q.refs[0].clone()],
            preview_ms: Some(500),
        };
        let clips = worker.clips(&req, &cancel).unwrap();
        assert_eq!(clips.len(), 2);
        for clip in clips {
            audiolib_audio::timbre::preview::validate(&clip.wav_base64.unwrap(), 500).unwrap();
            assert!(clip.reference.range.end - clip.reference.range.start <= 8000);
        }
        req.preview_ms = None;
        assert!(
            worker
                .clips(&req, &cancel)
                .unwrap()
                .iter()
                .all(|x| x.summary.is_some() && x.wav_base64.is_none())
        );
        req.refs[0].stamp = "a".repeat(64);
        assert!(worker.clips(&req, &cancel).is_err());
        hints.negative.push(feedback);
        let refined = worker
            .assist(&q, &[], Range::default(), hints, &cancel)
            .unwrap();
        assert_eq!(refined.results.len(), 1);
        assert_ne!(refined.results[0].hit.id, hit.id);
        assert_eq!(refined.results[0].evidence.dsp_rank, Some(1));
        assert_eq!(refined.results[0].evidence.style_rank, Some(1));
        let combined = [
            Scope {
                folder_id: Some(folder.id),
                album_id: None,
            },
            scope,
        ];
        assert!(client.timbre_build_scopes(&[]).is_err());
        assert!(
            client
                .timbre_build_scopes(&[scope, Scope::default()])
                .is_err()
        );
        let mut union = client.timbre_build_scopes(&combined).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(15);
        while union.running {
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(20));
            union = client.timbre_control(Action::Status).unwrap();
        }
        assert_eq!(
            (union.scope_count, union.total, union.checked, union.updated),
            (2, 3, 3, 0)
        );
        let union_style = client.style_status_in(union.job.as_deref()).unwrap();
        assert_eq!((union_style.indexed, union_style.total), (3, 3));
        let sid = db.scan_history(1, 0).unwrap()[0].id;
        for (selection, session) in [(scope, None), (Scope::default(), Some(sid))] {
            let mut status = client.timbre_build_selected(selection, session).unwrap();
            assert_eq!(status.album_id, selection.album_id);
            if session.is_some() {
                assert_eq!(status.folder_id, Some(folder.id));
            }
            let until = std::time::Instant::now() + Duration::from_secs(15);
            while status.running {
                assert!(std::time::Instant::now() < until);
                std::thread::sleep(Duration::from_millis(25));
                status = client.timbre_control(Action::Status).unwrap();
            }
            assert_eq!((status.total, status.updated, status.failed), (3, 0, 0));
        }
        assert!(
            client
                .timbre_build_selected(Scope::default(), Some(i64::MAX))
                .is_err()
        );
        q.refs.clear();
        audiolib_audio::timbre::add_references(
            &mut q,
            &[source.path.into()],
            Range::default(),
            &cancel,
        )
        .unwrap();
        assert_eq!(q.version, timbre::VERSION);
        assert_eq!(client.timbre_search(&q).unwrap()[0].id, source.id);
        assert_eq!(client.library().unwrap().revision, snapshot.revision);
        assert!(db.migrate_timbre(None).unwrap().is_none());
    })
    .await;
    let _ = stop.send(());
    serving.await.unwrap();
    state.shutdown(Duration::from_secs(5)).unwrap();
    drop(state);
    result.unwrap();
    let next =
        AppState::open(&cfg, audiolib_server::BearerToken::new(TEST_TOKEN).unwrap()).unwrap();
    assert_eq!(
        next.provider()
            .migrate_timbre(Some(next.library_id()))
            .unwrap()
            .unwrap()
            .control(Action::Status)
            .unwrap()
            .indexed,
        3
    );
    assert_eq!(
        next.provider()
            .timbre(Some(next.library_id()))
            .unwrap()
            .style_status()
            .unwrap()
            .indexed,
        3
    );
    next.shutdown(Duration::from_secs(5)).unwrap();
    drop(next);

    // A legacy enabled bit must not restart audio work during startup.
    let mut stores = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".timbre.db"));
    let path = stores.next().unwrap();
    assert!(stores.next().is_none());
    let side = rusqlite::Connection::open(&path).unwrap();
    side.execute_batch(
        "ALTER TABLE timbre_meta DROP COLUMN enabled;
         ALTER TABLE timbre_meta DROP COLUMN files;
         ALTER TABLE timbre_meta DROP COLUMN head_bytes;
         ALTER TABLE timbre_meta DROP COLUMN tail_bytes;
         UPDATE timbre_meta SET feature=1;
         DELETE FROM sounds WHERE id=(SELECT min(id) FROM sounds);
         PRAGMA user_version=2;",
    )
    .unwrap();
    drop(side);
    let boot =
        AppState::open(&cfg, audiolib_server::BearerToken::new(TEST_TOKEN).unwrap()).unwrap();
    let side =
        rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    assert_eq!(
        side.query_row("SELECT feature FROM timbre_meta", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    drop(side);
    let index = boot.provider().timbre(Some(boot.library_id())).unwrap();
    let idle = index.control(Action::Status).unwrap();
    assert!(!idle.running && idle.indexed == 0 && !index.enabled().unwrap());
    let rebuilt = index
        .build(
            boot.provider().as_ref(),
            |s| Ok(fs::File::open(&s.path)?),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(rebuilt.indexed, 3);
    boot.shutdown(Duration::from_secs(5)).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires local Style 128 model pack"]
async fn prefetched_tickets_release_on_cancel_and_pause_over_http() {
    use audiolib_remote::style::Target;
    use std::sync::atomic::Ordering;
    // Leave more than one maximum batch after the first commit even on fast links.
    let (_root, _cfg, state) = setup_count("all", 64);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let serving = tokio::spawn(serve(
        listener,
        router(state.clone()),
        async {
            let _ = stopped.await;
        },
        ServeOptions {
            shutdown_grace: Duration::from_secs(2),
            ..Default::default()
        },
    ));
    let id = state.library_id().to_owned();
    tokio::task::spawn_blocking(move || {
        let client = RemoteClient::new(&url, TEST_TOKEN)
            .unwrap()
            .with_library_id(&id)
            .unwrap();
        let target = Target::Server(&client);
        let start = client.timbre_control(Action::Build).unwrap();
        let job = start.job.unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while client.timbre_control(Action::Status).unwrap().running {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(25));
        }
        let cancel = AtomicBool::new(false);
        let paused = AtomicBool::new(false);
        let result = target.follow(&job, &cancel, &paused, |work| {
            if work.processed == 8 {
                // The encoder cannot advance here. A second ticket proves the producer overlaps.
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                loop {
                    let pending = target.status().unwrap().leased;
                    if pending != 0 {
                        assert!(matches!(pending, 4 | 8 | 16));
                        println!("Prefetched {pending} clips while first eight were committed");
                        break;
                    }
                    assert!(std::time::Instant::now() < deadline);
                    std::thread::sleep(Duration::from_millis(25));
                }
                cancel.store(true, Ordering::Release);
            }
        });
        assert!(matches!(result, Err(audiolib_core::Error::Cancelled)));
        let c = target.status().unwrap();
        assert_eq!((c.indexed, c.leased, c.total), (8, 0, 64));
        cancel.store(false, Ordering::Release);
        let did_pause = AtomicBool::new(false);
        let resumed = AtomicBool::new(false);
        let work = target
            .follow(&job, &cancel, &paused, |work| {
                if work.processed > 0 && !did_pause.swap(true, Ordering::AcqRel) {
                    assert!(work.processed <= 32);
                    paused.store(true, Ordering::Release);
                } else if paused.load(Ordering::Acquire) {
                    assert_eq!(target.status().unwrap().leased, 0);
                    resumed.store(true, Ordering::Release);
                    paused.store(false, Ordering::Release);
                }
            })
            .unwrap();
        assert!(resumed.load(Ordering::Acquire));
        assert_eq!(
            (work.processed, work.coverage.indexed, work.coverage.leased),
            (56, 64, 0)
        );
        println!(
            "Style prefetch backend={} resumed={}",
            work.backend, work.processed
        );
    })
    .await
    .unwrap();
    let _ = stop.send(());
    serving.await.unwrap();
    state.shutdown(Duration::from_secs(4)).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn timbre_previews_and_status_remain_available_during_claim_and_submit() {
    use audiolib_core::{
        similarity::Clips,
        style::{MODEL, Submit, Vector},
    };
    let (_root, _cfg, state) = setup_count("all", 16);
    let db = state.provider().clone();
    let index = db.timbre(Some(state.library_id())).unwrap();
    let open = |s: &timbre::Source| Ok(fs::File::open(&s.path)?);
    let cancel = AtomicBool::new(false);
    index.build(&*db, open, &cancel).unwrap();
    let source = db.timbre_sources(None).unwrap().remove(0);
    let first = index.style_claim(&*db, 0, open, &cancel).unwrap();
    assert_eq!(first.spectra.len(), 8);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let serving = tokio::spawn(serve(
        listener,
        router(state.clone()),
        async {
            let _ = stopped.await;
        },
        ServeOptions {
            shutdown_grace: Duration::from_secs(2),
            ..Default::default()
        },
    ));
    let library = state.library_id().to_owned();
    tokio::task::spawn_blocking(move || {
        let c = RemoteClient::new(&url, TEST_TOKEN)
            .unwrap()
            .with_library_id(&library)
            .unwrap();
        let reference = Reference {
            id: source.id,
            stamp: stamp(&source),
            range: Range::default(),
        };
        let mut query = Query::new(Options::default());
        query.refs.push(reference.clone());
        let clips = Clips {
            refs: vec![reference],
            preview_ms: Some(150),
        };
        let barrier = std::sync::Barrier::new(5);
        let submit = Submit {
            model: MODEL.into(),
            token: first.token,
            vectors: vec![Vector(vec![127; 128]); 8],
        };
        let batch = std::thread::scope(|scope| {
            let prepare = scope.spawn(|| {
                barrier.wait();
                c.style_claim(first.next).unwrap()
            });
            let commit = scope.spawn(|| {
                barrier.wait();
                c.style_submit(&submit).unwrap()
            });
            let status = scope.spawn(|| {
                barrier.wait();
                c.style_status().unwrap()
            });
            let preview = scope.spawn(|| {
                barrier.wait();
                c.audio_clips(&clips).unwrap()
            });
            barrier.wait();
            let hits = c.timbre_search(&query).unwrap();
            assert!(!hits.is_empty());
            assert_eq!(preview.join().unwrap().len(), 1);
            assert_eq!(status.join().unwrap().total, 16);
            assert_eq!(commit.join().unwrap(), 8);
            prepare.join().unwrap()
        });
        assert_eq!(batch.spectra.len(), 8);
        c.style_submit(&Submit {
            token: batch.token,
            vectors: vec![],
            ..submit
        })
        .unwrap();
        let totals = c.style_status().unwrap();
        assert_eq!((totals.indexed, totals.leased), (8, 0));
    })
    .await
    .unwrap();
    let _ = stop.send(());
    serving.await.unwrap();
    state.shutdown(Duration::from_secs(4)).unwrap();
}
