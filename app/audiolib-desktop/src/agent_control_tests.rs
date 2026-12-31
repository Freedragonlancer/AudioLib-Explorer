// app/audiolib-desktop/src/agent_control_tests.rs
//! Real local transport with an isolated desktop, event loop and library.
use super::*;
use serde_json::{Value, json};

#[test]
fn rating_editor_persists_folder_album_and_clear() {
    isolated("agent_control::child_rating");
}

#[test]
#[ignore = "isolated desktop and library"]
fn child_rating() {
    use audiolib_core::ratings::Kind;
    let f = fixture();
    wait_for(&f.ui, |ui| ui.get_ratings_epoch() != 0);
    let folder = f.provider.folders(None).unwrap().remove(0);
    let album = f
        .provider
        .album_facets(&SearchRequest::default())
        .unwrap()
        .remove(0)
        .album;
    for (is_album, id, identity, score) in [
        (false, folder.id, folder.path.as_str(), "0.0"),
        (true, album.id, album.name.as_str(), "8.7"),
        (true, album.id, album.name.as_str(), ""),
    ] {
        let epoch = f.ui.get_ratings_epoch();
        let key = slint::SharedString::from(id.to_string());
        f.ui.invoke_edit_rating(is_album, key.clone(), identity.into(), identity.into());
        if score.is_empty() {
            assert_eq!(f.ui.get_rating_input(), "8.7");
        } else {
            f.ui.set_rating_input("10.1".into());
            f.ui.invoke_save_rating(false);
            assert_eq!(f.ui.get_ratings_epoch(), epoch);
            assert!(!f.ui.get_library_busy());
            f.ui.set_rating_input(score.into());
        }
        f.ui.invoke_save_rating(score.is_empty());
        wait_for(&f.ui, move |ui| {
            !ui.get_library_busy() && ui.get_ratings_epoch() != epoch
        });
        assert_eq!(
            f.ui.invoke_rating_text(is_album, key, f.ui.get_ratings_epoch()),
            score
        );
    }
    let ratings = f.provider.ratings().unwrap();
    assert_eq!(ratings.score(Kind::Folder, folder.id), Some(0.0));
    assert_eq!(ratings.score(Kind::Album, album.id), None);
    // An incoming library can have the same folder ID. During the handoff the
    // old value must disappear immediately, even before the next read completes.
    let id = slint::SharedString::from(folder.id.to_string());
    let epoch = f.ui.get_ratings_epoch();
    assert_eq!(f.ui.invoke_rating_text(false, id.clone(), epoch), "0.0");
    f.controller.reset_library_view(&f.ui, true, false);
    assert_eq!(f.ui.get_ratings_epoch(), 0);
    assert!(f.ui.invoke_rating_text(false, id, epoch).is_empty());
    finish(&f);
}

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
    assert_eq!(context["data"]["active_view"], "text");
    assert!(context["data"]["similarity"].is_null());
    f.ui.invoke_timbre_action(0, 0);
    f.ui.invoke_timbre_action(30, 2);
    f.ui.set_match_filter_draft(crate::MatchFilterInput {
        favorites: true,
        ..Default::default()
    });
    f.ui.invoke_match_filter_applied(false);
    let sound = request(&f, json!({"command":"agent","action":"context"}));
    assert_eq!(sound["data"]["active_view"], "similarity");
    assert_eq!(sound["data"]["similarity"]["channel"], "auto");
    assert_eq!(
        sound["data"]["similarity"]["filters"]["favorites_only"],
        true
    );
    assert_eq!(sound["data"]["request"], context["data"]["request"]);
    let key = context["data"]["source_key"].as_str().unwrap();
    let old = active_id(&f.ui);
    let wrong = request(
        &f,
        json!({"command":"agent","action":"show","source_key":"other","query":["wind"]}),
    );
    assert_eq!(wrong["success"], false);
    assert!(f.ui.get_timbre_visible());
    assert_eq!(old, active_id(&f.ui));
    let opened = request(
        &f,
        json!({"command":"agent","action":"show","source_key":key,"query":["wind"]}),
    );
    assert_eq!(opened["success"], true, "{opened}");
    assert!(!f.ui.get_timbre_visible() && f.ui.get_timbre_tab_open());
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
    let folder = f.provider.get_folder(file.folder_id.unwrap()).unwrap();
    // A desktop edit, an IPC overwrite and a desktop clear share the same value.
    let edit_folder = || {
        f.ui.invoke_edit_rating(
            false,
            folder.id.to_string().into(),
            folder.path.as_str().into(),
            folder.name.as_str().into(),
        );
    };
    wait_for(&f.ui, |ui| ui.get_ratings_epoch() != 0);
    edit_folder();
    f.ui.set_rating_input("6.4".into());
    f.ui.invoke_save_rating(false);
    let id = folder.id.to_string();
    wait_for(&f.ui, move |ui| {
        !ui.get_library_busy()
            && ui.invoke_rating_text(false, id.as_str().into(), ui.get_ratings_epoch()) == "6.4"
    });
    let change = json!({"kind":"folder","id":folder.id,"identity":folder.path,"rating":{"set":85}});
    let mut invalid = change.clone();
    invalid["author"] = json!("ai");
    let denied = request(
        &f,
        json!({"command":"agent","action":"rate","source_key":key,"request":invalid}),
    );
    assert_eq!(denied["success"], false, "{denied}");
    let waveforms = f.controller.list_waveforms.generation();
    let accepted = request(
        &f,
        json!({"command":"agent","action":"rate","source_key":key,"request":change}),
    );
    assert_eq!(accepted["success"], true, "{accepted}");
    let c = f.controller.clone();
    let folder_id = folder.id.to_string();
    wait_for(&f.ui, move |ui| {
        !c.library_busy.load(Ordering::Acquire)
            && !ui.get_searching()
            && ui.invoke_rating_text(false, folder_id.as_str().into(), ui.get_ratings_epoch())
                == "8.5"
    });
    let state = request(
        &f,
        json!({"command":"agent","action":"job","job_id":accepted["data"]["job_id"]}),
    );
    assert_eq!(state["data"]["result"]["changed"], true, "{state}");
    assert_eq!(f.controller.list_waveforms.generation(), waveforms);
    edit_folder();
    assert_eq!(f.ui.get_rating_input(), "8.5");
    f.ui.invoke_save_rating(true);
    let id = folder.id.to_string();
    wait_for(&f.ui, move |ui| {
        !ui.get_library_busy()
            && ui
                .invoke_rating_text(false, id.as_str().into(), ui.get_ratings_epoch())
                .is_empty()
    });
    assert_eq!(
        f.provider
            .ratings()
            .unwrap()
            .score(audiolib_core::ratings::Kind::Folder, folder.id),
        None
    );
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
    let wrong_scope = request(
        &f,
        json!({"command":"agent","action":"edit_at","expected_revision":1,"source_key":key,"refs":[reference],"request":batch}),
    );
    assert_eq!(wrong_scope["success"], false);
    assert!(!f.provider.get_audio(id).unwrap().favorite);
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
    let theme = "5dfe0745-42cc-4afa-a76d-390df0830da7";
    for (change, refs) in [
        (
            json!({"action":"create","id":theme,"name":"Wind study"}),
            json!([]),
        ),
        (
            json!({"action":"add","target":{"id":theme},"ids":[id]}),
            json!([reference]),
        ),
    ] {
        let response = request(
            &f,
            json!({"command":"agent","action":"theme","source_key":key,"refs":refs,"request":change}),
        );
        assert_eq!(response["success"], true, "{response}");
        let c = f.controller.clone();
        wait_for(&f.ui, move |_| !c.library_busy.load(Ordering::Acquire));
        let state = request(
            &f,
            json!({"command":"agent","action":"job","job_id":response["data"]["job_id"]}),
        );
        assert_eq!(state["data"]["status"], "done", "{state}");
    }
    wait_for(&f.ui, move |ui| {
        ui.get_design_themes()
            .iter()
            .any(|row| row.id == theme && row.count == "1")
    });
    f.ui.invoke_favorite_labels_requested(id.to_string().into());
    wait_for(&f.ui, move |ui| ui.get_hovered_label_id() == id.to_string());
    let labels = f.ui.get_hovered_label_text();
    assert!(labels.contains("Default") && labels.contains("Wind study"));
    assert_eq!(f.ui.get_theme_stage(), 0);
    f.ui.invoke_theme_open(theme.into(), "Wind study".into());
    wait_for(&f.ui, move |ui| {
        ui.get_design_theme_id() == theme && !ui.get_searching() && ui.get_rows().row_count() == 1
    });
    assert_eq!(f.ui.get_query(), "");
    assert!(
        f.ui.get_search_tasks()
            .iter()
            .any(|row| row.active && row.index_name == "Wind study")
    );
    assert_eq!(f.ui.get_rows().row_data(0).unwrap().id, id.to_string());
    drop(guard);
    finish(&f);
}

#[test]
fn add_all_preserves_waveforms_and_selection_without_a_modal() {
    isolated("agent_control::child_add_all");
}

#[test]
#[ignore = "isolated label preview and owned library"]
fn child_add_all() {
    use audiolib_core::design_theme::DEFAULT_THEME;
    let f = fixture();
    search(&f, "gore", 3);
    let ui = &f.ui;
    let c = &f.controller;
    let rows = ui.get_rows();
    let target = rows.row_data(1).unwrap().id;
    let id = target.parse::<i64>().unwrap();
    c.select_id(id, false);
    wait_for(ui, move |ui| ui.get_selected_id() == target);
    ui.set_edit_notes("uncommitted".into());
    ui.set_metadata_dirty(true);
    c.capture_metadata(ui);
    c.list_waveforms.suspend();
    c.list_waveforms.invalidate();
    let model = rows
        .as_any()
        .downcast_ref::<result_rows::ResultModel>()
        .unwrap();
    for (index, row) in rows.iter().enumerate() {
        model.set_waveform(
            index,
            row.id.parse().unwrap(),
            ListWaveformCell::Ready(
                audiolib_core::ListWaveform::new(64, [-8192, 8192].repeat(128)).unwrap(),
            ),
        );
    }
    let mut expected = rows.iter().collect::<Vec<_>>();
    let generation = c.search_generation.load(Ordering::Acquire);
    let add_all = || {
        ui.set_theme_stage(1);
        ui.invoke_theme_apply(
            1,
            "results".into(),
            "".into(),
            DEFAULT_THEME.into(),
            "Default".into(),
            false,
        );
        assert!(ui.get_theme_counting());
        assert!(!ui.get_library_busy() && !ui.get_background_blocked());
    };
    add_all();
    ui.invoke_theme_cancel();
    assert!(!ui.get_theme_counting());
    assert!(ui.get_label_notice().is_empty());
    assert!(!f.provider.get_audio(id).unwrap().favorite);
    add_all();
    wait_for(ui, |ui| {
        assert!(!ui.get_library_busy() && !ui.get_background_blocked());
        !ui.get_label_notice().is_empty() && !ui.get_theme_counting()
    });
    for row in &mut expected {
        row.favorite = true;
    }
    assert_eq!(rows, ui.get_rows());
    assert_eq!(rows.iter().collect::<Vec<_>>(), expected);
    assert_eq!(ui.get_selected_row(), 1);
    assert!(ui.get_edit_favorite() && ui.get_metadata_dirty());
    assert_eq!(ui.get_edit_notes(), "uncommitted");
    assert!(f.provider.get_audio(id).unwrap().notes.is_empty());
    assert_eq!(f.provider.design_themes(None).unwrap()[0].count, 3);
    let added = ui.get_label_notice();
    add_all();
    wait_for(ui, move |ui| {
        !ui.get_label_notice().is_empty() && ui.get_label_notice() != added
    });
    assert_eq!(c.search_generation.load(Ordering::Acquire), generation);
    assert_eq!(rows.iter().collect::<Vec<_>>(), expected);
    c.list_waveforms.resume();
    finish(&f);
}

#[test]
fn design_theme_bulk_confirmation_and_selection() {
    isolated("agent_control::child_bulk");
}

#[test]
#[ignore = "isolated desktop and library"]
fn child_bulk() {
    let f = fixture();
    {
        let mut table = f.controller.audio_table.lock().unwrap();
        table.pagination_enabled = true;
        table.page_size = 50;
    }
    f.ui.set_pagination_enabled(true);
    f.ui.set_result_page_size(50);
    let conn = rusqlite::Connection::open(f.provider.database_path()).unwrap();
    audiolib_db::register_library_functions(&conn).unwrap();
    conn.execute_batch("WITH RECURSIVE rows(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM rows WHERE i<201)
        INSERT INTO audio_files(id,file_path,path_key,filename,duration) SELECT 1000+i,'rain'||i||'.wav','rain'||i||'.wav','rain'||i||'.wav',i FROM rows;").unwrap();
    drop(conn);
    let theme = "b95450df-6077-482a-9402-9584979640df";
    f.provider
        .change_theme(&audiolib_core::design_theme::ThemeChange::Create {
            id: theme.into(),
            name: "Rain".into(),
        })
        .unwrap();
    f.ui.set_duration_min("1".into());
    f.controller.request_navigation_search(&f.ui, true, true);
    let c = f.controller.clone();
    wait_for(&f.ui, move |ui| {
        !ui.get_searching() && ui.get_rows().row_count() > 0 && fully_published(&c)
    });
    *f.controller.multi_selection.lock().unwrap() = [1001, 1201].into_iter().collect();
    f.ui.invoke_theme_apply(
        1,
        "selection".into(),
        "".into(),
        theme.into(),
        "Rain".into(),
        false,
    );
    let c = f.controller.clone();
    wait_for(&f.ui, move |ui| {
        !ui.get_label_notice().is_empty() && !ui.get_searching() && fully_published(&c)
    });
    assert_eq!(f.provider.design_themes(None).unwrap()[1].count, 2);
    let preview = || {
        f.ui.invoke_theme_apply(
            1,
            "results".into(),
            "".into(),
            theme.into(),
            "Rain".into(),
            false,
        );
        wait_for(&f.ui, |ui| ui.get_theme_stage() == 6);
        assert!(f.ui.get_theme_preview_detail().contains("201"));
        assert!(f.ui.get_theme_preview().contains("199"));
    };
    preview();
    f.ui.invoke_theme_cancel();
    f.ui.set_theme_stage(0);
    assert_eq!(f.provider.design_themes(None).unwrap()[1].count, 2);
    preview();
    let generation = f.controller.search_generation.load(Ordering::Acquire);
    let rows = f.ui.get_rows();
    assert!(rows.row_count() < 201, "exercise a match outside the page");
    f.ui.invoke_theme_apply(6, "results".into(), "".into(), "".into(), "".into(), false);
    assert!(!f.ui.get_library_busy());
    wait_for(&f.ui, |ui| {
        !ui.get_label_notice().is_empty() && ui.get_rows().iter().all(|row| row.favorite)
    });
    assert_eq!(rows, f.ui.get_rows());
    assert_eq!(
        f.controller.search_generation.load(Ordering::Acquire),
        generation
    );
    assert_eq!(f.provider.design_themes(None).unwrap()[1].count, 201);
    finish(&f);
}

#[test]
fn design_theme_default_reuses_its_tab() {
    isolated("agent_control::child_default_theme");
}

#[test]
#[ignore = "isolated desktop and library"]
fn child_default_theme() {
    use audiolib_core::design_theme::{DEFAULT_THEME, ThemeChange, ThemeTarget};
    let f = fixture();
    let original = active_id(&f.ui);
    let first = f
        .provider
        .search(&SearchRequest::default())
        .unwrap()
        .results[0]
        .id;
    f.provider
        .update_metadata(
            first,
            &MetadataPatch {
                favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
    let custom = "fd3137bc-ae62-44d1-b8d1-577fe9cc9220";
    f.provider
        .change_theme(&ThemeChange::Add {
            target: ThemeTarget {
                id: custom.into(),
                create_name: Some("Room".into()),
            },
            ids: vec![first],
        })
        .unwrap();
    f.ui.set_library_sidebar_page(1);
    f.ui.set_favorites_category(1);
    f.ui.invoke_open_design_themes();
    wait_for(&f.ui, |ui| {
        ui.get_design_theme_id() == DEFAULT_THEME
            && ui.get_design_theme_title() == "Default"
            && !ui.get_searching()
            && !ui.get_task_restoring()
            && ui.get_rows().row_count() == 1
    });
    let default_tab = active_id(&f.ui);
    assert_ne!(default_tab, original);
    assert_eq!(f.ui.get_favorites_category(), 0);
    assert_eq!(
        f.ui.get_design_themes().row_data(0).unwrap().id,
        DEFAULT_THEME
    );
    f.ui.invoke_theme_open(custom.into(), "Room".into());
    wait_for(&f.ui, move |ui| {
        ui.get_design_theme_id() == custom && !ui.get_searching() && !ui.get_task_restoring()
    });
    f.ui.invoke_open_design_themes();
    wait_for(&f.ui, |ui| {
        ui.get_design_theme_id() == DEFAULT_THEME && !ui.get_searching() && !ui.get_task_restoring()
    });
    assert_eq!(active_id(&f.ui), default_tab);
    f.ui.invoke_open_design_themes();
    assert_eq!(f.ui.get_search_tasks().row_count(), 3);
    assert_eq!(f.ui.get_rows().row_data(0).unwrap().id, first.to_string());
    finish(&f);
}
