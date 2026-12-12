// app/audiolib-desktop/src/agent_control_tests.rs
//! Real local transport with an isolated desktop, event loop and library.
use super::*;
use serde_json::{Value, json};

#[test]
fn desktop_agent_source_bound_actions() {
    isolated("agent_control::child_actions");
}
fn request(f: &Fixture, value: Value) -> Value {
    let task = std::thread::spawn(move || audiolib_ipc::request(value).unwrap());
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let join = std::thread::spawn(move || {
        let reply = task.join();
        flag.store(true, Ordering::Release);
        reply.unwrap()
    });
    wait_for(&f.ui, move |_| done.load(Ordering::Acquire));
    join.join().unwrap()
}

#[test]
#[ignore = "isolated desktop agent worker"]
fn child_actions() {
    let f = fixture();
    let c = f.controller.clone();
    let guard = audiolib_ipc::start_server(Arc::new(move |msg| c.ipc(msg))).unwrap();
    let context = request(&f, json!({"command":"agent","action":"context"}));
    assert_eq!(context["success"], true, "{context}");
    let key = context["data"]["source_key"].as_str().unwrap();
    let old = active_id(&f.ui);
    let wrong = request(
        &f,
        json!({"command":"agent","action":"show","source_key":"other","query":["wind"]}),
    );
    assert_eq!(wrong["success"], false);
    assert_eq!(old, active_id(&f.ui));
    let opened = request(
        &f,
        json!({"command":"agent","action":"show","source_key":key,"query":["wind"]}),
    );
    assert_eq!(opened["success"], true, "{opened}");
    let c = f.controller.clone();
    wait_for(&f.ui, move |ui| {
        ui.get_rows().row_count() == 1 && !ui.get_searching() && fully_published(&c)
    });
    assert_ne!(old, active_id(&f.ui));
    let file = f
        .provider
        .search(&SearchRequest {
            query: "wind".into(),
            ..Default::default()
        })
        .unwrap()
        .results
        .remove(0);
    let reference = audiolib_ipc::asset_ref(key, &file);
    let selected = request(
        &f,
        json!({"command":"agent","action":"select","asset_ref":reference,"source_key":key}),
    );
    assert_eq!(selected["success"], true, "{selected}");
    let c = f.controller.clone();
    let id = file.id;
    wait_for(&f.ui, move |_| {
        c.selected
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|item| item.id == id)
    });
    let batch = BatchMetadataRequest {
        ids: vec![id],
        patch: MetadataPatch {
            favorite: Some(true),
            ..Default::default()
        },
        ..Default::default()
    };
    let response = request(
        &f,
        json!({"command":"agent","action":"edit","source_key":key,"refs":[reference],"request":batch}),
    );
    assert_eq!(response["success"], true, "{response}");
    let c = f.controller.clone();
    wait_for(&f.ui, move |_| !c.library_busy.load(Ordering::Acquire));
    let state = request(
        &f,
        json!({"command":"agent","action":"job","job_id":response["data"]["job_id"]}),
    );
    assert_eq!(state["data"]["status"], "done", "{state}");
    assert!(f.provider.get_audio(id).unwrap().favorite);
    drop(guard);
    finish(&f);
}
