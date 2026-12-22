// app/audiolib-cli/src/agent/assets.rs
//! Original material only. Stage next to the destination and publish without replacing.
use super::*;
use audiolib_core::AudioFrameRange;
use audiolib_remote::{DEFAULT_DOWNLOAD_CACHE_BYTES, DownloadCache, DownloadItem, OriginalVersion};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::Path,
};

fn check(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Acquire), "CANCELLED");
    Ok(())
}

pub(super) fn local(lib: &Library, file: &AudioFile) -> Result<PathBuf> {
    let path = audiolib_core::validate_audio_path(
        Path::new(&file.file_path),
        &lib.cfg.allowed_scan_roots,
    )?;
    let meta = fs::metadata(&path)?;
    ensure!(
        meta.len() == file.file_size
            && file.source_mtime_ns.is_none_or(|stamp| {
                meta.modified()
                    .ok()
                    .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                    .is_some_and(|d| d.as_nanos() == stamp as u128)
            }),
        "STALE_ASSET: source changed, rescan before using this asset"
    );
    Ok(path)
}
pub(super) fn remote(
    lib: &Library,
    file: &AudioFile,
) -> Result<(DownloadCache, DownloadItem, crate::audio_wait::AudioWait)> {
    let client = lib.client()?;
    let item = DownloadItem {
        source: client.download_source(file.id),
        file: file.clone(),
    };
    Ok((
        DownloadCache::new(lib.cfg.paths.cache.clone(), DEFAULT_DOWNLOAD_CACHE_BYTES),
        item,
        crate::audio_wait::AudioWait::start(&client, &file.file_path),
    ))
}

fn publish(stage: PathBuf, dir: &Path, name: &str) -> Result<PathBuf> {
    let mut temp = tempfile::TempPath::try_from_path(stage)?;
    let (stem, ext) = name
        .rsplit_once('.')
        .context("INVALID_INPUT: filename needs an extension")?;
    ensure!(
        !stem.is_empty()
            && !ext.is_empty()
            && name == audiolib_remote::sanitize_filename(name, "asset.wav"),
        "INVALID_INPUT: unsafe filename"
    );
    for number in 0..10_000 {
        let path = dir.join(if number == 0 {
            name.to_owned()
        } else {
            let suffix = format!("_{number:03}.{ext}");
            let end = stem.floor_char_boundary(255usize.saturating_sub(suffix.len()));
            format!("{}{suffix}", &stem[..end])
        });
        match temp.persist_noclobber(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => temp = e.path,
            Err(e) => return Err(e.error.into()),
        }
    }
    bail!("No available output name")
}

fn interval(item: &Value, rate: u32, total: u64) -> Result<Option<AudioFrameRange>> {
    let seconds = item.get("start_seconds").is_some() || item.get("end_seconds").is_some();
    let frames = item.get("start_frame").is_some() || item.get("end_frame").is_some();
    if item["mode"] == "copy" {
        ensure!(
            !seconds && !frames,
            "INVALID_INPUT: copy does not accept a range"
        );
        return Ok(None);
    }
    ensure!(
        seconds != frames,
        "INVALID_INPUT: slice needs exactly one interval"
    );
    let range = if seconds {
        AudioFrameRange::from_seconds(
            item["start_seconds"]
                .as_f64()
                .context("INVALID_INPUT: start_seconds")?,
            item["end_seconds"]
                .as_f64()
                .context("INVALID_INPUT: end_seconds")?,
            rate,
            total,
        )?
    } else {
        AudioFrameRange {
            start_frame: item["start_frame"]
                .as_u64()
                .context("INVALID_INPUT: start_frame")?,
            end_frame: item["end_frame"]
                .as_u64()
                .context("INVALID_INPUT: end_frame")?,
            sample_rate: rate,
        }
    };
    range.validate(total)?;
    Ok(Some(range))
}

fn copy_original(source: &Path, stage: &Path, cancel: &AtomicBool) -> Result<()> {
    let mut input = File::open(source)?;
    let before = input.metadata()?;
    let mut output = File::create_new(stage)?;
    let mut buf = vec![0; 256 * 1024];
    loop {
        check(cancel)?;
        let len = input.read(&mut buf)?;
        if len == 0 {
            break;
        }
        output.write_all(&buf[..len])?;
    }
    output.sync_all()?;
    let after = fs::metadata(source)?;
    ensure!(
        output.metadata()?.len() == before.len()
            && before.len() == after.len()
            && before.modified()? == after.modified()?
            && before.created().ok() == after.created().ok(),
        "STALE_ASSET: original changed during copy"
    );
    Ok(())
}

fn export_one(
    lib: &Library,
    item: &Value,
    dir: &Path,
    selection: &Value,
    cancel: &AtomicBool,
) -> Result<Value> {
    check(cancel)?;
    let reference = string(item, "asset_ref")?;
    let file = lib.record(reference)?;
    ensure!(!file.missing, "STALE_ASSET: missing source");
    let sanitized = audiolib_remote::sanitize_filename(&file.filename, "audio.wav");
    let (stem, ext) = sanitized
        .rsplit_once('.')
        .context("INVALID_INPUT: asset filename")?;
    let is_slice = item["mode"] == "slice";
    let default = if is_slice {
        // Reserve room for the slice and collision suffixes under the shared
        // filename limit and for multibyte names on byte-limited filesystems.
        let stem: String = stem[..stem.floor_char_boundary(235)]
            .chars()
            .take(160)
            .collect();
        format!("{stem}_slice_001.wav")
    } else {
        sanitized.clone()
    };
    let name = item["filename"].as_str().unwrap_or(&default);
    ensure!(
        name == audiolib_remote::sanitize_filename(name, "audio.wav")
            && name.rsplit_once('.').is_some_and(|(s, e)| !s.is_empty()
                && e.eq_ignore_ascii_case(if is_slice { "wav" } else { ext })),
        "INVALID_INPUT: unsafe filename or extension mismatch"
    );
    let work = tempfile::Builder::new()
        .prefix(".audiolib-agent-")
        .tempdir_in(dir)?;
    let stage = work
        .path()
        .join(format!("output.{}", if is_slice { "wav" } else { ext }));
    let mut range = None;
    let mut short = false;
    let pinned;
    let original = if let Some(state) = &lib.state {
        let (cache, download, _wait) = remote(lib, &file)?;
        let version = if let Some(etag) = selection["etag"].as_str() {
            let expected = OriginalVersion {
                etag: etag.into(),
                length: selection["length"].as_u64().context("STALE_SELECTION")?,
                offline: false,
            };
            let got = cache.original_version_expected(
                &state.library_id,
                file.id,
                &download.source,
                cancel,
                &expected,
            )?;
            ensure!(
                got.etag == expected.etag && got.length == expected.length,
                "STALE_SELECTION: original changed"
            );
            got
        } else {
            cache.original_version(&state.library_id, file.id, &download.source, cancel)?
        };
        ensure!(
            version.length == file.file_size,
            "STALE_ASSET: sync updated original"
        );
        if is_slice {
            // A cold short WAV can be rendered without downloading the full original.
            // pcm_wave_slice validates the range against the actual header.
            let candidate = interval(item, file.sample_rate, u64::MAX)?.unwrap();
            if let Some(bytes) =
                audiolib_remote::short_pcm_slice(&cache, &download, &version, candidate, cancel)?
            {
                File::create_new(&stage)?.write_all(&bytes)?;
                range = Some(candidate);
                short = true;
            }
        }
        if short {
            None
        } else {
            pinned = cache.prepare_owned_original_version(
                &state.library_id,
                &download,
                None,
                (&work.path().join(format!("source.{ext}")), &version),
                &mut |_| {},
                cancel,
            )?;
            Some(pinned.path.clone())
        }
    } else {
        Some(local(lib, &file)?)
    };
    if let Some(path) = original {
        let meta = audiolib_audio::probe(&path)?;
        ensure!(
            meta.sample_rate == file.sample_rate && meta.channels == file.channels,
            "STALE_ASSET: source format changed"
        );
        range = interval(item, meta.sample_rate, meta.frames)?;
        if let Some(r) = range {
            audiolib_audio::export_audio_slice(&path, &stage, r, cancel, &mut |_, _| {})?;
        } else {
            copy_original(&path, &stage, cancel)?
        }
    }
    let meta = audiolib_audio::probe(&stage)?;
    if let Some(r) = range {
        ensure!(
            meta.frames == r.end_frame - r.start_frame
                && meta.sample_rate == r.sample_rate
                && meta.channels == file.channels,
            "Export did not match the requested source interval"
        );
    }
    if lib.state.is_none() {
        // Check again after decoding to reject replacements during a long slice.
        local(lib, &file)?;
    }
    if !selection.is_null() {
        ensure!(
            selection == &desktop(json!({"command":"agent","action":"context"}))?["selection"],
            "STALE_SELECTION: selection changed"
        );
    }
    check(cancel)?;
    let output = publish(stage, dir, name)?;
    Ok(
        json!({"success":true,"asset_ref":reference,"original":file.filename,"path":output,"mode":item["mode"],
        "range":range,"frames":meta.frames,"sample_rate":meta.sample_rate,"channels":meta.channels,"bit_depth":meta.bit_depth}),
    )
}

pub(super) fn run(lib: &Library, op: &str, input: &Value, cancel: &AtomicBool) -> Result<Value> {
    if op != "export" {
        let reference = string(input, "ref")?;
        let file = lib.record(reference)?;
        ensure!(!file.missing, "STALE_ASSET: missing source");
        let path = if let Some(state) = &lib.state {
            let (cache, item, _wait) = remote(lib, &file)?;
            cache.ensure(&state.library_id, &item, None, &mut |_, _| {}, cancel)?
        } else {
            local(lib, &file)?
        };
        let meta = audiolib_audio::probe(&path)?;
        ensure!(
            meta.channels == file.channels
                && meta.sample_rate == file.sample_rate
                && fs::metadata(&path)?.len() == file.file_size,
            "STALE_ASSET: source changed"
        );
        let mut result = json!({"path":path,"asset_ref":reference,"cached":lib.state.is_some()});
        if op == "probe" {
            result["audio"] = json!(meta);
        }
        return Ok(result);
    }
    ensure!(
        (input["selection"] == true) != input["items"].is_array(),
        "INVALID_INPUT: supply items or --selection"
    );
    let mut selection = Value::Null;
    let items = if input["selection"] == true {
        let ctx = desktop(json!({"command":"agent","action":"context"}))?;
        ensure!(
            ctx["source_key"] == lib.key && ctx["selection"].is_object(),
            "STALE_SELECTION: no selection in this library"
        );
        selection = ctx["selection"].clone();
        vec![
            json!({"asset_ref":selection["asset_ref"],"mode":"slice","start_frame":selection["range"]["start_frame"],"end_frame":selection["range"]["end_frame"]}),
        ]
    } else {
        input["items"].as_array().unwrap().clone()
    };
    let dest = Path::new(string(input, "destination")?);
    fs::create_dir_all(dest)?;
    let dir = dest.canonicalize()?;
    let mut rows = Vec::new();
    let mut failed = 0;
    for item in items {
        match export_one(lib, &item, &dir, &selection, cancel) {
            Ok(row) => rows.push(row),
            Err(e) => {
                failed += 1;
                rows.push(json!({"asset_ref":item["asset_ref"],"success":false,"error_code":code(&e),"error":format!("{e:#}")}));
            }
        }
    }
    let mut data = json!({"items":rows,"failed":failed,"succeeded":rows.len()-failed});
    if input["manifest"] != false {
        let saved = (|| -> Result<PathBuf> {
            let work = tempfile::tempdir_in(&dir)?;
            let stage = work.path().join("manifest.json");
            fs::write(&stage, serde_json::to_vec_pretty(&data)?)?;
            publish(stage, &dir, "audiolib-manifest.json")
        })();
        match saved {
            Ok(path) => data["manifest"] = json!(path),
            Err(e) => {
                data["manifest_error"] = json!(e.to_string());
                failed += 1;
            }
        }
    }
    if failed == 0 {
        return Ok(data);
    }
    let mut reply =
        audiolib_core::failure("One or more exports failed; inspect items before retrying");
    reply["data"] = data;
    reply["error_code"] = json!(if cancel.load(Ordering::Acquire) {
        "CANCELLED"
    } else if reply["data"]["succeeded"] == 0 {
        "EXPORT_FAILED"
    } else {
        "PARTIAL_FAILURE"
    });
    Ok(reply)
}
