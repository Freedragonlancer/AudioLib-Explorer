// crates/audiolib-remote/src/server_update_tests.rs
use super::*;
use crate::test_server::{TestResponse, TestServer, marker_capabilities, marker_health};
use audiolib_core::compatibility::{LibraryFormat, SnapshotFormat};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[derive(Default)]
struct Calls {
    installs: AtomicUsize,
    starts: AtomicUsize,
    polls: AtomicUsize,
}

fn fixture(mode: &'static str) -> (TestServer, RemoteClient, Arc<Calls>) {
    let calls = Arc::new(Calls::default());
    let trace = calls.clone();
    let server = TestServer::start(move |r| {
        let installed = trace.installs.load(Ordering::Acquire) > 0;
        let migrated = mode == "already" || trace.starts.load(Ordering::Acquire) > 0;
        let v = env!("CARGO_PKG_VERSION");
        let reply = |value: serde_json::Value| TestResponse::json(200, &value.to_string());
        let offer = |state: &str| {
            reply(
                json!({"state":state,"current_version":format!("{v}-beta.1"),"channel":"beta","tag":format!("v{v}")}),
            )
        };
        if r.path.starts_with("/admin/") {
            assert_eq!(r.header("authorization"), None);
            if r.method == "POST" {
                assert_eq!(r.header("x-audiolib-admin"), Some("1"));
                assert_eq!(r.header("x-audiolib-library-id"), Some("live"));
            }
        }
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "/api/v1/capabilities") => marker_capabilities(
                json!({"external":mode=="external","can_manage":mode!="forbidden"}),
            ),
            ("GET", "/api/v1/health")
                if mode == "interrupted" && trace.polls.load(Ordering::Acquire) == 3 =>
            {
                reply(json!({"status":"starting","version":v, "upgrade":{"completed":4,"total":9}}))
            }
            ("GET", "/api/v1/health") => marker_health(),
            ("GET", "/api/v1/scans/current") => reply(json!({"scan":null})),
            ("GET", "/api/v1/timbre/status") => reply(json!(audiolib_core::timbre::Progress {
                running: mode == "indexing",
                ..Default::default()
            })),
            ("GET", "/api/v1/timbre/style/status") => {
                reply(json!({"indexed":0,"leased":0,"total":0,"model":audiolib_core::style::MODEL}))
            }
            ("GET", "/api/v1/library") => {
                let format = if migrated {
                    LibraryFormat::server_schema9()
                } else {
                    LibraryFormat::target()
                };
                let id = if mode == "different" && installed {
                    "new"
                } else {
                    "live"
                };
                reply(
                    json!({"identity_bound_writes":true,"library_id":id,"schema_version":format.schema_version,"snapshot_format":SnapshotFormat{id:format.snapshot_format_id().unwrap(),format},"revision":8}),
                )
            }
            ("GET", "/admin/api/migration/status") => {
                let state = if !installed {
                    "idle"
                } else if mode == "paused" {
                    "paused"
                } else if migrated {
                    "done"
                } else {
                    "deferred"
                };
                reply(json!({"state":state}))
            }
            ("POST", "/admin/api/migration/start") => {
                assert_eq!(trace.starts.fetch_add(1, Ordering::AcqRel), 0);
                reply(json!({"state":"running","progress":{"done":3,"total":8}}))
            }
            ("POST", "/admin/api/update/check") => offer("checking"),
            ("POST", "/admin/api/update/install") => {
                assert_eq!(trace.installs.fetch_add(1, Ordering::AcqRel), 0);
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&r.body).unwrap(),
                    json!({"tag":format!("v{v}")})
                );
                if mode == "interrupted" {
                    offer("downloading").cut_after(5)
                } else {
                    offer("downloading")
                }
            }
            ("GET", "/admin/api/update") if !installed => offer("available"),
            ("GET", "/admin/api/update") if mode == "install_error" => offer("error"),
            ("GET", "/admin/api/update") => match trace.polls.fetch_add(1, Ordering::AcqRel) {
                0 => offer("ready"),
                1 => TestResponse::json(
                    503,
                    r#"{"error_code":"UNAVAILABLE","message":"Restarting"}"#,
                ),
                _ => reply(
                    json!({"state":"checking","current_version":if mode=="wrong"{"1.0.0"}else{v},"channel":"beta"}),
                ),
            },
            _ => panic!("unexpected route {}", r.path),
        }
    });
    let client = RemoteClient::new(&server.url, "not-an-admin-secret")
        .unwrap()
        .with_library_id("live")
        .unwrap();
    (server, client, calls)
}

#[test]
fn server_update_polls_through_restart_and_completes_a_deferred_migration_once() {
    let (_server, client, calls) = fixture("ok");
    assert_eq!(
        client.server_update(true).unwrap().state,
        UpdateState::Checking
    );
    let plan = client.server_update(false).unwrap().plan().unwrap();
    let mut stages = vec![];
    let receipt = client
        .follow_release(&plan, || true, &mut |s| stages.push(s), || {})
        .unwrap();
    assert_eq!(receipt.schema, 9);
    assert_eq!(receipt.version, plan.tag);
    assert_eq!(calls.installs.load(Ordering::Acquire), 1);
    assert_eq!(calls.starts.load(Ordering::Acquire), 1);
    assert!(stages.contains(&Stage::Restarting) && stages.contains(&Stage::Reconnecting));
    assert!(stages.contains(&Stage::Migrating { done: 3, total: 8 }));
}

#[test]
fn server_update_observes_startup_after_losing_the_install_reply() {
    let (_server, client, calls) = fixture("interrupted");
    let plan = client.server_update(false).unwrap().plan().unwrap();
    let mut stages = vec![];
    let receipt = client
        .follow_release(&plan, || true, &mut |s| stages.push(s), || {})
        .unwrap();
    assert_eq!(receipt.schema, 9);
    assert!(stages.contains(&Stage::Migrating { done: 4, total: 9 }));
    assert_eq!(calls.installs.load(Ordering::Acquire), 1);
}

#[test]
fn server_update_does_not_replay_failed_install_or_completed_migration() {
    for mode in ["install_error", "already"] {
        let (_server, client, calls) = fixture(mode);
        let plan = client.server_update(false).unwrap().plan().unwrap();
        let result = client.follow_release(&plan, || true, &mut |_| {}, || {});
        if mode == "install_error" {
            assert!(matches!(result, Err(UpgradeError::InstallFailed)));
        } else {
            assert_eq!(result.unwrap().schema, 9);
        }
        assert_eq!(calls.installs.load(Ordering::Acquire), 1);
        assert_eq!(calls.starts.load(Ordering::Acquire), 0);
    }
}

#[test]
fn server_update_detaching_during_identity_check_prevents_migration() {
    let (_server, client, calls) = fixture("ok");
    assert!(matches!(
        client.migration_action_if("start", true, || false),
        Err(RemoteError::Cancelled)
    ));
    assert_eq!(calls.starts.load(Ordering::Acquire), 0);
}

#[test]
fn server_update_never_installs_without_permission_or_with_a_stale_offer() {
    for mode in ["external", "forbidden", "indexing", "changed", "detached"] {
        let (_server, client, calls) = fixture(mode);
        let mut plan = client.update_status().unwrap().plan().unwrap();
        if mode == "changed" {
            plan.tag = "v9.9.9".into();
        }
        assert!(
            client
                .follow_release(&plan, || mode != "detached", &mut |_| {}, || {})
                .is_err()
        );
        assert_eq!(calls.installs.load(Ordering::Acquire), 0);
        assert_eq!(calls.starts.load(Ordering::Acquire), 0);
    }
}

#[test]
fn server_update_cannot_start_migration_on_another_host_or_override_a_pause() {
    for mode in ["different", "wrong", "paused"] {
        let (_server, client, calls) = fixture(mode);
        let plan = client.server_update(false).unwrap().plan().unwrap();
        let err = client
            .follow_release(&plan, || true, &mut |_| {}, || {})
            .unwrap_err();
        assert!(
            matches!(
                err,
                UpgradeError::UnexpectedVersion
                    | UpgradeError::UnverifiedLibrary
                    | UpgradeError::MigrationStopped(MigrationState::Paused)
            ),
            "{err:?}"
        );
        assert_eq!(calls.installs.load(Ordering::Acquire), 1);
        assert_eq!(calls.starts.load(Ordering::Acquire), 0);
    }
}
