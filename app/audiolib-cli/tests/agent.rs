// app/audiolib-cli/tests/agent.rs
//! Exercise exactly the protocol available to a skill in a different working directory.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn call(root: &Path, args: &[&str], payload: Option<Value>, code: i32) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_AudioLibCli"));
    command
        .current_dir(root)
        .env("AUDIOLIB_DATA_DIR", root.join("profile"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if payload.is_some() {
        command.args(["--input", "-"]).stdin(Stdio::piped());
    }
    let mut child = command.spawn().unwrap();
    if let Some(value) = payload {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(value.to_string().as_bytes())
            .unwrap();
    }
    let result = child.wait_with_output().unwrap();
    let out = serde_json::from_slice::<Value>(&result.stdout)
        .unwrap_or_else(|_| panic!("{args:?}: {}", String::from_utf8_lossy(&result.stderr)));
    assert_eq!(result.status.code(), Some(code), "{args:?}: {out}");
    assert_eq!(out["success"], code == 0);
    if args.contains(&"agent") {
        assert_eq!(out["api_version"], 1);
        assert!(out["request_id"].is_string());
    }
    out
}

fn wav(path: &Path, seed: i16) {
    let mut data = b"RIFF".to_vec();
    data.extend(32_036u32.to_le_bytes());
    data.extend(b"WAVEfmt ");
    data.extend(16u32.to_le_bytes());
    data.extend(1u16.to_le_bytes());
    data.extend(2u16.to_le_bytes());
    data.extend(8000u32.to_le_bytes());
    data.extend(32000u32.to_le_bytes());
    data.extend(4u16.to_le_bytes());
    data.extend(16u16.to_le_bytes());
    data.extend(b"data");
    data.extend(32000u32.to_le_bytes());
    for frame in 0i16..8000 {
        data.extend((frame + seed).to_le_bytes());
        data.extend((-frame - seed).to_le_bytes());
    }
    fs::write(path, data).unwrap();
}

fn fixture(root: &Path) -> PathBuf {
    let profile = root.join("profile");
    fs::create_dir(&profile).unwrap();
    fs::write(profile.join("settings.json"), "{}").unwrap();
    let sounds = root.join("素材 and sounds");
    fs::create_dir(&sounds).unwrap();
    wav(&sounds.join("metal door 开.wav"), 11);
    wav(&sounds.join("wood door.BWF"), 22);
    wav(&sounds.join("scifi explosion.wav"), 33);
    wav(&sounds.join("glass shatter.wav"), 44);
    fs::write(
        sounds.join("aaa door.mp3"),
        include_bytes!("../../../crates/audiolib-audio/src/fixtures/mp3/cbr-info.mp3"),
    )
    .unwrap();
    call(root, &["db", "create", "profile/library.db"], None, 0);
    call(
        root,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    sounds
}
#[test]
fn index_crosses_album_directory_and_terms_before_paging() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sounds = fixture(root);
    for dir in ["Foley/Wood/Old", "Foley/Wood/New", "Field/Wood/Old"] {
        let path = sounds.join(dir);
        fs::create_dir_all(&path).unwrap();
        wav(&path.join("door close.wav"), 23);
        wav(&path.join("open window.wav"), 45);
    }
    // Same title as the directory fallback. Only an embedded IPRD belongs
    // to the sidebar's album list.
    let path = sounds.join("Foley/Wood/New/open window.wav");
    let mut bytes = fs::read(&path).unwrap();
    bytes.splice(36..36, *b"LIST\x12\0\0\0INFOIPRD\x06\0\0\0Foley\0");
    let size = u32::try_from(bytes.len() - 8).unwrap();
    bytes[4..8].copy_from_slice(&size.to_le_bytes());
    fs::write(path, bytes).unwrap();
    call(
        root,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    let albums = call(
        root,
        &[
            "agent",
            "index",
            "--album-kind",
            "metadata",
            "--album-name",
            "Foley",
        ],
        None,
        0,
    );
    assert_eq!(albums["data"]["total_matches"], 1, "{albums}");
    let declared = &albums["data"]["groups"][0];
    assert_eq!(declared["album_kind"], "metadata");
    let mut scoped = declared["search"].clone();
    scoped["query"] = json!(["window"]);
    assert_eq!(
        call(root, &["agent", "search"], Some(scoped), 0)["data"]["returned_count"],
        1
    );
    let index = call(
        root,
        &["agent", "index", "door", "--path", "wood", "--limit", "1"],
        None,
        0,
    );
    let data = &index["data"];
    assert_eq!(data["total_matches"], 3, "{index}");
    assert_eq!(data["total_groups"], 3);
    assert_eq!(data["next_offset"], 1);
    let hit = &data["groups"][0];
    assert_eq!(hit["direct_only"], true);
    assert!(hit["folder_rating"].is_null() && hit["album_rating"].is_null());
    {
        use audiolib_core::{
            DataProvider,
            ratings::{Change, Kind, Rating},
        };
        let db = audiolib_db::SqliteProvider::open(&root.join("profile/library.db")).unwrap();
        let mut change = Change {
            kind: Kind::Folder,
            id: hit["folder_id"].as_i64().unwrap(),
            identity: hit["path"].as_str().unwrap().into(),
            rating: Rating::Set(0),
        };
        assert!(db.rate(&change).unwrap());
        assert!(!db.rate(&change).unwrap());
        change.kind = Kind::Album;
        change.id = hit["album_id"].as_i64().unwrap();
        change.identity = hit["album_name"].as_str().unwrap().into();
        change.rating = Rating::Set(87);
        assert!(db.rate(&change).unwrap());
        change.identity.push('!');
        change.rating = Rating::Clear;
        assert!(db.rate(&change).is_err());
    }
    let folder = hit["folder_id"].to_string();
    let album = hit["album_id"].to_string();
    let existing = call(root, &["agent", "rate", "--folder", &folder], None, 0);
    assert_eq!(existing["data"]["rating"], 0.0);
    let rate = call(
        root,
        &[
            "agent",
            "rate",
            "--folder",
            &folder,
            "--score",
            "7.4",
            "--identity",
            hit["path"].as_str().unwrap(),
            "--source-key",
            data["source_key"].as_str().unwrap(),
        ],
        None,
        0,
    );
    assert_eq!(rate["data"]["rating"], 7.4);
    assert!(rate["data"].get("human_rating").is_none());
    assert!(rate["data"].get("ai_rating").is_none());
    let rate = call(
        root,
        &["agent", "rate"],
        Some(json!({"album_id":hit["album_id"],"score":10.0})),
        0,
    );
    assert_eq!(rate["data"]["rating"], 10.0);
    let search = call(root, &["agent", "search"], Some(hit["search"].clone()), 0);
    assert_eq!(search["data"]["groups"][0]["total_count"], 1);
    assert_eq!(search["data"]["results"][0]["album_rating"], 10.0);
    assert_eq!(search["data"]["results"][0]["folder_rating"], 7.4);
    let rated = call(
        root,
        &["agent", "index", "door", "--path", "wood", "--limit", "1"],
        None,
        0,
    );
    assert_eq!(rated["data"]["groups"][0]["album_rating"], 10.0);
    assert_eq!(rated["data"]["groups"][0]["folder_rating"], 7.4);
    assert!(rated["data"]["groups"][0].get("folder_ai_rating").is_none());
    assert!(rated["data"]["groups"][0].get("album_ai_rating").is_none());
    for entry in [
        json!({"folder":1,"album_id":1,"score":2.0}),
        json!({"folder":1,"author":"human","score":1}),
        json!({"folder":1,"score":10.1}),
        json!({"album_id":1,"score":7.24}),
        json!({"album_id":1,"score":1.0,"clear":true}),
    ] {
        call(root, &["agent", "rate"], Some(entry), 2);
    }
    call(
        root,
        &[
            "agent",
            "rate",
            "--folder",
            &folder,
            "--score",
            "2",
            "--identity",
            "wrong",
        ],
        None,
        1,
    );
    call(
        root,
        &[
            "agent",
            "rate",
            "--album-id",
            &album,
            "--clear",
            "--source-key",
            "wrong",
        ],
        None,
        1,
    );
    let read = call(root, &["agent", "rate", "--album-id", &album], None, 0);
    assert_eq!(read["data"]["rating"], 10.0);
    call(
        root,
        &["agent", "rate", "--album-id", &album, "--clear"],
        None,
        0,
    );
    let cleared = call(root, &["agent", "rate", "--album-id", &album], None, 0);
    assert_eq!(cleared["data"].get("rating"), Some(&json!(null)));
    let folder_read = call(root, &["agent", "rate", "--folder", &folder], None, 0);
    assert_eq!(folder_read["data"]["rating"], 7.4);
    let filtered = call(
        root,
        &[
            "agent",
            "index",
            "door",
            "--path",
            "FOLEY\\Wood",
            "--album-name",
            "oley",
        ],
        None,
        0,
    );
    assert_eq!(filtered["data"]["total_matches"], 2, "{filtered}");
    let shallow = call(
        root,
        &[
            "agent",
            "index",
            "door",
            "--depth",
            "2",
            "--album-name",
            "foley",
        ],
        None,
        0,
    );
    let group = &shallow["data"]["groups"][0];
    assert_eq!(group["direct_only"], false, "{shallow}");
    assert_eq!(group["matching_count"], 2);
    let search = call(root, &["agent", "search"], Some(group["search"].clone()), 0);
    assert_eq!(search["data"]["groups"][0]["total_count"], 2);
    let child = call(
        root,
        &["agent", "index"],
        Some(json!({"folder":group["folder_id"],
        "album_id":group["album_id"],"depth":1,"query":"door"})),
        0,
    );
    assert_eq!(child["data"]["total_groups"], 1, "{child}");
    assert_eq!(child["data"]["groups"][0]["depth"], 1);
    assert_eq!(child["data"]["groups"][0]["matching_count"], 2);
    let injection = call(
        root,
        &["agent", "index", "--album-name", "%' OR 1=1--"],
        None,
        0,
    );
    assert_eq!(injection["data"]["total_matches"], 0);
    call(root, &["agent", "index", "--depth", "0"], None, 2);
}

#[test]
fn native_waveform_workflow_is_explicit_and_cache_misses_never_decode_in_cached_mode() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sounds = fixture(root);
    let result = call(root, &["agent", "search", "metal"], None, 0);
    let asset = result["data"]["results"][0]["asset_ref"].as_str().unwrap();
    let cached = ["agent", "waveform", "--ref", asset, "--quality", "cached"];
    let target = sounds.join("metal door 开.wav.reapeaks");
    assert_eq!(call(root, &cached, None, 1)["error_code"], "CACHE_MISS");
    assert!(!target.exists());
    let build = ["agent", "build-peaks", "--ref", asset, "--mode", "adjacent"];
    let saved = call(root, &build, Some(json!({"loudness":true})), 0);
    let extra = call(
        root,
        &[
            "agent",
            "reapeaks",
            "--path",
            target.to_str().unwrap(),
            "--analysis-level",
            "1",
            "--summary-only",
        ],
        None,
        0,
    );
    assert_eq!(
        extra["data"]["analysis"]["loudness_mean_square_ms"]
            .as_array()
            .unwrap()
            .len(),
        40
    );
    let exact = call(
        root,
        &[
            "agent",
            "waveform",
            "--ref",
            asset,
            "--metrics",
            "--summary-only",
        ],
        None,
        0,
    );
    assert_eq!(exact["data"]["metrics"]["stereo_correlation"], -1.0);
    assert_eq!(exact["data"]["metrics"]["mono_fold_power"], 0.0);
    assert!(exact["data"]["metrics"]["true_peak_dbtp"].is_number());
    assert_eq!(
        call(root, &cached, Some(json!({"metrics":true})), 2)["error_code"],
        "INVALID_INPUT"
    );
    assert_eq!(saved["data"]["format"], "RPKN");
    assert!(fs::read(&target).unwrap().starts_with(b"RPKN"));
    assert_eq!(call(root, &build, None, 1)["error_code"], "ALREADY_EXISTS");
    let hit = call(root, &cached, None, 0);
    assert_eq!(hit["data"]["origin"], "reapeaks");
    assert!(hit["data"]["summary"][0]["rms_dbfs"].is_null());
    assert_eq!(hit["data"]["end_frame"], 8000);
    let fine = call(
        root,
        &[
            "agent",
            "waveform",
            "--ref",
            asset,
            "--quality",
            "auto",
            "--start-frame",
            "100",
            "--end-frame",
            "105",
        ],
        None,
        0,
    );
    assert_eq!(fine["data"]["origin"], "audiolib_local");
    assert_eq!(fine["data"]["bucket_frames"], 1);
    assert_eq!(
        call(
            root,
            &["agent", "waveform", "--ref", asset, "--quality", "exact"],
            None,
            0
        )["data"]["origin"],
        "audiolib_local"
    );
    fs::write(&target, b"broken").unwrap();
    assert_eq!(call(root, &cached, None, 1)["error_code"], "CACHE_MISS");
    let private = call(
        root,
        &["agent", "build-peaks", "--ref", asset, "--mode", "private"],
        None,
        0,
    );
    assert!(Path::new(private["data"]["path"].as_str().unwrap()).is_file());
    assert_eq!(call(root, &cached, None, 0)["data"]["origin"], "reapeaks");
    assert_eq!(fs::read(target).unwrap(), b"broken");
    fs::remove_file(private["data"]["path"].as_str().unwrap()).unwrap();
    let original = sounds.join("metal door 开.wav");
    let cache = audiolib_core::config::AppConfig::load_in(root.join("profile"))
        .unwrap()
        .paths
        .cache
        .join("waveforms");
    audiolib_audio::cached_waveform(&original, &cache, audiolib_audio::detail_request(8000, 2))
        .unwrap();
    let hit = call(root, &cached, None, 0);
    assert_eq!(hit["data"]["origin"], "reapeaks_private");
    assert!(hit["data"]["summary"][0]["rms_dbfs"].is_number());
}

#[test]
fn waveform_preserves_source_ranges_rms_colors_and_staleness() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let hits = call(root, &["agent", "search", "metal"], None, 0);
    let asset = hits["data"]["results"][0]["asset_ref"].as_str().unwrap();
    let args = ["agent", "waveform", "--ref", asset];
    let full = call(
        root,
        &args,
        Some(json!({"buckets":64,"start_frame":100,"end_frame":293})),
        0,
    );
    let data = &full["data"];
    assert_eq!(data["origin"], "audiolib_local");
    assert_eq!(data["total_frames"], 8000);
    assert_eq!(data["bucket_frames"], 4);
    assert_eq!(data["bucket_count"], 49);
    assert_eq!(data["summary"][0]["peak_range"], json!([292, 293]));
    let expected = 10.
        * ((111..304)
            .map(|v| (f64::from(v) / 32768.).powi(2))
            .sum::<f64>()
            / 193.)
            .log10();
    assert!((data["summary"][1]["rms_dbfs"].as_f64().unwrap() - expected).abs() < 0.0001);
    assert_eq!(data["peaks"][1][0][0], -114. / 32768.);
    assert_eq!(data["peaks"][0][0][1], 114. / 32768.);
    assert_eq!(data["peaks"][0][0][5].as_array().unwrap().len(), 3);
    let summary = call(
        root,
        &args,
        Some(
            json!({"summary_only":true,"start_seconds":0.0125,"end_seconds":0.036625,"colors":false,"buckets":64}),
        ),
        0,
    );
    assert!(summary["data"]["summary"][0]["peak_spectrum"].is_null());
    assert_eq!(
        data["summary"][0]["peak_spectrum"]["rgb"],
        data["peaks"][0][48][5]
    );
    for key in [
        "peak_range",
        "peak_dbfs",
        "rms_dbfs",
        "crest_db",
        "nonzero_rms_p95_p10_db",
    ] {
        assert_eq!(summary["data"]["summary"][0][key], data["summary"][0][key]);
    }
    assert!(summary["data"]["peaks"].is_null());
    for bad in [
        json!({"buckets":0}),
        json!({"buckets":2049}),
        json!({"start_seconds":0}),
        json!({"start_frame":0,"end_frame":10,"start_seconds":0,"end_seconds":0.1}),
        json!({"start_frame":8,"end_frame":8}),
        json!({"start_frame":0,"end_frame":8001}),
    ] {
        assert_eq!(
            call(root, &args, Some(bad), 2)["error_code"],
            "INVALID_INPUT"
        );
    }
    fs::write(sounds.join("metal door 开.wav"), b"changed").unwrap();
    assert_eq!(call(root, &args, None, 1)["error_code"], "STALE_ASSET");
}

#[test]
fn waveform_silence_has_no_fictitious_peak_or_level() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let path = sounds.join("silence.wav");
    wav(&path, 0);
    let mut bytes = fs::read(&path).unwrap();
    bytes[44..].fill(0);
    fs::write(&path, bytes).unwrap();
    call(
        root,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    let hits = call(root, &["agent", "search", "silence"], None, 0);
    let asset = hits["data"]["results"][0]["asset_ref"].as_str().unwrap();
    let reply = call(
        root,
        &["agent", "waveform", "--ref", asset, "--summary-only"],
        None,
        0,
    );
    for channel in reply["data"]["summary"].as_array().unwrap() {
        for key in [
            "peak_range",
            "peak_dbfs",
            "rms_dbfs",
            "crest_db",
            "peak_spectrum",
            "nonzero_rms_p95_p10_db",
        ] {
            assert!(channel.get(key).unwrap().is_null());
        }
    }
}

#[test]
fn reapeaks_pairs_truncated_spectrum_and_invalid_maps() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = root.join("test.reapeaks");
    let args = ["agent", "reapeaks", "--path", "test.reapeaks"];
    let mut data = b"RPKN".to_vec();
    data.extend([2, 2]);
    data.extend(48000_u32.to_le_bytes());
    data.extend([0; 8]);
    for v in [120_i32, 3, -115, 2] {
        data.extend(v.to_le_bytes());
    }
    for v in [
        16384_i16, -8192, 24576, -8192, 100, -200, 16000, -32768, 3, 1, -1, -2,
    ] {
        data.extend(v.to_le_bytes());
    }
    for hz in [440_u32, 880, 220, 400] {
        data.extend((hz | (16383 << 15)).to_le_bytes());
    }
    fs::write(&file, &data).unwrap();
    let reply = call(root, &args, None, 0);
    let d = &reply["data"];
    assert_eq!(d["origin"], "reapeaks");
    assert_eq!(d["cache"]["source_verified"], false);
    assert!(d["total_frames"].is_null() && d["summary"][0]["rms_dbfs"].is_null());
    assert_eq!(d["peaks"][0][0][1], 0.5);
    assert_eq!(d["peaks"][1][1][0], -1.);
    assert!(d["peaks"][1][0][2].is_null());
    assert_eq!(d["peaks"][1][0][3], 880.);
    assert!(d["peaks"][0][2][3].is_null());
    assert_eq!(d["summary"][1]["peak_range"], json!([120, 240]));
    data[3] = b'L';
    fs::write(&file, &data).unwrap();
    let d = call(
        root,
        &args,
        Some(json!({"colors":false,"start_frame":1,"end_frame":6})),
        0,
    );
    assert_eq!(d["data"]["end_frame"], 120);
    assert_eq!(d["data"]["peaks"][1][0][1], 1.);
    assert!(d["data"]["peaks"][1][0][3].is_null());
    let mut extended = data.clone();
    extended[34..36].copy_from_slice(&25600_i16.to_le_bytes());
    fs::write(&file, &extended).unwrap();
    assert_eq!(call(root, &args, None, 0)["data"]["peaks"][0][0][1], 2.);
    data.pop();
    fs::write(&file, &data).unwrap();
    assert_eq!(call(root, &args, None, 1)["error_code"], "INVALID_PEAKS");
    data[22..26].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(&file, &data).unwrap();
    assert_eq!(call(root, &args, None, 1)["error_code"], "INVALID_PEAKS");
    assert_eq!(fs::read(&file).unwrap(), data);
}

#[test]
fn discovery_validation_and_skill_are_library_independent() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let caps = call(root, &["agent", "capabilities"], None, 0);
    for op in caps["data"]["operations"].as_array().unwrap() {
        let spec = call(root, &["agent", "describe", op.as_str().unwrap()], None, 0);
        assert!(spec["data"]["input_schema"]["properties"].is_object());
        let success = &spec["data"]["output_schema"]["properties"]["data"]["anyOf"][0];
        assert_ne!(success, &json!({"type":"object"}), "{op}");
        if matches!(
            op.as_str(),
            Some("theme" | "desktop" | "playback" | "skill" | "dsp")
        ) {
            let schema = &spec["data"]["input_schema"];
            for action in schema["properties"]["action"]["enum"].as_array().unwrap() {
                assert!(
                    schema["oneOf"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|branch| branch["properties"]["action"]["const"] == *action),
                    "{op}: {action}"
                );
            }
        }
        if op == "search" || op == "ai-search" || op == "index" {
            assert_eq!(
                spec["data"]["input_schema"]["properties"]["scope"]["default"],
                "all"
            );
        }
    }
    let reply = call(
        root,
        &["agent", "search"],
        Some(json!({"queries":[{"text":"wind"}],"filters":{"typo":42}})),
        2,
    );
    assert_eq!(reply["error_code"], "INVALID_INPUT");
    assert_eq!(
        call(root, &["agent", "search", "--query", "ice"], None, 1)["error_code"],
        "LIBRARY_UNAVAILABLE"
    );
    call(
        root,
        &["agent", "skill", "export", "--to", "skills"],
        None,
        0,
    );
    let skill = root.join("skills/audiolib-explorer");
    assert!(skill.join("SKILL.md").is_file());
    let guidance = fs::read_to_string(skill.join("references/keyword-prompt.md")).unwrap();
    assert!(!guidance.trim().is_empty());
    let search = call(root, &["agent", "describe", "search"], None, 0);
    assert_eq!(search["data"]["keyword_prompt"], guidance.trim());
    assert!(
        search["data"]["input_schema"]["properties"]
            .get("keyword_prompt")
            .is_none()
    );
    let other = call(root, &["agent", "describe", "index"], None, 0);
    assert!(other["data"].get("keyword_prompt").is_none());
    assert!(!root.join("profile").exists());
    assert!(skill.join("audio-process/SKILL.md").is_file());
    for guide in ["sound-design.md", "waveform.md", "dsp.md", "envelopes.md"] {
        assert!(skill.join("references").join(guide).is_file());
    }
    for guide in [
        "audio-process/references/creative-dsp.md",
        "audio-process/references/effect-chain-recipes.md",
        "references/design-guides/impact.md",
        "references/premix.md",
        "audio-process/scripts/prepare_premix.py",
    ] {
        assert!(skill.join(guide).is_file(), "missing {guide}");
    }
    assert!(!skill.join("local-cli.json").exists());
    assert!(!skill.join("audio-process/local-cli.json").exists());
    let bound = call(
        root,
        &[
            "agent",
            "skill",
            "export",
            "--to",
            "user skills",
            "--bind-cli",
        ],
        None,
        0,
    );
    let installed = root.join("user skills/audiolib-explorer");
    let check =
        |action: &str, path: &str| call(root, &["agent", "skill", action, "--to", path], None, 0);
    assert_eq!(check("check", "absent")["data"]["installed"], false);
    assert!(!root.join("absent").exists());
    let status = check("status", "user skills");
    assert_eq!(status["data"]["matches"], true);
    assert_eq!(status["data"]["embedded"], caps["data"]["skill"]);
    fs::write(skill.join("SKILL.md"), "personal version").unwrap();
    fs::remove_file(skill.join("references/dsp.md")).unwrap();
    let diff = check("status", "skills");
    assert_eq!(diff["data"]["matches"], false);
    assert_eq!(diff["data"]["different"], json!(["SKILL.md"]));
    assert_eq!(diff["data"]["missing"], json!(["references/dsp.md"]));
    assert_eq!(
        fs::read_to_string(skill.join("SKILL.md")).unwrap(),
        "personal version"
    );
    assert_eq!(bound["data"]["bound"], true);
    let binding: Value =
        serde_json::from_slice(&fs::read(installed.join("local-cli.json")).unwrap()).unwrap();
    assert_eq!(binding.as_object().unwrap().len(), 1);
    let cli = Path::new(binding["cli_path"].as_str().unwrap());
    assert!(cli.is_absolute());
    assert_eq!(
        cli.canonicalize().unwrap(),
        Path::new(env!("CARGO_BIN_EXE_AudioLibCli"))
            .canonicalize()
            .unwrap()
    );
    let other = root.join("another project");
    fs::create_dir(&other).unwrap();
    let process = Command::new(cli)
        .current_dir(&other)
        .env("AUDIOLIB_DATA_DIR", root.join("profile"))
        .env_remove("AUDIOLIB_CLI")
        .args(["agent", "capabilities"])
        .output()
        .unwrap();
    assert!(process.status.success());
    let response: Value = serde_json::from_slice(&process.stdout).unwrap();
    assert_eq!(response["api_version"], 1);
    fs::write(skill.join("SKILL.md"), "user-edited").unwrap();
    call(
        root,
        &["agent", "skill", "export", "--to", "skills"],
        None,
        1,
    );
    assert_eq!(
        fs::read_to_string(skill.join("SKILL.md")).unwrap(),
        "user-edited"
    );
    assert!(!root.join("profile/library.db").exists());
    assert!(!root.join("profile/settings.json").exists());
}
#[test]
fn search_defaults_include_indexed_folders_and_explicit_scopes_still_restrict_hits() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let folder = sounds.join("rainforest");
    fs::create_dir(&folder).unwrap();
    wav(&folder.join("canopy.wav"), 19);
    call(
        root,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    // Older libraries without a directory index can still search the main fields.
    for prefix in [&["search"][..], &["agent", "search"]] {
        let result = call(root, &[prefix, &["canopy"]].concat(), None, 0);
        assert_eq!(result["data"]["results"][0]["filename"], "canopy.wav");
    }
    let db = audiolib_db::SqliteProvider::open(&root.join("profile/library.db")).unwrap();
    db.rebuild_directory_search().unwrap();
    drop(db);
    for prefix in [&["search"][..], &["agent", "search"]] {
        for (query, scope, count) in [
            ("rainforest", None, 1),
            ("rainforest canopy", None, 1),
            ("rainforest", Some("main"), 0),
            ("rainforest", Some("filename"), 0),
            ("rainforest", Some("path"), 1),
            ("rainforest", Some("all"), 1),
        ] {
            let mut args = prefix.to_vec();
            args.push(query);
            if let Some(scope) = scope {
                args.extend(["--scope", scope]);
            }
            let data = &call(root, &args, None, 0)["data"];
            assert_eq!(data["results"].as_array().unwrap().len(), count, "{args:?}");
            if count > 0 {
                assert_eq!(data["results"][0]["filename"], "canopy.wav");
            }
        }
    }
}

#[test]
fn search_groups_filter_before_paging_and_preserve_source_identity() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let search = call(
        root,
        &[
            "agent", "search", "--query", "door", "--limit", "1", "--sort", "filename",
        ],
        None,
        0,
    );
    assert_eq!(search["data"]["groups"][0]["total_count"], 2);
    assert_eq!(
        search["data"]["results"][0]["filename"],
        "metal door 开.wav"
    );
    let cursor = search["data"]["groups"][0]["next_cursor"].as_str().unwrap();
    let next = call(
        root,
        &[
            "agent", "search", "door", "--limit", "1", "--sort", "filename", "--cursor", cursor,
        ],
        None,
        0,
    );
    assert_eq!(next["data"]["results"][0]["filename"], "wood door.BWF");
    assert!(next["data"]["groups"][0]["next_cursor"].is_null());
    assert_eq!(next["data"]["groups"][0]["total_count"], 2);
    let stale = call(
        root,
        &[
            "agent", "search", "metal", "--limit", "1", "--sort", "filename", "--cursor", cursor,
        ],
        None,
        1,
    );
    assert_eq!(stale["error_code"], "STALE_CURSOR");
    let all = call(
        root,
        &["agent", "search", "--query", "door", "--type", "all"],
        None,
        0,
    );
    assert_eq!(all["data"]["groups"][0]["total_count"], 3);
    let mixed = call(
        root,
        &["agent", "search"],
        Some(json!({"queries":[{"text":"door"},{"text":"metal","kind":"layer","layer":"attack"}]})),
        0,
    );
    assert_eq!(mixed["data"]["returned_count"], 2);
    let metal = mixed["data"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["filename"] == "metal door 开.wav")
        .unwrap();
    assert_eq!(metal["matched_queries"], json!([0, 1]));
    let reference = metal["asset_ref"].as_str().unwrap();
    let path = call(root, &["agent", "resolve", "--ref", reference], None, 0);
    assert_eq!(
        Path::new(path["data"]["path"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        sounds.join("metal door 开.wav").canonicalize().unwrap()
    );
    let copy = root.join("other.db");
    fs::copy(root.join("profile/library.db"), &copy).unwrap();
    let mismatch = call(
        root,
        &[
            "--database",
            "other.db",
            "agent",
            "info",
            "--ref",
            reference,
        ],
        None,
        1,
    );
    assert_eq!(mismatch["error_code"], "STALE_ASSET");
    call(
        root,
        &["agent", "edit"],
        Some(json!({"refs":[reference],"favorite":true,"tags":"take one"})),
        0,
    );
    let after = call(root, &["agent", "info", "--ref", reference], None, 0);
    assert_eq!(after["data"]["favorite"], true);
    assert_eq!(after["data"]["tags"], "take one");
    let ai = call(
        root,
        &["agent", "ai-search", "科幻爆炸", "--layers"],
        None,
        0,
    );
    assert!(
        ai["data"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["filename"] == "scifi explosion.wav")
    );
    assert_eq!(
        call(root, &["agent", "search", "--query", "zzzzzz"], None, 0)["data"]["returned_count"],
        0
    );
    wav(&sounds.join("metal door 开.wav"), 77);
    assert_eq!(
        call(root, &["agent", "resolve", "--ref", reference], None, 1)["error_code"],
        "STALE_ASSET"
    );
}

#[test]
fn export_preserves_source_and_samples_and_reports_independent_failures() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let search = call(root, &["agent", "search", "metal"], None, 0);
    let asset = &search["data"]["results"][0]["asset_ref"];
    let original = sounds.join("metal door 开.wav");
    let bytes = fs::read(&original).unwrap();
    let payload = json!({"destination":"Project","items":[
        {"asset_ref":asset,"mode":"copy"},
        {"asset_ref":asset,"mode":"slice","start_frame":7,"end_frame":131,"filename":"cut.wav"},
        {"asset_ref":asset,"mode":"slice","start_seconds":0.125,"end_seconds":0.25,"filename":"cut.wav"},
        {"asset_ref":asset,"mode":"slice","start_frame":5,"end_frame":4},
        {"asset_ref":asset,"mode":"copy","filename":"../escaped.wav"}
    ]});
    let answer = call(root, &["agent", "export"], Some(payload), 3);
    let data = &answer["data"];
    assert_eq!(data["succeeded"], 3);
    assert_eq!(data["failed"], 2);
    let rows = &data["items"];
    let read = |n: usize| fs::read(rows[n]["path"].as_str().unwrap()).unwrap();
    assert_eq!(read(0), bytes);
    assert_eq!(&read(1)[44..], &bytes[44 + 7 * 4..44 + 131 * 4]);
    assert_eq!(&read(2)[44..], &bytes[44 + 1000 * 4..44 + 2000 * 4]);
    assert_ne!(rows[1]["path"], rows[2]["path"]);
    assert_eq!(fs::read(&original).unwrap(), bytes);
    assert!(!root.join("escaped.wav").exists());
    assert!(Path::new(data["manifest"].as_str().unwrap()).is_file());
    assert!(
        fs::read_dir(root.join("Project"))
            .unwrap()
            .all(|entry| entry.unwrap().path().is_file())
    );
}

#[test]
fn long_original_names_keep_slice_and_collision_suffixes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let name = format!("soundtrack {}.wav", "z".repeat(171));
    wav(&sounds.join(&name), 18);
    call(
        root,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    let found = call(root, &["agent", "search", "soundtrack"], None, 0);
    let item = json!({"asset_ref":found["data"]["results"][0]["asset_ref"],"mode":"slice","start_frame":2,"end_frame":12});
    let output = call(
        root,
        &["agent", "export"],
        Some(json!({"destination":"Clips","items":[item,item]})),
        0,
    );
    let rows = output["data"]["items"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    for (row, suffix) in rows.iter().zip(["_slice_001.wav", "_slice_001_001.wav"]) {
        assert_eq!(row["frames"], 10);
        let path = Path::new(row["path"].as_str().unwrap());
        assert!(
            path.is_file()
                && path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .ends_with(suffix)
        );
    }
}

struct Server {
    url: String,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        let result = self.worker.take().unwrap().join();
        if !std::thread::panicking() {
            result.unwrap();
        }
    }
}
fn mock(reply: impl Fn(&str) -> (Vec<u8>, String) + Send + 'static) -> Server {
    mock_with_first_head_delay(std::time::Duration::ZERO, reply)
}

fn mock_with_first_head_delay(
    delay: std::time::Duration,
    reply: impl Fn(&str) -> (Vec<u8>, String) + Send + 'static,
) -> Server {
    mock_http(delay, move |request| {
        let (body, extra) = reply(request);
        ("200 OK", body, extra)
    })
}

fn mock_http(
    mut delay: std::time::Duration,
    reply: impl Fn(&str) -> (&'static str, Vec<u8>, String) + Send + 'static,
) -> Server {
    use std::{
        io::{BufRead, BufReader, Read},
        net::TcpListener,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        time::Duration,
    };
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let worker = std::thread::spawn(move || {
        while !flag.load(Ordering::Acquire) {
            let (mut stream, _) = match socket.accept() {
                Ok(s) => s,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(e) => panic!("{e}"),
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut input = BufReader::new(&stream);
            let mut header = String::new();
            while !header.ends_with("\r\n\r\n") && header.len() < 32768 {
                if input.read_line(&mut header).unwrap() == 0 {
                    break;
                }
            }
            if header.is_empty() {
                continue;
            }
            let length = header
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .strip_prefix("content-length:")?
                        .trim()
                        .parse::<usize>()
                        .ok()
                })
                .unwrap_or(0);
            let mut body = vec![0; length];
            input.read_exact(&mut body).unwrap();
            let (status, output, extra) =
                reply(&format!("{header}{}", String::from_utf8_lossy(&body)));
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n\r\n",
                output.len()
            );
            if header.starts_with("HEAD ") && !delay.is_zero() {
                // Leave the listener free to report root status during the cold open.
                let wait = std::mem::take(&mut delay);
                std::thread::spawn(move || {
                    std::thread::sleep(wait);
                    stream.write_all(response.as_bytes()).unwrap();
                });
                continue;
            }
            stream.write_all(response.as_bytes()).unwrap();
            if !header.starts_with("HEAD ") {
                stream.write_all(&output).unwrap();
            }
        }
    });
    Server {
        url,
        stop,
        worker: Some(worker),
    }
}
#[test]
fn configured_generation_is_explicit_and_uses_real_filtered_hits() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(root);
    let api = mock(|request| {
        assert!(request.starts_with("POST /v1/chat/completions "));
        assert!(!request.contains("metal door 开.wav"));
        let plan = audiolib_ai::reference::ReferenceIndex::embedded()
            .local_plan("科幻爆炸", true)
            .unwrap();
        let answer = json!({"choices":[{"finish_reason":"stop","message":{"content":serde_json::to_string(&plan).unwrap()}}]});
        (
            answer.to_string().into_bytes(),
            "Content-Type: application/json".to_owned(),
        )
    });
    let mut store = audiolib_ai::storage::ProfileStore::open(&root.join("profile")).unwrap();
    let profile = audiolib_ai::config::Profile {
        base_url: format!("{}/v1", api.url),
        model: "test".into(),
        timeout_seconds: 4,
        ..Default::default()
    };
    store.save(profile, None).unwrap();
    let query = call(
        root,
        &[
            "agent",
            "ai-search",
            "科幻爆炸",
            "--engine",
            "configured",
            "--layers",
        ],
        Some(json!({"filters":{"sample_rate":8000}})),
        0,
    );
    assert!(query["data"]["returned_count"].as_u64().unwrap() > 0);
    let rejected = call(
        root,
        &["agent", "ai-search", "科幻爆炸", "--engine", "configured"],
        Some(json!({"filters":{"sample_rate":44100}})),
        0,
    );
    assert_eq!(rejected["data"]["returned_count"], 0);
}

#[test]
fn server_snapshot_is_scoped_and_original_download_never_uses_preview() {
    use audiolib_core::config::{ActiveSource, AppConfig};
    use audiolib_remote::{CacheState, RemoteCache};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let sounds = fixture(root);
    let profile = root.join("profile");
    let original = fs::read(sounds.join("metal door 开.wav")).unwrap();
    let content = original.clone();
    let server_path = audiolib_db::display_path(&sounds.canonicalize().unwrap());
    let root_status = json!([{"name":"Sounds","server_path":server_path,"status":"waking"}]);
    let api = mock_with_first_head_delay(std::time::Duration::from_secs(15), move |req| {
        if req.starts_with("GET /api/v1/roots ") {
            return (
                root_status.to_string().into_bytes(),
                "Content-Type: application/json".into(),
            );
        }
        if req.starts_with("GET /api/v1/library ") {
            return (
                json!({"library_id":"owned-agent","schema_version":8,"revision":1})
                    .to_string()
                    .into_bytes(),
                "Content-Type: application/json".into(),
            );
        }
        if req.contains("/waveform/cached?") {
            let peak = audiolib_audio::WaveformPeak {
                min: -0.25,
                max: 0.25,
                rms: 0.25,
                ..Default::default()
            };
            let wave = audiolib_audio::WaveformData {
                sample_rate: 8000,
                channels: 2,
                frames: 1,
                samples_per_pixel: 1,
                peaks: vec![vec![peak]; 2],
            };
            let pair = audiolib_audio::reapeaks::detail::Pair::new(
                &wave,
                20,
                8000,
                Default::default(),
                &std::sync::atomic::AtomicBool::new(false),
            )
            .unwrap();
            return (
                pair.packet(),
                format!(
                    "Content-Type: {}",
                    audiolib_audio::reapeaks::detail::MEDIA_TYPE
                ),
            );
        }
        if req.contains("/waveform?") {
            assert!(
                req.to_ascii_lowercase()
                    .contains("x-audiolib-library-id: owned-agent")
            );
            assert!(req.contains("buckets=64&colors=0&start_frame=20&end_frame=21"));
            let peak = json!({"min":-0.25,"max":0.25,"rms":0.25,"color":null});
            return (
                json!({"sample_rate":8000,"channels":2,"start_frame":20,"end_frame":21,
                "frames":1,"total_frames":8000,"samples_per_pixel":1,"peaks":[[peak],[peak]]})
                .to_string()
                .into_bytes(),
                "Content-Type: application/json".into(),
            );
        }
        assert!(req.lines().next().unwrap().contains("/stream?download=1"));
        assert!(
            req.to_ascii_lowercase()
                .contains("x-audiolib-library-id: owned-agent")
        );
        (content.clone(),"Content-Type: audio/wav\r\nETag: \"original-test-1\"\r\nContent-Disposition: attachment; filename=\"metal.wav\"".into())
    });
    let mut cfg = AppConfig::load_in(profile.clone()).unwrap();
    let id = cfg.data_source.add_profile("test", &api.url).unwrap();
    cfg.data_source.profile_mut(&id).unwrap().library_id = Some("owned-agent".into());
    cfg.data_source
        .set_active(&ActiveSource::Profile(id.clone()))
        .unwrap();
    cfg.save().unwrap();
    let cache = RemoteCache::new(&profile);
    let state = CacheState {
        library_id: "owned-agent".into(),
        server_url: cfg.data_source.server_url.clone(),
        revision: 1,
        schema_version: 8,
        database_file: "snapshot.db".into(),
        ..Default::default()
    };
    let settings = fs::read(profile.join("settings.json")).unwrap();
    assert_eq!(
        call(root, &["agent", "search", "metal"], None, 1)["error_code"],
        "SNAPSHOT_REQUIRED"
    );
    fs::create_dir_all(cache.library_dir("owned-agent")).unwrap();
    // Capture a complete snapshot even when the scan is still in the WAL.
    use audiolib_core::DataProvider;
    audiolib_db::SqliteProvider::open(&profile.join("library.db"))
        .unwrap()
        .backup_library(&cache.database_path(&state))
        .unwrap();
    cache.save_state(&state).unwrap();
    let search = call(root, &["agent", "search", "metal"], None, 0);
    assert_eq!(search["data"]["returned_count"], 1, "{search}");
    let asset = search["data"]["results"][0]["asset_ref"].as_str().unwrap();
    let edit = json!({"refs":[asset],"notes":"new"});
    let mut check = edit.clone();
    check["dry_run"] = json!(true);
    let before = call(root, &["agent", "edit"], Some(check), 0);
    assert_eq!(before["data"]["snapshot_revision"], 1);
    assert_eq!(
        call(root, &["agent", "edit"], Some(edit.clone()), 2)["error_code"],
        "INVALID_INPUT"
    );
    let mut stale = edit;
    stale["expected_revision"] = json!(0);
    assert_eq!(
        call(root, &["agent", "edit"], Some(stale), 1)["error_code"],
        "CONFLICT"
    );
    assert_eq!(
        call(
            root,
            &[
                "agent",
                "resolve",
                "--source",
                "local:default",
                "--ref",
                asset
            ],
            None,
            1
        )["error_code"],
        "STALE_ASSET"
    );
    let peaks = call(
        root,
        &[
            "agent",
            "waveform",
            "--ref",
            asset,
            "--buckets",
            "64",
            "--colors",
            "false",
            "--start-frame",
            "20",
            "--end-frame",
            "21",
        ],
        None,
        0,
    );
    assert_eq!(peaks["data"]["origin"], "audiolib_server");
    assert_eq!(peaks["data"]["summary"][0]["peak_range"], json!([20, 21]));
    assert!(peaks["data"]["peaks"][0][0][3].is_null());
    for (quality, origin) in [("cached", "reapeaks_server"), ("auto", "audiolib_server")] {
        let reply = call(
            root,
            &["agent", "waveform", "--ref", asset, "--quality", quality],
            Some(json!({"buckets":64,"colors":false,"start_frame":20,"end_frame":21})),
            0,
        );
        assert_eq!(reply["data"]["origin"], origin);
        assert_eq!(reply["data"]["peaks"][0][0][2], 0.25);
    }
    let resolved = Command::new(env!("CARGO_BIN_EXE_AudioLibCli"))
        .current_dir(root)
        .env("AUDIOLIB_DATA_DIR", &profile)
        .args(["agent", "resolve", "--ref", asset])
        .output()
        .unwrap();
    let path: Value = serde_json::from_slice(&resolved.stdout).unwrap();
    assert!(
        resolved.status.success() && path["success"] == true,
        "{path}"
    );
    let progress = String::from_utf8(resolved.stderr).unwrap();
    assert!(progress.contains("audio_wait status=waking"), "{progress}");
    assert!(!progress.contains("metal door") && !progress.contains("owned-agent"));
    assert_eq!(path["data"]["cached"], true);
    assert_eq!(
        fs::read(path["data"]["path"].as_str().unwrap()).unwrap(),
        original
    );
    let export = call(
        root,
        &["agent", "export"],
        Some(
            json!({"destination":"cuts","items":[{"asset_ref":asset,"mode":"slice","start_frame":123,"end_frame":456}]}),
        ),
        0,
    );
    assert_eq!(export["data"]["items"][0]["frames"], 333);
    let processed = call(
        root,
        &["agent", "dsp", "render"],
        Some(
            json!({"input":{"asset_ref":asset,"start_frame":4,"end_frame":20},"output":{"destination":"remote-dsp","format":"float64"}}),
        ),
        0,
    );
    assert_eq!(processed["data"]["frames"], 16);
    assert_eq!(processed["data"]["bit_depth"], 64);
    assert_eq!(fs::read(profile.join("settings.json")).unwrap(), settings);
}

#[test]
fn dsp_standalone_file_batch_and_relocated_project() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let path = root.join("连续.wav");
    wav(&path, 40);
    let original = fs::read(&path).unwrap();
    let start = json!({"path":"连续.wav","start_frame":20,"end_frame":200});
    let inspected = call(
        root,
        &["agent", "dsp", "analyze"],
        Some(
            json!({"input":start,"options":{"samples":true,"spectrum":true,"fft_size":256,"bins":100}}),
        ),
        0,
    );
    assert_eq!(inspected["data"]["samples"][0][0], 60. / 32768.);
    let malformed = json!({"jobs":[{"input":start,"output":{"destination":"partial","filename":"one.wav"}},{"source":"wrong"}]});
    call(root, &["agent", "dsp", "render"], Some(malformed), 2);
    assert!(!root.join("partial").exists());
    let dir = json!({"destination":".","filename":"连续.wav","format":"float64"});
    let r = call(
        root,
        &["agent", "dsp", "render"],
        Some(
            json!({"jobs":[{"input":start,"output":dir,"effects":[{"type":"sample_edit","mode":"write","channel":0,"start_frame":2,"end_frame":3,"values":[0.3]}]},{"input":{"path":"missing.wav"},"output":dir}]}),
        ),
        3,
    );
    assert_eq!(r["data"]["succeeded"], 1);
    assert_eq!(fs::read(&path).unwrap(), original);
    let a = call(
        root,
        &["agent", "dsp", "analyze"],
        Some(json!({"input":{"path":"连续_001.wav"},"options":{"samples":true}})),
        0,
    );
    assert_eq!(a["data"]["samples"][2][0], 0.3);
    assert_eq!(a["data"]["samples"][2][1], -62. / 32768.);
    assert_eq!(a["data"]["samples"][3], inspected["data"]["samples"][3]);
    call(
        root,
        &["agent", "dsp", "validate"],
        Some(json!({"input":start,"effects":[{"type":"pitch_shift","semitones":200}]})),
        2,
    );
    call(
        root,
        &["agent", "dsp", "validate"],
        Some(
            json!({"project":{"tracks":[{"id":"A","parent":"B"},{"id":"B","sends":[{"to":"A","sidechain":true}]}]}}),
        ),
        2,
    );
    let req = json!({"project":{"sample_rate":8000,"tracks":[
{"id":"one","parent":"bus","volume_envelope":[[0,-6],[200,-2]],"pan_envelope":[[0,0],[120,0.3]],"sends":[{"to":"two","sidechain":true}],"items":[{"anchor":{"source_frame":30,"project_frame":130},"takes":[{"input":start,"effects":[{"type":"sample_edit","mode":"invert"},{"type":"filter","frequency_hz":500}]}]}]},
{"id":"two","parent":"bus","items":[{"takes":[{"input":start}]}],"effects":[{"type":"compressor","sidechain":"external"}]},
{"id":"bus"}]},"quality":{"oversampling":8},"output":{"attenuation_db":-3,"destination":".","filename":"session","stems":true}});
    let p = call(root, &["agent", "dsp", "export-rpp"], Some(req), 0);
    assert_eq!(p["data"]["measurements"]["frames"], 300);
    assert_eq!(p["data"]["stems"].as_array().unwrap().len(), 3);
    let moved = root.join("moved");
    fs::rename(root.join("session"), &moved).unwrap();
    let text = fs::read_to_string(moved.join("SoundProject.rpp")).unwrap();
    assert!(
        !text.contains("连续.wav")
            && text.contains("TAKE SEL")
            && text.contains("ISBUS 1 1")
            && text.contains("VOLENV2")
            && text.contains("PANENV2")
            && text.contains("org.audiolib.dsp.compressor")
    );
    fs::rename(&path, root.join("unavailable.wav")).unwrap();
    let again = call(
        root,
        &[
            "agent",
            "dsp",
            "render",
            "--project-file",
            "moved/project.json",
        ],
        Some(json!({"output":{"destination":".","filename":"rerender"}})),
        0,
    );
    assert_eq!(
        again["data"]["measurements"]["pcm_sha256"],
        p["data"]["measurements"]["pcm_sha256"]
    );
    assert!(!root.join("profile/library.db").exists());
}

#[test]
fn dsp_library_reference_uses_original_and_rejects_replacement() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sounds = fixture(root);
    let page = call(root, &["agent", "search", "metal"], None, 0);
    let reference = &page["data"]["results"][0]["asset_ref"];
    let request = json!({"input":{"asset_ref":reference},"output":{"destination":"out"},"effects":[{"type":"compressor","threshold_db":-22}]});
    let a = call(root, &["agent", "dsp", "render"], Some(request.clone()), 0);
    assert_eq!(a["data"]["working_rate"], 32000);
    fs::write(sounds.join("metal door 开.wav"), "truncated").unwrap();
    let b = call(root, &["agent", "dsp", "render"], Some(request), 1);
    assert_eq!(b["error_code"], "STALE_ASSET");
    assert_eq!(fs::read_dir(root.join("out")).unwrap().count(), 1);
}

#[test]
fn dsp_tool_inventory_mono_edits_and_alignment() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let list = call(root, &["agent", "dsp", "list"], None, 0);
    let tools = list["data"]["tools"].as_array().unwrap();
    assert_eq!(tools.iter().filter(|x| x["clap"] == true).count(), 15);
    for k in tools {
        let spec = call(
            root,
            &[
                "agent",
                "dsp",
                "describe",
                "--tool",
                k["id"].as_str().unwrap(),
            ],
            None,
            0,
        );
        assert!(spec["data"]["parameters"].is_object() || spec["data"]["parameters"].is_array());
    }
    let path = root.join("pulse.wav");
    wav(&path, 0);
    let mut bytes = fs::read(&path).unwrap();
    bytes[22..24].copy_from_slice(&1u16.to_le_bytes());
    bytes[28..32].copy_from_slice(&16000u32.to_le_bytes());
    bytes[32..34].copy_from_slice(&2u16.to_le_bytes());
    bytes[44..].fill(0);
    bytes[2044..2046].copy_from_slice(&12345i16.to_le_bytes());
    fs::write(path, &bytes).unwrap();
    let input = json!({"path":"pulse.wav","start_frame":100,"end_frame":1500});
    let aligned = call(
        root,
        &["agent", "dsp", "align"],
        Some(json!({"input":input,"reference":{"path":"pulse.wav"}})),
        0,
    );
    assert_eq!(aligned["data"]["offset_frames"], 100);
    assert_eq!(aligned["data"]["confidence"], 1.);
    let r = call(
        root,
        &["agent", "dsp", "render"],
        Some(
            json!({"input":input,"effects":[{"type":"sample_edit","mode":"write","start_frame":899,"end_frame":900,"channel":0,"values":[0.11]}],"output":{"destination":"."}}),
        ),
        0,
    );
    assert_eq!(r["data"]["bit_depth"], 64);
    let read = call(
        root,
        &["agent", "dsp", "analyze"],
        Some(
            json!({"input":{"path":r["data"]["path"],"start_frame":898,"end_frame":901},"options":{"samples":true}}),
        ),
        0,
    );
    assert_eq!(
        read["data"]["samples"],
        json!([[0.], [0.11], [12345. / 32768.]])
    );
}

#[test]
fn dsp_streaming_and_take_automation_match_after_latency_compensation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fixture(root);
    let page = call(root, &["agent", "search", "aaa", "--type", "all"], None, 0);
    let asset = &page["data"]["results"][0]["asset_ref"];
    assert!(asset.is_string());
    let selected = json!({"asset_ref":asset,"start_frame":100,"end_frame":1100});
    let rendered = call(
        root,
        &["agent", "dsp", "render"],
        Some(json!({"input":selected,"output":{"destination":"out"}})),
        0,
    );
    assert_eq!(rendered["data"]["frames"], 1000);
    let media = json!({"path":"素材 and sounds/wood door.BWF"});
    let fx = json!([{"type":"filter","phase":"linear","frequency_hz":2000},{"type":"compressor","automation":{"output_db":[{"frame":0,"value":-12},{"frame":4000,"value":0}]}}]);
    let stream = call(
        root,
        &["agent", "dsp", "render"],
        Some(json!({"input":media,"effects":fx,"output":{"destination":"out"}})),
        0,
    );
    let project = call(
        root,
        &["agent", "dsp", "render"],
        Some(
            json!({"project":{"sample_rate":8000,"tracks":[{"id":"one","items":[{"takes":[{"input":media,"effects":fx}]}]}]},"output":{"destination":"out"}}),
        ),
        0,
    );
    assert_eq!(
        stream["data"]["pcm_sha256"],
        project["data"]["measurements"]["pcm_sha256"]
    );
    let clipping = call(
        root,
        &["agent", "dsp", "render"],
        Some(
            json!({"input":media,"effects":[{"type":"compressor","ratio":1,"output_db":36}],"output":{"destination":"out","filename":"unsafe.wav","format":"pcm24"}}),
        ),
        1,
    );
    assert_eq!(clipping["error_code"], "PCM_CLIPPING");
    assert!(!root.join("out/unsafe.wav").exists());
}

#[test]
fn dsp_glide_exports_live_track_and_same_rate_media_with_original_take() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    wav(&root.join("glide.wav"), 0);
    let job = json!({"project":{"sample_rate":16000,"tracks":[{
        "id":"drop","items":[{"takes":[{"input":{"path":"glide.wav","end_frame":2400}}]}],
        "effects":[{"type":"pitch_shift","semitones":2,"automation":{"semitones":[
            {"frame":320,"value":2,"shape":"smooth"},{"frame":3200,"value":-10}]}}]
    }]},"output":{"destination":"out","filename":"drop"}});
    let exported = call(root, &["agent", "dsp", "export-rpp"], Some(job.clone()), 0);
    let original = call(root, &["agent", "dsp", "render"], Some(job), 0);
    assert_eq!(
        exported["data"]["measurements"]["pcm_sha256"],
        original["data"]["measurements"]["pcm_sha256"]
    );
    let path = root.join("out/drop");
    let rpp = fs::read_to_string(path.join("SoundProject.rpp")).unwrap();
    assert!(
        rpp.contains("TAKE SEL")
            && rpp.contains("org.audiolib.dsp.pitch_shift")
            && rpp.contains("semitones / AudioLib")
    );
    for (folder, expected) in [("Media/Source", 8000u32), ("Media/Processed", 16000)] {
        let file = fs::read_dir(path.join(folder))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let bytes = fs::read(&file).unwrap();
        assert_eq!(&bytes[24..28], &expected.to_le_bytes());
    }
}

#[test]
fn dsp_transient_drop_extended_tail_and_editable_take() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file = root.join("hit.wav");
    wav(&file, 0);
    let mut bytes = fs::read(&file).unwrap();
    bytes[44..].fill(0);
    bytes[44 + 7999 * 4..][..2].copy_from_slice(&24000i16.to_le_bytes());
    fs::write(file, bytes).unwrap();
    let fx = json!([
        {"type":"multiband_transient_shaper","preset":"drum_punch","automation":{"band2.attack_db":[{"frame":0,"value":0},{"frame":7200,"value":4}]}},
        {"type":"bass_drop_shaper","preset":"sub_drop"}]);
    let job = json!({"input":{"path":"hit.wav"},"effects":fx,"output":{"destination":"out","tail_ms":400}});
    let valid = call(root, &["agent", "dsp", "validate"], Some(job.clone()), 0);
    assert_eq!(valid["data"]["tail_frames"], 3200);
    let render = call(root, &["agent", "dsp", "render"], Some(job.clone()), 0);
    assert_eq!(render["data"]["frames"], 11200);
    let wav = fs::read(render["data"]["path"].as_str().unwrap()).unwrap();
    let pcm = &wav[wav.len() - 11200 * 8..];
    let peak = pcm[9000 * 8..9600 * 8]
        .chunks_exact(8)
        .map(|s| f32::from_le_bytes(s[..4].try_into().unwrap()).abs())
        .fold(0., f32::max);
    assert!(peak > 0.001, "missing dispersion tail {peak}");
    let project = call(root, &["agent", "dsp", "export-rpp"], Some(job), 0);
    assert_eq!(
        project["data"]["measurements"]["pcm_sha256"],
        render["data"]["pcm_sha256"]
    );
    let project_path = Path::new(project["data"]["path"].as_str().unwrap());
    let rpp = fs::read_to_string(project_path.join("SoundProject.rpp")).unwrap();
    assert!(
        rpp.contains("org.audiolib.dsp.multiband_transient_shaper")
            && rpp.contains("band2.attack_db")
            && rpp.contains("org.audiolib.dsp.bass_drop_shaper")
    );
    let saved: Value =
        serde_json::from_slice(&fs::read(project_path.join("project.json")).unwrap()).unwrap();
    assert_eq!(saved["tracks"][0]["items"][0]["length"], 11200);
    for bad in [
        json!({"type":"bass_drop_shaper","mode":"cascade","stages":3.5}),
        json!({"type":"bass_drop_shaper","mode":"linear","q":0.8}),
        json!({"type":"bass_drop_shaper","high_hz":4200}),
        json!({"type":"bass_drop_shaper","low_hz":500,"high_hz":550}),
        json!({"type":"multiband_transient_shaper","band1.attack_db":32}),
        json!({"type":"multiband_transient_shaper","preset":"drum_punch","band4.attack_db":5}),
        json!({"type":"eq","automation":{"band2.gain_db":[{"frame":0,"value":3}]}}),
        json!({"type":"multiband_compressor","crossover3":3200}),
        json!({"type":"multiband_transient_shaper","lookahead_ms":12}),
        json!({"type":"multiband_transient_shaper","sidechain":"external"}),
    ] {
        call(
            root,
            &["agent", "dsp", "validate"],
            Some(json!({"input":{"path":"hit.wav"},"effects":[bad]})),
            2,
        );
    }
}

#[test]
fn dsp_maximizer_verifies_encoded_peaks_and_reaper_premix() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let src = root.join("pulses.wav");
    wav(&src, 0);
    let mut data = fs::read(&src).unwrap();
    // A discontinuous quarter-rate tone includes between-sample overs and
    // abrupt boundaries at both ends of the file.
    for (i, frame) in data[44..].chunks_exact_mut(4).enumerate() {
        let x = if i % 4 < 2 { 28100i16 } else { -28100i16 };
        frame[..2].copy_from_slice(&x.to_le_bytes());
        frame[2..].copy_from_slice(&(x / 2).to_le_bytes());
    }
    fs::write(&src, data).unwrap();
    let input = json!({"path":"pulses.wav"});
    let last = json!({"type":"maximizer","preset":"premix","ceiling_db":-2.0,"drive_db":9});
    for (format, os) in [("float32", 4), ("pcm16", 8), ("pcm24", 4), ("float64", 8)] {
        let r = call(
            root,
            &["agent", "dsp", "render"],
            Some(json!({"input":input,"effects":[last],
            "quality":{"oversampling":os},"output":{"destination":"out","format":format}})),
            0,
        );
        let v = &r["data"];
        assert!(v["maximizer"]["peak_reduction_db"].as_f64().unwrap() > 6.);
        assert_eq!(v["maximizer"]["ceiling_dbtp"], -2.);
        let a = call(
            root,
            &["agent", "dsp", "analyze"],
            Some(json!({"input":{"path":v["path"]}})),
            0,
        );
        assert_eq!(a["data"]["frames"], 8000);
        let dbtp = &a["data"]["measurements"]["true_peak_dbtp"];
        assert_eq!(dbtp, &v["measurements"]["true_peak_dbtp"]);
        assert!((-2.6..=-2.).contains(&dbtp.as_f64().unwrap()));
    }
    let p = json!({"project":{"sample_rate":8000,"tracks":[{"id":"low","items":[{"takes":[{"input":input,"effects":[
        {"type":"soft_clipper","preset":"round","automation":{"drive_db":[{"frame":0,"value":1},{"frame":4000,"value":5}]}}]}]}],
        "effects":[{"type":"multiband_compressor","preset":"premix_bass","automation":{"band1.clip_mix":[{"frame":0,"value":0.4},{"frame":6800,"value":0.9}]}}]}],
        "master":[last]},"output":{"destination":"out","filename":"mix"}});
    let r = call(root, &["agent", "dsp", "export-rpp"], Some(p), 0);
    assert_eq!(r["data"]["measurements"]["maximizer"]["ceiling_dbtp"], -2.);
    let rpp = fs::read_to_string(root.join("out/mix/SoundProject.rpp")).unwrap();
    assert!(
        rpp.contains("org.audiolib.dsp.soft_clipper")
            && rpp.contains("org.audiolib.dsp.maximizer")
            && rpp.contains("band1.clip_mix")
    );
    for bad in [
        json!({"type":"maximizer","lookahead_ms":0}),
        json!({"type":"soft_clipper","knee_db":-1}),
        json!({"type":"multiband_compressor","bands":[{"mode":"invalid"},{}]}),
    ] {
        call(
            root,
            &["agent", "dsp", "validate"],
            Some(json!({"input":input,"effects":[bad]})),
            2,
        );
    }
}

#[test]
fn dsp_envelopes_plan_probes_short_audio_and_structural_render() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let spec = call(
        root,
        &["agent", "dsp", "describe", "--tool", "envelope"],
        None,
        0,
    );
    assert_eq!(spec["data"]["model_tool"]["strict"], true);
    let plan = call(
        root,
        &["agent", "dsp"],
        Some(spec["data"]["example"].clone()),
        0,
    );
    assert_eq!(plan["data"]["effects"].as_array().unwrap().len(), 3);
    assert_eq!(
        plan["data"]["target_values_before_smoothing"][2]["values"][1],
        -31.
    );
    let lanes = json!([
        {"target":"fx.0.mode","points":[{"ms":0,"value":"lowpass"},{"ms":300,"value":"highpass"}]},
        {"target":"fx.0.frequency_hz","points":[{"seconds":0,"value":100},{"seconds":1,"value":1600}]},
        {"target":"fx.0.slope_db_oct","points":[{"frame":4000,"value":24}]},
        {"target":"fx.0.oversampling","points":[{"frame":4000,"value":8}]},
        {"target":"pan","points":[{"ms":0,"value":-1},{"ms":500,"value":1}]}]);
    let fx = json!([{"type":"filter"}]);
    let data = call(
        root,
        &["agent", "dsp", "envelope"],
        Some(json!({"effects":fx,"envelopes":lanes,"sample_rate":8000,"probe_frames":[0,4000]})),
        0,
    );
    let reports = data["data"]["target_values_before_smoothing"]
        .as_array()
        .unwrap();
    assert!(
        reports
            .iter()
            .any(|r| r["target"] == "fx.0.frequency_hz" && r["values"][1] == 400.)
    );
    assert_eq!(data["data"]["offline_switches"], true);
    wav(&root.join("in.wav"), 80);
    let input = json!({"path":"in.wav"});
    let a = call(
        root,
        &["agent", "dsp", "analyze"],
        Some(json!({"input":input,"options":{"audio_preview":true}})),
        0,
    );
    let preview = &a["data"]["audio_preview"];
    assert!(
        preview["input"]["audio_url"]
            .as_str()
            .unwrap()
            .starts_with("data:audio/wav;base64,UklGR")
    );
    assert_eq!(preview["sent"], false);
    let req = json!({"input":input,"effects":fx,"envelopes":lanes,"output":{"destination":"out"}});
    let v = call(root, &["agent", "dsp", "validate"], Some(req.clone()), 0);
    assert_eq!(v["data"]["streaming"], false);
    let w = call(root, &["agent", "dsp", "render"], Some(req.clone()), 0);
    let e = call(root, &["agent", "dsp", "export-rpp"], Some(req), 0);
    assert_eq!(e["data"]["printed_automation"], true);
    assert_eq!(
        e["data"]["measurements"]["pcm_sha256"],
        w["data"]["pcm_sha256"]
    );
    let saved = Path::new(e["data"]["path"].as_str().unwrap());
    assert!(saved.join("Renders/Stems/001.wav").is_file());
    let rpp = fs::read_to_string(saved.join("SoundProject.rpp")).unwrap();
    assert!(rpp.contains("Renders/Master.wav") && rpp.contains("MUTESOLO 1"));
    for bad in [
        json!({"target":"pan","points":[{"frame":0,"value":2}]}),
        json!({"target":"fx.0.mode","points":[{"ms":0,"value":"not_a_mode"}]}),
        json!({"target":"fx.0.slope_db_oct","points":[{"frame":0,"shape":"smooth","value":12}]}),
        json!({"target":"pitch","points":[{"ms":0,"value":0},{"seconds":0.00001,"value":3}]}),
        json!({"target":"volume_db","points":[{"frame":1,"ms":3,"value":-6}]}),
    ] {
        call(
            root,
            &["agent", "dsp", "envelope"],
            Some(json!({"sample_rate":8000,"effects":fx,"envelopes":[bad]})),
            2,
        );
    }
}

#[test]
fn dsp_envelopes_scoped_track_take_master_and_external_curve() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    wav(&root.join("source.wav"), 40);
    let mut job = json!({"project":{"sample_rate":8000,"tracks":[
        {"id":"key","gain_db":-160,"sends":[{"to":"body","tap":"pre_fx","sidechain":true}],"items":[{"takes":[{"input":{"path":"source.wav"}}]}]},
        {"id":"body","items":[{"takes":[{"input":{"path":"source.wav"},"envelopes":[{"target":"pan","points":[{"frame":0,"value":-0.25}]}]}]}],
        "effects":[{"type":"multiband_saturator","sidechain":"external","key_mode":"wide","bands":[
            {"mode":"custom","xy":[[-1,-0.9],[0,0],[0.4,0.63],[1,1]],"sc_drive_db":12},{"bypass":true}]}],
        "envelopes":[{"target":"fx.0.band1.curve_mix","points":[{"ms":0,"value":0.1},{"ms":400,"value":1}]},
        {"target":"pitch","points":[{"seconds":0,"value":2},{"seconds":0.9,"value":-6}]}]}
    ],"envelopes":[{"target":"volume_db","points":[{"frame":0,"value":-4}]}]},"output":{"destination":"out","filename":"mix"}});
    let data = call(root, &["agent", "dsp", "export-rpp"], Some(job.clone()), 0);
    assert_eq!(data["data"]["printed_automation"], false);
    let rpp = fs::read_to_string(root.join("out/mix/SoundProject.rpp")).unwrap();
    assert!(
        rpp.contains("band1.curve_mix")
            && rpp.contains("org.audiolib.dsp.envelope")
            && rpp.contains("NCHAN 4")
    );
    let saved = call(
        root,
        &[
            "agent",
            "dsp",
            "render",
            "--project-file",
            "out/mix/project.json",
        ],
        Some(json!({"output":{"destination":"out","filename":"retry"}})),
        0,
    );
    assert_eq!(
        data["data"]["measurements"]["pcm_sha256"],
        saved["data"]["measurements"]["pcm_sha256"]
    );
    job["project"]["tracks"][0]["sends"] = json!([]);
    call(root, &["agent", "dsp", "validate"], Some(job), 2);
}

#[test]
fn dsp_formula_preview_roundtrip_and_invalid_designs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let desc = call(
        root,
        &["agent", "dsp", "describe", "--tool", "waveshaper"],
        None,
        0,
    );
    let compact = call(
        root,
        &["agent", "dsp", "describe", "--tool", "multiband_saturator"],
        Some(json!({"options":{"band":2}})),
        0,
    );
    let params = compact["data"]["parameters"].as_array().unwrap();
    assert!(
        params
            .iter()
            .any(|x| x["name"] == "band2.sc_curve_mix" && x["automation"] == "continuous")
    );
    assert!(!params.iter().any(|x| x["name"] == "band3.drive_db"));
    let cmd = desc["data"]["example"].clone();
    let preview = call(root, &["agent", "dsp"], Some(cmd.clone()), 0);
    assert_eq!(preview["data"]["transfer"].as_array().unwrap().len(), 33);
    assert_eq!(
        preview["data"]["harmonics_dbfs"].as_array().unwrap().len(),
        16
    );
    assert_eq!(preview["data"]["morph"], true);
    let function = &cmd["options"]["function"];
    let fx = json!([{"type":"multiband_saturator","bands":[{"function":function,"sc_curve_mix":0.2},{}]}]);
    let env = json!([{"target":"fx.0.band1.curve_mix","points":[{"ms":0,"value":0},{"ms":40,"value":1}]}]);
    let p = call(
        root,
        &["agent", "dsp", "envelope"],
        Some(json!({"sample_rate":8000,"effects":fx,"envelopes":env,"probe_frames":[160]})),
        0,
    );
    assert_eq!(
        p["data"]["target_values_before_smoothing"][0]["values"][0],
        0.5
    );
    wav(&root.join("a.wav"), 120);
    let job = json!({"input":{"path":"a.wav","end_frame":700},"effects":fx,"envelopes":env,"output":{"filename":"test","destination":"out"}});
    let data = call(root, &["agent", "dsp", "export-rpp"], Some(job), 0);
    assert_eq!(data["data"]["printed_automation"], false);
    let saved = call(
        root,
        &[
            "agent",
            "dsp",
            "render",
            "--project-file",
            "out/test/project.json",
        ],
        Some(json!({"output":{"filename":"copy","destination":"out"}})),
        0,
    );
    assert_eq!(
        data["data"]["measurements"]["pcm_sha256"],
        saved["data"]["measurements"]["pcm_sha256"]
    );
    for payload in [
        json!({"function":{"expr":"1/x"}}),
        json!({"xy":[[-1,-1],[1,1]],"function":function}),
        json!({"function":{"expr":"read('test')"}}),
    ] {
        call(
            root,
            &["agent", "dsp", "waveshaper"],
            Some(json!({"options":payload})),
            2,
        );
    }
}

#[test]
fn dsp_all_catalog_requests_work_without_implied_flags() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    wav(&root.join("source.wav"), 19);
    wav(&root.join("target.wav"), 25);
    let list = call(root, &["agent", "dsp", "list"], None, 0);
    let tools = list["data"]["tools"].as_array().unwrap();
    assert_eq!(list["data"]["tool_count"], tools.len());
    let mut paths = std::collections::HashSet::new();
    for item in tools {
        let id = item["id"].as_str().unwrap();
        let spec = call(root, &["agent", "dsp", "describe", "--tool", id], None, 0);
        let data = &spec["data"];
        assert_eq!(data["insertable"], data["effect"].is_object(), "{id}");
        let args: Vec<_> = data["call"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(args, ["agent", "dsp", "--input", "-"]);
        let job = data["call"]["stdin"].clone();
        assert_eq!(job["action"], item["action"], "{id}");
        if item["writes_files"] == true {
            let mut validation = job.clone();
            validation["action"] = json!("validate");
            let valid = call(root, &args[..2], Some(validation), 0);
            assert_eq!(valid["data"]["valid"], true, "{id}");
        }
        let r = call(root, &args[..2], Some(job), 0);
        let d = &r["data"];
        if item["writes_files"] == true {
            let path = Path::new(d["path"].as_str().unwrap());
            assert!(path.exists() && paths.insert(path.to_path_buf()), "{id}");
            if id == "export_rpp" {
                assert!(path.join("SoundProject.rpp").is_file());
            }
            let meter = if path.is_dir() { &d["measurements"] } else { d };
            assert!(meter["rms"].as_f64().unwrap() > 0., "{id}");
        } else {
            assert!(d.get("path").is_none());
        }
    }
    let rate = call(
        root,
        &["agent", "dsp", "describe", "--tool", "eq"],
        Some(json!({"options":{"sample_rate":44100,"band":1}})),
        0,
    );
    assert!(
        rate["data"]["parameters"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["name"] == "band1.frequency_hz" && x["exclusive_max_hz"] == 22050.)
    );
}

#[test]
fn dsp_synth_batch_carries_selected_library_into_similarity_query() {
    let tmp = tempfile::tempdir().unwrap();
    fixture(tmp.path());
    let patch = json!({"duration":0.02,"generators":[{"id":"s","type":"sine"}]});
    let out = call(
        tmp.path(),
        &["agent", "dsp", "render"],
        Some(
            json!({"source":"local:default","jobs":[{"synth":patch,"output":{"destination":"out","filename":"tone.wav"}}]}),
        ),
        0,
    );
    let result = &out["data"]["items"][0]["result"];
    assert_eq!(result["search"]["stdin"]["source"], "local:default");
    assert_eq!(result["search"]["stdin"]["paths"][0], result["path"]);
}

#[test]
fn dsp_synth_source_timbre_query_and_library_resynthesis() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let sounds = fixture(root);
    let patch = json!({"duration":0.48,"sample_rate":24000,"generators":[{"type":"harmonic","id":"partial","frequency_hz":250,"harmonics":[1,0.35,0.2]}]});
    let args = ["agent", "dsp", "render"];
    let generated = call(
        root,
        &args,
        Some(json!({"synth":patch,"output":{"destination":sounds,"filename":"probe.wav"}})),
        0,
    );
    assert_eq!(generated["data"]["frames"], 11520);
    let report = &generated["data"]["synthesis"][0];
    assert_eq!(report["quality"], "ultra");
    assert_eq!(report["working_rate"], 24000 * 16);
    let next = &generated["data"]["search"];
    assert_eq!(next["operation"], "audio_find_similar");
    assert_eq!(
        call(root, &["agent", "audio_index_status"], None, 0)["data"]["dsp"]["indexed"],
        0
    );
    call(
        root,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    call(root, &["agent", "audio_index_control", "build"], None, 0);
    let hits = call(
        root,
        &["agent", "audio_find_similar"],
        Some(next["stdin"].clone()),
        0,
    );
    let hit = &hits["data"]["results"][0];
    assert_eq!(hit["filename"], "probe.wav", "{hits}");
    let media = json!({"asset_ref":hit["asset_ref"],"start_frame":1200,"end_frame":9600});
    let resynth = json!({"duration":0.15,"generators":[{"type":"resynthesis","id":"rs","input":media,"frequency_hz":450,"frame_count":5,"morph":"spectral"}]});
    let out = call(
        root,
        &args,
        Some(
            json!({"synth":resynth,"effects":[{"type":"saturator","drive_db":3}],"output":{"destination":"resynth"}}),
        ),
        0,
    );
    let hz = out["data"]["synthesis"][0]["generators"][0]["root_hz"]
        .as_f64()
        .unwrap();
    assert!((hz - 250.).abs() < 1.);
    assert!(out["data"]["rms"].as_f64().unwrap() > 0.01);
    let exported = call(
        root,
        &["agent", "dsp", "export-rpp"],
        Some(
            json!({"project":{"sample_rate":24000,"tracks":[{"id":"layer","items":[{"takes":[{"synth":patch},{"input":media}]}]}]},"output":{"destination":"export","stems":true}}),
        ),
        0,
    );
    let dir = Path::new(exported["data"]["path"].as_str().unwrap());
    assert!(dir.join("SoundProject.rpp").is_file());
    assert!(
        Path::new(
            exported["data"]["search"]["stdin"]["paths"][0]
                .as_str()
                .unwrap()
        )
        .is_file()
    );
    let project = dir.join("project.json");
    let copy = call(
        root,
        &args,
        Some(json!({"project_file":project,"output":{"destination":"copy"}})),
        0,
    );
    let master = |x: &Value| {
        fs::read(Path::new(x["data"]["path"].as_str().unwrap()).join("Renders/Master.wav")).unwrap()
    };
    assert_eq!(master(&exported), master(&copy));
}

#[test]
fn dsp_synth_tables_preview_and_invalid_combinations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let src =
        json!({"type":"wavetable","id":"w","frames":[{"expr":"sin(phase)"},{"harmonics":[1,0.5]}]});
    let table = json!({"synth":{"table_frames":4,"generators":[src]},"output":{"destination":"tables","filename":"w.wav"}});
    call(root, &["agent", "dsp", "validate"], Some(table.clone()), 0);
    assert!(!root.join("tables").exists());
    let r = call(root, &["agent", "dsp", "render"], Some(table), 0);
    assert_eq!(r["data"]["frames"], 8192);
    assert!(r["data"].get("search").is_none());
    let patch = json!({"duration":0.0625,"generators":[{"type":"wavetable","id":"w","input":{"path":r["data"]["path"]},"position":0.5}]});
    let a = call(
        root,
        &["agent", "dsp", "analyze"],
        Some(json!({"synth":patch,"quality":{"oversampling":8},"options":{"audio_preview":true}})),
        0,
    );
    assert_eq!(a["data"]["audio_preview"]["frames"], 3000);
    assert_eq!(a["data"]["synthesis"][0]["oversampling"], 16);
    for bad in [
        json!({"synth":patch,"input":{"path":"unused.wav"}}),
        json!({"synth":{"table_frames":2,"generators":[src]},"effects":[{"type":"eq"}]}),
        json!({"synth":{"duration":1,"generators":[src],"modulations":[{"source":"missing","target":"w.phase","depth":1}]}}),
        json!({"synth":{"duration":1,"generators":[src],"envelopes":[{"target":"w.level","points":[[0,1],[0,0]]}]}}),
        json!({"synth":{"duration":1,"generators":[{"type":"resynthesis","id":"x","input":{"path":"a.wav","asset_ref":"fake"}}]}}),
    ] {
        let e = call(root, &["agent", "dsp", "validate"], Some(bad), 2);
        assert_eq!(e["error_code"], "INVALID_INPUT");
    }
}

#[test]
fn dsp_bad_options_and_inaudible_requests_are_actionable_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    wav(&root.join("source.wav"), 0);
    let input = json!({"path":"source.wav"});
    for job in [
        json!({"action":"list","tool":"eq"}),
        json!({"action":"validate","project":{"tracks":[]},"effects":[{"type":"eq"}]}),
        json!({"action":"validate","input":input,"effects":[{"type":"filter","mode":"allpass","phase":"linear"}]}),
        json!({"action":"validate","input":input,"effects":[{"type":"eq","phase":"linear","bands":[{"mode":"allpass"}]}]}),
        json!({"action":"validate","input":input,"effects":[{"type":"filter","mode":"allpass","automation":{"phase":[{"frame":320,"value":1,"shape":"step"}]}}]}),
        json!({"action":"describe","tool":"eq","options":{"bnd":1}}),
        json!({"action":"describe","tool":"eq","options":{"sample_rate":1}}),
        json!({"action":"analyze","input":input,"options":{"rows":2}}),
        json!({"action":"analyze","input":input,"options":{"spectrum":true,"fft_size":712}}),
        json!({"action":"validate","input":input,"effects":[{"type":"sample_edit","mode":"invert","fft_size":512}]}),
        json!({"action":"validate","input":input,"effects":[{"type":"spectral_edit","mode":"erase","fft_size":256,"low_hz":10,"high_hz":12}]}),
        json!({"action":"validate","input":input,"effects":[{"type":"spectral_edit","mode":"gain","values":[0]}]}),
    ] {
        let r = call(root, &["agent", "dsp"], Some(job), 2);
        assert_eq!(r["error_code"], "INVALID_INPUT");
    }
}

#[test]
fn dsp_align_reports_polarity_without_moving_audio() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    wav(&root.join("one.wav"), 0);
    let mut bytes = fs::read(root.join("one.wav")).unwrap();
    bytes[44..].fill(0);
    bytes[44 + 1000 * 4..][..2].copy_from_slice(&24000i16.to_le_bytes());
    fs::write(root.join("one.wav"), &bytes).unwrap();
    bytes[44..].fill(0);
    bytes[44 + 1234 * 4..][..2].copy_from_slice(&(-24000i16).to_le_bytes());
    fs::write(root.join("two.wav"), &bytes).unwrap();
    let job = json!({"input":{"path":"one.wav","start_frame":500},"reference":{"path":"two.wav","start_frame":600}});
    let data = call(root, &["agent", "dsp", "align"], Some(job), 0);
    assert_eq!(data["data"]["offset_frames"], 134);
    assert_eq!(data["data"]["polarity"], "inverted");
    assert_eq!(data["data"]["applied"], false);
    assert_eq!(data["data"]["correlation"], -1.);
}

#[test]
fn design_theme_cli_round_trip_and_guarded_deletion() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(root);
    let search = call(root, &["agent", "search", "door"], None, 0);
    let refs = search["data"]["groups"][0]["asset_refs"].clone();
    let create = call(
        root,
        &["agent", "theme", "create", "--name", "开门设计"],
        None,
        0,
    );
    let id = create["data"]["id"].as_str().unwrap();
    let add = call(
        root,
        &["agent", "theme", "add", "--id", id],
        Some(json!({"refs":refs})),
        0,
    );
    assert_eq!(add["data"]["changed"], 2);
    let filters = json!({"design_theme_id":id});
    let filtered = call(
        root,
        &["agent", "search"],
        Some(json!({"query":["door"],"filters":filters,"limit":1,"type":"all"})),
        0,
    );
    assert_eq!(filtered["data"]["groups"][0]["total_count"], 2);
    assert_eq!(filtered["data"]["returned_count"], 1);
    let catalog = call(
        root,
        &["agent", "index"],
        Some(json!({"filters":filters,"type":"all"})),
        0,
    );
    assert_eq!(catalog["data"]["total_matches"], 2);
    assert_eq!(catalog["data"]["groups"][0]["search"]["filters"], filters);
    let other = call(
        root,
        &["agent", "ai-search", "科幻爆炸"],
        Some(json!({"filters":filters})),
        0,
    );
    assert_eq!(other["data"]["returned_count"], 0);
    call(
        root,
        &["agent", "theme", "rename", "--id", id, "--name", "door"],
        None,
        0,
    );
    let page = call(
        root,
        &["agent", "theme", "show", "--id", id, "--limit", "1"],
        None,
        0,
    );
    assert_eq!(page["data"]["theme"]["name"], "door");
    assert_eq!(page["data"]["next_offset"], 1);
    assert!(page["data"]["items"][0]["asset_ref"].is_string());
    call(
        root,
        &["agent", "theme", "remove", "--id", id],
        Some(json!({"refs":refs})),
        0,
    );
    call(root, &["agent", "theme", "delete", "--id", id], None, 2);
    call(
        root,
        &["agent", "theme", "delete", "--id", id, "--confirm"],
        None,
        0,
    );
    let list = call(root, &["agent", "theme", "list"], None, 0);
    assert_eq!(list["data"]["themes"].as_array().unwrap().len(), 1);
    assert_eq!(list["data"]["themes"][0]["name"], "Default");
}

#[test]
fn timbre_agent_build_query_selection_and_original_slice() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    let folder = fixture(p);
    let args = ["agent", "timbre"];
    let build = call(p, &args, Some(json!({"action":"build"})), 0);
    assert_eq!(build["data"]["failed"], 0);
    assert_eq!(build["data"]["indexed"], 5);
    let status = call(p, &["agent", "timbre", "status"], None, 0);
    assert_eq!(status["data"]["indexed"], 5);
    let style = call(p, &["agent", "timbre", "style-status"], None, 0);
    assert_eq!(style["data"]["indexed"], 0);
    assert!(style["data"]["total"].as_u64().unwrap() > 0);
    let search = call(
        p,
        &args,
        Some(
            json!({"action":"search","paths":[folder.join("metal door 开.wav"),folder.join("wood door.BWF")],"limit":3,"mode":"movement","bias":"noise","map":true}),
        ),
        0,
    );
    let hits = search["data"]["results"].as_array().unwrap();
    assert_eq!(hits.len(), 3);
    assert_eq!(search["data"]["map"]["nodes"].as_array().unwrap().len(), 3);
    let record = hits.iter().find(|h| h["sample_rate"] == 8000).unwrap();
    let shifted = call(
        p,
        &args,
        Some(
            json!({"action":"search","paths":[folder.join("metal door 开.wav")],"transpose":true,"dtw":true,
        "mode":"custom","weights":{"timbre":60,"movement":20,"envelope":20,"pitch":0,"overall":0}}),
        ),
        0,
    );
    assert_eq!(shifted["data"]["results"][0]["matches"][0]["semitones"], 0);
    let expanded = call(
        p,
        &args,
        Some(json!({"action":"search","refs":[record["asset_ref"]],"explore":true})),
        0,
    );
    assert!(
        expanded["data"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|f| f["id"] != record["id"])
    );
    let invalid = call(
        p,
        &args,
        Some(json!({"action":"search","weights":{"pitch":112}})),
        2,
    );
    assert_eq!(invalid["error_code"], "INVALID_INPUT");
    let other = call(
        p,
        &args,
        Some(
            json!({"action":"search","refs":[record["asset_ref"]],"start_frame":300,"end_frame":5000,"group_files":false}),
        ),
        0,
    );
    assert!(other["data"]["returned_count"].as_u64().unwrap() > 0);
    assert!(
        other["data"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|h| h["id"] != record["id"])
    );
    let range = &record["matches"][0]["range"];
    let slice = call(
        p,
        &["agent", "export"],
        Some(
            json!({"destination":p.join("exports"),"items":[{"asset_ref":record["asset_ref"],"mode":"slice","start_frame":range["start"],"end_frame":range["end"],"filename":"candidate.wav"}]}),
        ),
        0,
    );
    assert_eq!(slice["success"], true);
    let rendered = audiolib_audio::probe(&p.join("exports/candidate.wav")).unwrap();
    assert_eq!(
        rendered.frames,
        range["end"].as_u64().unwrap() - range["start"].as_u64().unwrap()
    );
    call(p, &args, Some(json!({"action":"search","limit":101})), 2);
    call(
        p,
        &args,
        Some(json!({"action":"search","query":"unrelated"})),
        2,
    );
}

#[test]
fn timbre_p3_opt_in_tools_scope_feedback_and_preview() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    let sounds = fixture(p);
    let tools = call(p, &["agent", "audio_tools"], None, 0);
    assert_eq!(tools["data"]["tools"].as_array().unwrap().len(), 10);
    assert_eq!(tools["data"]["review"]["enabled"], false);
    for t in tools["data"]["tools"].as_array().unwrap() {
        let schema = call(
            p,
            &["agent", "describe", t["name"].as_str().unwrap()],
            None,
            0,
        );
        assert_eq!(schema["data"]["input_schema"], t["inputSchema"]);
    }
    let empty = call(p, &["agent", "audio_index_status"], None, 0);
    assert_eq!(empty["data"]["dsp"]["indexed"], 0);
    assert!(!fs::read_dir(p.join("profile")).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".timbre.")
    }));
    let path = sounds.join("water");
    std::fs::create_dir_all(&path).unwrap();
    wav(&path.join("bubble.wav"), 12);
    call(
        p,
        &["agent", "scan", "--path", path.to_str().unwrap()],
        None,
        0,
    );
    let built = call(
        p,
        &[
            "agent",
            "audio_index_control",
            "build",
            "--folder-path",
            path.to_str().unwrap(),
        ],
        None,
        0,
    );
    assert_eq!(built["data"]["total"], 1);
    assert_eq!(built["data"]["source_key"], empty["data"]["source_key"]);
    let folder = &built["data"]["folder_id"];
    let seed = sounds.join("metal door 开.wav");
    let search = call(
        p,
        &["agent", "audio_find_similar"],
        Some(json!({"paths":[seed],"folder_id":folder,"keyword":"bubble"})),
        0,
    );
    assert_eq!(search["warnings"][0], "DSP_ONLY");
    let item = &search["data"]["results"][0];
    assert_eq!(item["filename"], "bubble.wav");
    assert_eq!(item["evidence"]["keyword_fraction"], 1.);
    let explicit_dsp = call(
        p,
        &[
            "agent",
            "audio_find_similar",
            "--style",
            "false",
            "--paths",
            seed.to_str().unwrap(),
        ],
        None,
        0,
    );
    assert_eq!(explicit_dsp["data"]["channel"], "dsp384");
    assert_eq!(
        explicit_dsp["data"]["results"][0]["reference"],
        item["reference"]
    );
    assert_eq!(
        explicit_dsp["data"]["results"][0]["evidence"]["dsp384"]["rank"],
        1
    );
    let inventory = call(
        p,
        &["agent", "audio_index_inventory", "--limit", "1"],
        None,
        0,
    );
    assert_eq!(inventory["data"]["coverage"]["files"], 1);
    assert_eq!(inventory["data"]["folders"].as_array().unwrap().len(), 1);
    assert!(inventory["data"]["storage"]["dsp_disk"].as_u64().unwrap() > 0);
    let model = call(p, &["agent", "audio_style_status"], None, 0);
    assert_eq!(model["data"]["dimensions"], 128);
    assert!(model["data"]["device"].is_string());
    assert!(model["data"]["gpu_runtime"].is_boolean());
    call(p, &["agent", "audio_style_install"], None, 2);
    call(
        p,
        &["agent", "audio_style_install", "--device", "cuda"],
        None,
        2,
    );
    call(
        p,
        &[
            "agent",
            "audio_style_install",
            "--device",
            "arbitrary",
            "--confirm",
        ],
        None,
        2,
    );
    call(
        p,
        &["agent", "audio_index_control", "release-memory"],
        None,
        2,
    );
    let preview = call(
        p,
        &[
            "agent",
            "audio_preview_batch",
            "--paths",
            seed.to_str().unwrap(),
        ],
        None,
        0,
    );
    assert!(
        preview["data"]["items"][0]["wav_base64"]
            .as_str()
            .unwrap()
            .starts_with("UklG")
    );
    let negative = path.join("bubble.wav");
    let mixed = call(
        p,
        &["agent", "audio_refine"],
        Some(json!({"channel":"dsp384","references":[
            {"path":seed,"role":"positive"},{"path":negative,"role":"negative"}
        ]})),
        0,
    );
    let ev = &mixed["data"]["results"][0]["evidence"];
    assert!(ev["positive"].as_f64().unwrap() > 0. && ev["negative"].as_f64().unwrap() > 0.);
    let flags = call(
        p,
        &[
            "agent",
            "audio_refine",
            "--positive-paths",
            seed.to_str().unwrap(),
            "--negative-paths",
            negative.to_str().unwrap(),
        ],
        None,
        0,
    );
    assert_eq!(flags["data"]["results"][0]["reference"], item["reference"]);
    for invalid in [
        json!({"references":[{"path":seed,"role":"negative"}]}),
        json!({"references":[{"path":seed,"role":"positive"},{"path":seed,"role":"negative"}]}),
        json!({"references":[{"path":seed,"asset_ref":item["asset_ref"]}]}),
        json!({"references":[{"path":seed,"start_frame":1}]}),
        json!({"references":[{"path":seed}],"paths":[seed]}),
        json!({"references":[{"path":seed,"role":"other"}]}),
        json!({"positive_paths":[seed],"start_frame":1,"end_frame":10}),
        json!({"paths":[seed],"channel":"style128","dtw":false}),
        json!({"paths":[seed],"prefer":true}),
        json!({"paths":[seed],"weights":{"timbre":100}}),
    ] {
        call(p, &["agent", "audio_find_similar"], Some(invalid), 2);
    }
    let id = &item["asset_ref"];
    let file = call(
        p,
        &["agent", "info", "--ref", id.as_str().unwrap()],
        None,
        0,
    );
    let album = &file["data"]["album_id"];
    assert!(album.is_number());
    let album_build = call(
        p,
        &["agent", "timbre"],
        Some(json!({"action":"build","album_id":album})),
        0,
    );
    assert_eq!(album_build["data"]["total"], 1);
    call(
        p,
        &["agent", "audio_index_control"],
        Some(json!({"action":"build","album_id":album,"folder_id":folder})),
        2,
    );
    call(
        p,
        &["agent", "audio_index_control"],
        Some(json!({"action":"build","folder_path":"unavailable"})),
        2,
    );
    let clip = json!({"asset_ref":id,"start_frame":800,"end_frame":4000});
    let preview = call(
        p,
        &["agent", "audio_preview_batch"],
        Some(json!({"items":[clip.clone(),clip],"preview_ms":200})),
        0,
    );
    assert_eq!(preview["data"]["returned_count"], 2);
    assert_eq!(preview["data"]["items"][0]["end_frame"], 2400);
    assert!(
        preview["data"]["items"][0]["wav_base64"]
            .as_str()
            .unwrap()
            .starts_with("UklG")
    );
    call(
        p,
        &["agent", "audio_preview_batch"],
        Some(json!({"refs":[id],"preview_ms":5001})),
        2,
    );
    call(
        p,
        &["agent", "audio_preview_batch"],
        Some(json!({"refs":[id],"action":"build"})),
        2,
    );
    let analysis = call(
        p,
        &["agent", "audio_analyze"],
        Some(json!({"asset_ref":id})),
        0,
    );
    assert!(analysis["data"]["items"][0]["summary"]["duration_ms"].is_number());
    let comparison = call(
        p,
        &["agent", "audio_compare"],
        Some(json!({"refs":[id],"paths":[seed]})),
        0,
    );
    assert!(comparison["data"]["items"][1]["versus_first"]["envelope_distance"].is_number());
    call(
        p,
        &["agent", "scan", "--path", sounds.to_str().unwrap()],
        None,
        0,
    );
    let unchanged = call(p, &["agent", "timbre", "status"], None, 0);
    assert_eq!(unchanged["data"]["indexed"], 1);
    call(p, &["agent", "timbre", "build"], None, 0);
    let refine = call(
        p,
        &["agent", "audio_refine"],
        Some(json!({"paths":[seed],"negative":[clip],"keyword":"glass","channel":"dsp384"})),
        0,
    );
    let hits = refine["data"]["results"].as_array().unwrap();
    assert!(!hits.is_empty() && hits.iter().all(|r| r["asset_ref"] != *id));
    let mut avoid = item["reference"].clone();
    avoid["role"] = json!("negative");
    let again = call(
        p,
        &["agent", "audio_refine"],
        Some(json!({"references":[{"path":seed},avoid]})),
        0,
    );
    assert_eq!(again["data"]["returned_count"], hits.len());
    assert!(
        again["data"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["asset_ref"] != *id)
    );
    call(
        p,
        &["agent", "audio_refine"],
        Some(json!({"asset_ref":id})),
        2,
    );
    call(
        p,
        &["agent", "audio_find_similar"],
        Some(json!({"asset_ref":id,"keyword":"人".repeat(501)})),
        2,
    );
}

#[test]
#[ignore = "requires local Style 128 model pack"]
fn timbre_local_joint_style_reuses_both_indexes() {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    let sounds = fixture(p);
    let folder = sounds.join("joint");
    fs::create_dir_all(&folder).unwrap();
    for i in 0..18 {
        wav(&folder.join(format!("{i}.wav")), i);
    }
    call(
        p,
        &["agent", "scan", "--path", folder.to_str().unwrap()],
        None,
        0,
    );
    let run = || {
        call(
            p,
            &[
                "agent",
                "audio_index_control",
                "joint-build",
                "--folder-path",
                folder.to_str().unwrap(),
            ],
            None,
            0,
        )
    };
    let first = run();
    let data = &first["data"];
    assert_eq!(data["dsp"]["total"], 18);
    assert_eq!(data["dsp"]["failed"], 0);
    assert_eq!(data["style"]["coverage"]["leased"], 0);
    assert_eq!(data["style"]["processed"], 18);
    let second = run();
    assert_eq!(second["data"]["style"]["processed"], 0);
    assert_eq!(second["data"]["style"]["spectrum_bytes"], 0);
    assert_eq!(second["data"]["dsp"]["input_bytes"], 0);
    let style = call(
        p,
        &["agent", "audio_find_similar"],
        Some(json!({"paths":[folder.join("0.wav")],"style":true})),
        0,
    );
    let item = &style["data"]["results"][0];
    assert_eq!(item["evidence"]["style128"]["rank"], 1);
    let refined = call(
        p,
        &["agent", "audio_refine"],
        Some(json!({"references":[{"path":folder.join("0.wav")},
            {"asset_ref":item["reference"]["asset_ref"],"role":"negative"}],
            "channel":"both","map":true})),
        0,
    );
    let data = &refined["data"];
    assert_eq!(data["returned_count"], 3);
    assert_eq!(data["map"]["nodes"].as_array().unwrap().len(), 3);
    assert!(
        data["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["asset_ref"] != item["asset_ref"]
                && r["reference"]["start_frame"].is_number())
    );
}

#[test]
fn action_contracts_and_direct_queries_work_without_personal_state() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    for (op, args) in [
        ("theme", json!({"action":"show"})),
        (
            "search",
            json!({"queries":[{"text":"click","kind":"layer"}]}),
        ),
        (
            "search",
            json!({"queries":[{"text":"click","kind":"layer","layer":"  "}]}),
        ),
        (
            "search",
            json!({"queries":[{"text":"click","layer":"x".repeat(41)}]}),
        ),
        (
            "search",
            json!({"query":["click"],"queries":[{"text":"snap"}]}),
        ),
        ("audio_compare", json!({"asset_ref":"only-one"})),
        ("edit", json!({"refs":["no-changes"]})),
        (
            "search",
            json!({"query":["door"],"filters":{"design_theme_id":"invalid"}}),
        ),
        ("desktop", json!({"action":"select"})),
        ("playback", json!({"action":"volume","volume":2})),
        (
            "waveform",
            json!({"ref":"unknown","metrics":true,"quality":"cached"}),
        ),
        ("dsp", json!({"action":"list","jobs":[{}]})),
        (
            "skill",
            json!({"action":"check","destination":"skills","bind_cli":true}),
        ),
    ] {
        assert_eq!(
            call(root, &["agent", op], Some(args), 2)["error_code"],
            "INVALID_INPUT"
        );
    }
    fixture(root);
    let before = root.join("profile/play-history");
    assert!(!before.exists());
    let history = call(root, &["agent", "history", "--kind", "plays"], None, 0);
    assert_eq!(history["data"], json!([]));
    assert!(!before.exists());
    let plan = call(root, &["agent", "suggest", "科幻爆炸"], None, 0);
    let found = call(
        root,
        &["agent", "search"],
        Some(plan["data"]["search"]["stdin"].clone()),
        0,
    );
    assert!(found["data"]["returned_count"].as_u64().unwrap() > 0);
    let asset = &found["data"]["results"][0]["asset_ref"];
    let preview = call(
        root,
        &["agent", "edit"],
        Some(json!({"refs":[asset],"notes":"preview","dry_run":true})),
        0,
    );
    let info = call(
        root,
        &["agent", "info", "--ref", asset.as_str().unwrap()],
        None,
        0,
    );
    assert_eq!(info["data"]["notes"], preview["data"]["before"][0]["notes"]);
    assert_ne!(info["data"]["notes"], "preview");
}

#[test]
fn remote_edits_never_downgrade_after_conflict_or_missing_endpoint() {
    use audiolib_core::{
        DataProvider,
        config::{ActiveSource, AppConfig},
    };
    use audiolib_remote::{CacheState, RemoteCache};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fixture(root);
    let writes = Arc::new(AtomicUsize::new(0));
    let seen = writes.clone();
    let format = audiolib_core::compatibility::LibraryFormat::target();
    let snapshot = audiolib_core::compatibility::SnapshotFormat {
        id: format.snapshot_format_id().unwrap(),
        format,
    };
    let http = mock_http(std::time::Duration::ZERO, move |req| {
        let (status, body) = match req
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
        {
            "/api/v1/library" => (
                "200 OK",
                json!({"library_id":"p1","schema_version":8,"snapshot_format":snapshot,"identity_bound_writes":true,"revision":7}),
            ),
            "/api/v1/health" => (
                "200 OK",
                json!({"status":"ok","version":env!("CARGO_PKG_VERSION")}),
            ),
            "/api/v1/capabilities" => (
                "200 OK",
                json!({"compatibility":audiolib_core::compatibility::compatibility_manifest()}),
            ),
            "/api/v1/audio/metadata/batch/conditional" => {
                let body: Value =
                    serde_json::from_str(req.split_once("\r\n\r\n").unwrap().1).unwrap();
                assert_eq!(body["expected_revision"], 7);
                assert_eq!(body["request"]["patch"]["notes"], "test");
                if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                    (
                        "409 Conflict",
                        json!({"error_code":"CONFLICT","message":"stale"}),
                    )
                } else {
                    (
                        "404 Not Found",
                        json!({"error_code":"NOT_FOUND","message":"unsupported"}),
                    )
                }
            }
            other => panic!("Unexpected request to {other}"),
        };
        (
            status,
            body.to_string().into_bytes(),
            "Content-Type: application/json".into(),
        )
    });
    let profile = root.join("profile");
    let mut cfg = AppConfig::load_in(profile.clone()).unwrap();
    let id = cfg.data_source.add_profile("test", &http.url).unwrap();
    cfg.data_source.profile_mut(&id).unwrap().library_id = Some("p1".into());
    cfg.data_source
        .set_active(&ActiveSource::Profile(id))
        .unwrap();
    cfg.save().unwrap();
    let cache = RemoteCache::new(&profile);
    let state = CacheState {
        library_id: "p1".into(),
        server_url: cfg.data_source.server_url.clone(),
        revision: 7,
        schema_version: 8,
        database_file: "snapshot.db".into(),
        ..Default::default()
    };
    fs::create_dir_all(cache.library_dir("p1")).unwrap();
    audiolib_db::SqliteProvider::open(&profile.join("library.db"))
        .unwrap()
        .backup_library(&cache.database_path(&state))
        .unwrap();
    cache.save_state(&state).unwrap();
    let results = call(root, &["agent", "search", "metal"], None, 0);
    let asset = results["data"]["results"][0]["asset_ref"].as_str().unwrap();
    let command = json!({"refs":[asset],"expected_revision":results["data"]["snapshot_revision"],"notes":"test"});
    for code in ["CONFLICT", "REMOTE_FAILED"] {
        let result = call(root, &["agent", "edit"], Some(command.clone()), 1);
        assert_eq!(result["error_code"], code, "{result}");
    }
    assert_eq!(writes.load(Ordering::SeqCst), 2);
    assert_ne!(
        call(root, &["agent", "info", "--ref", asset], None, 0)["data"]["notes"],
        "test"
    );
}
