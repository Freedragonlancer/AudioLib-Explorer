// app/audiolib-cli/src/agent/reapeaks.rs
//! CLI adapter for the shared Cockos codec.
use super::*;
use audiolib_audio::reapeaks::Header;
use std::{fs::File, path::Path};

pub(super) fn read(input: &Value, cancel: &AtomicBool) -> Result<Value> {
    let path = Path::new(string(input, "path")?);
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("reapeaks"))
            && path.is_file(),
        "INVALID_INPUT: expected a regular .reapeaks file"
    );
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let h = Header::read(&mut file).context("INVALID_PEAKS: invalid directory")?;
    let q = waveform::query(input, h.sample_rate, h.channels)?;
    let start = q.start_frame.unwrap_or(0);
    let end = q.end_frame.unwrap_or(h.coverage());
    ensure!(
        start < end
            && end <= h.coverage()
            && (end.div_ceil(u64::from(h.stride())) - start / u64::from(h.stride()))
                * u64::from(h.channels)
                <= 16_777_216,
        "INVALID_INPUT: narrow the requested range within cached coverage"
    );
    let env = h
        .envelope(&mut file, start, end, q.buckets, q.colors, cancel)
        .context("INVALID_PEAKS: bad peak data")?;
    let mut result = waveform::render(&env.wave, env.start, "reapeaks", input, false)?;
    if let Some(level) = input["analysis_level"].as_u64() {
        let level = level as usize;
        let step = u64::from(
            h.levels
                .get(level)
                .filter(|m| m.division > 0)
                .context("INVALID_INPUT: missing analysis level")?
                .division
                .unsigned_abs(),
        );
        let first = start / step;
        let count = end.div_ceil(step) - first;
        ensure!(
            count * u64::from(h.channels) <= 4096,
            "INVALID_INPUT: narrow analysis range to 4096 channel-columns"
        );
        let extra = h
            .analysis(&mut file, level, first as u32, count as u32)
            .context("INVALID_PEAKS: invalid auxiliary data")?;
        let bins: Vec<_> = extra
            .spectrogram
            .iter()
            .map(|values| values.as_slice())
            .collect();
        result["analysis"] = json!({"start_frame":first*step,"bucket_frames":step,"layout":"time_channel","spectrogram_12bit":bins,"loudness_mean_square_ms":extra.loudness});
    }
    let after = std::fs::metadata(path)?;
    ensure!(
        meta.len() == after.len() && meta.modified()? == after.modified()?,
        "SOURCE_CHANGED: cache changed during analysis"
    );
    result["total_frames"] = Value::Null;
    result["cache"] = json!({"format":if h.large{"RPKL"}else{"RPKN"},"native_bucket_frames":h.stride(),
        "coverage_frames_upper_bound":h.coverage(),"source_verified":false,
        "source_size_low32":h.stamp.size,"source_mtime_low32":h.stamp.modified,
        "levels":h.levels.iter().map(|m|[i64::from(m.division),i64::from(m.count)]).collect::<Vec<_>>(),
        "spectral_buckets":h.spectral_count().filter(|n|q.colors && *n>0),"rms_available":false});
    Ok(result)
}

/// Explicit shared writes only. A remote record never supplies a local filesystem path.
pub(super) fn build(lib: &Library, input: &Value, cancel: &AtomicBool) -> Result<Value> {
    use audiolib_audio::reapeaks::discovery::{
        adjacent, configured_root, generate_with_loudness, hashed,
    };
    ensure!(
        lib.state.is_none(),
        "INVALID_INPUT: export remote originals first, then build on the local copy"
    );
    let reference = string(input, "ref")?;
    let file = lib.record(reference)?;
    ensure!(!file.missing, "STALE_ASSET: missing source");
    let path = assets::local(lib, &file)?;
    let path = std::path::absolute(path)?;
    let mode = string(input, "mode")?;
    let target = match mode {
        "adjacent" => adjacent(&path),
        "shared" => hashed(
            &configured_root()
                .context("INVALID_INPUT: configure an absolute REAPER cache directory")?,
            &path,
        ),
        "private" => hashed(&lib.cfg.paths.cache.join("reapeaks"), &path),
        _ => bail!("INVALID_INPUT: unknown publication mode"),
    };
    let pps = input["peaks_per_second"].as_u64().unwrap_or(300) as u32;
    ensure!(
        !target.try_exists()?,
        "ALREADY_EXISTS: existing cache preserved"
    );
    generate_with_loudness(&path, &target, pps, input["loudness"] == true, cancel)?;
    let header = Header::read(&mut File::open(&target)?)?;
    Ok(json!({"asset_ref":reference,"mode":mode,"path":target,
        "format":if header.large{"RPKL"}else{"RPKN"},"sample_rate":header.sample_rate,
        "channels":header.channels,"native_bucket_frames":header.stride(),"levels":header.levels.len()}))
}
