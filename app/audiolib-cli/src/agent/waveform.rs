// app/audiolib-cli/src/agent/waveform.rs
//! Agent Waveform v1. Keep original linear amplitudes, frame positions and channel order.
use super::*;
use audiolib_audio::{WaveformData, WaveformPeak};
use audiolib_core::AudioFrameRange;
use audiolib_remote::{WaveformQuery, WaveformReply};
use serde::Deserialize;

pub(super) fn query(input: &Value, rate: u32, channels: u16) -> Result<WaveformQuery> {
    let buckets = input["buckets"].as_u64().unwrap_or(128) as u32;
    ensure!(channels > 0 && rate > 0, "INVALID_WAVEFORM: empty format");
    ensure!(
        u32::from(channels) * buckets <= 32768,
        "INVALID_INPUT: reduce buckets for this channel count"
    );
    let mut q = WaveformQuery {
        buckets,
        colors: input["colors"] != false,
        start_frame: input["start_frame"].as_u64(),
        end_frame: input["end_frame"].as_u64(),
    };
    if let (Some(a), Some(b)) = (
        input["start_seconds"].as_f64(),
        input["end_seconds"].as_f64(),
    ) {
        let range = AudioFrameRange::from_seconds(a, b, rate, u64::MAX)?;
        q.start_frame = Some(range.start_frame);
        q.end_frame = Some(range.end_frame);
    }
    Ok(q)
}

#[derive(Deserialize)]
struct Resolved {
    #[serde(flatten)]
    wave: WaveformData,
    start_frame: u64,
    end_frame: u64,
    total_frames: u64,
}

pub(super) fn run(lib: &Library, input: &Value, cancel: &AtomicBool) -> Result<Value> {
    let reference = string(input, "ref")?;
    let file = lib.record(reference)?;
    ensure!(!file.missing, "STALE_ASSET: missing source");
    let q = query(input, file.sample_rate, file.channels)?;
    let start = q.start_frame.unwrap_or(0);
    let remote = lib.state.is_some();
    let mut r = if remote {
        let reply = lib.client()?.waveform(file.id, &q, None, cancel)?;
        let WaveformReply::Data { json, .. } = reply else {
            bail!("INVALID_WAVEFORM: empty response")
        };
        serde_json::from_slice::<Resolved>(&json)
            .context("INVALID_WAVEFORM: invalid server response")?
    } else {
        let path = assets::local(lib, &file)?;
        let handle = std::fs::File::open(&path)?;
        let (wave, total_frames) = audiolib_audio::waveform_file_range(
            handle,
            start,
            q.end_frame,
            q.buckets,
            q.colors,
            cancel,
        )?;
        ensure!(
            assets::local(lib, &file)? == path,
            "STALE_ASSET: changed during analysis"
        );
        Resolved {
            start_frame: start,
            end_frame: start + wave.frames,
            total_frames,
            wave,
        }
    };
    let w = &mut r.wave;
    if !q.colors {
        for p in w.peaks.iter_mut().flatten() {
            p.color = None;
        }
    }
    ensure!(
        file.channels == w.channels && file.sample_rate == w.sample_rate,
        "STALE_ASSET: source format changed"
    );
    let end = q.end_frame.unwrap_or(r.total_frames).min(r.total_frames);
    ensure!(
        start < end
            && r.start_frame == start
            && r.end_frame == end
            && w.frames == end - start
            && u64::from(w.samples_per_pixel) == w.frames.div_ceil(u64::from(q.buckets)),
        "INVALID_WAVEFORM: unexpected coverage"
    );
    if input.get("end_frame").is_some() {
        ensure!(
            q.end_frame == Some(end),
            "INVALID_INPUT: end_frame exceeds original"
        );
    }
    let mut result = render(
        w,
        start,
        if remote {
            "audiolib_server"
        } else {
            "audiolib_local"
        },
        input,
        true,
    )?;
    result["asset_ref"] = json!(reference);
    result["total_frames"] = json!(r.total_frames);
    Ok(result)
}

fn db(x: f64) -> Option<f64> {
    (x > 0.).then(|| 20. * x.log10())
}
fn amplitude(p: &WaveformPeak) -> f32 {
    p.min.abs().max(p.max.abs())
}

fn summary(row: &[WaveformPeak], frames: u64, step: u64, start: u64, pcm: bool) -> Value {
    let mut best = 0;
    let mut sum = 0.;
    let mut levels = Vec::new();
    for (i, p) in row.iter().enumerate() {
        if amplitude(p) > amplitude(&row[best]) {
            best = i;
        }
        // The last bucket may contain only one frame.
        let n = step.min(frames - i as u64 * step);
        sum += f64::from(p.rms).powi(2) * n as f64;
        if pcm && let Some(x) = db(f64::from(p.rms)) {
            levels.push(x);
        }
    }
    let peak = db(f64::from(amplitude(&row[best])));
    let rms = pcm.then(|| db((sum / frames as f64).sqrt())).flatten();
    let position = start + best as u64 * step;
    levels.sort_unstable_by(f64::total_cmp);
    let span = (!levels.is_empty()).then(|| {
        let percentile = |percent: usize| {
            let index = (levels.len() - 1) * percent;
            let lo = levels[index / 100];
            let hi = levels[index.div_ceil(100)];
            lo + (hi - lo) * (index % 100) as f64 / 100.
        };
        percentile(95) - percentile(10)
    });
    let strongest = &row[best];
    let spectrum = strongest.color.filter(|_| peak.is_some()).map(
        |rgb| json!({"dominant_hz":strongest.dominant_hz,"tonality":strongest.tonality,"rgb":rgb}),
    );
    json!({"peak_dbfs":peak,"rms_dbfs":rms,"crest_db":peak.zip(rms).map(|(p,r)|p-r),
        "peak_range":peak.map(|_|[position,position+step.min(start+frames-position)]),
        "nonzero_rms_p95_p10_db":span,"peak_spectrum":spectrum})
}

/// Use the same coordinates for native and cache envelopes. Missing information stays null.
pub(super) fn render(
    w: &WaveformData,
    start: u64,
    origin: &str,
    input: &Value,
    pcm: bool,
) -> Result<Value> {
    let step = u64::from(w.samples_per_pixel);
    ensure!(
        w.frames > 0 && step > 0 && w.peaks.len() == usize::from(w.channels),
        "INVALID_WAVEFORM: empty data"
    );
    let count = w.frames.div_ceil(step);
    ensure!(
        count <= input["buckets"].as_u64().unwrap_or(128)
            && w.peaks.iter().all(|row| row.len() as u64 == count
                && row.iter().all(|p| p.min.is_finite()
                    && p.max.is_finite()
                    && p.min <= p.max
                    && p.rms.is_finite()
                    && p.rms >= 0.
                    && p.dominant_hz.is_finite()
                    && p.dominant_hz >= 0.
                    && (0.0..=1.0).contains(&p.tonality))),
        "INVALID_WAVEFORM: invalid channel or peak data"
    );
    let summaries: Vec<_> = w
        .peaks
        .iter()
        .map(|row| summary(row, w.frames, step, start, pcm))
        .collect();
    let mut result = json!({"origin":origin,"sample_rate":w.sample_rate,"channels":w.channels,
        "start_frame":start,"end_frame":start+w.frames,"bucket_frames":step,"bucket_count":count,
        "summary":summaries,"columns":["min","max","rms","dominant_hz","tonality","rgb"],
        "peaks":null});
    if input["summary_only"] != true {
        result["peaks"] = Value::Array(
            w.peaks
                .iter()
                .map(|row| {
                    Value::Array(
                        row.iter()
                            .map(|p| {
                                let color = p.color;
                                json!([
                                    p.min,
                                    p.max,
                                    pcm.then_some(p.rms),
                                    color.map(|_| p.dominant_hz),
                                    color.map(|_| p.tonality),
                                    color
                                ])
                            })
                            .collect(),
                    )
                })
                .collect(),
        );
    }
    Ok(result)
}
