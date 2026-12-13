// crates/audiolib-render/src/analysis.rs
//! PCM-only measurement, onset detection and normalized alignment suggestions.
use super::*;
// Construct a local Responses input_audio part. No HTTP, credentials or file
// paths are included. Keep the original channel order and clock coordinates.
fn preview(s: &Source, a: &[Frame], check: &Check) -> Result<Value> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let rate = s.rate.min(48000);
    let converted;
    let frames = if rate < s.rate {
        converted = audiolib_dsp::convert(a, (s.rate, rate), 1., &[], 4, MAX, check)?;
        converted.as_slice()
    } else {
        a
    };
    let peak = frames
        .iter()
        .flat_map(|x| x[..s.channels as usize].iter())
        .map(|x| x.abs())
        .fold(0f64, f64::max);
    let scale = 1. / peak.max(1.);
    let bytes = frames.len() as u32 * s.channels as u32 * 2;
    let mut wav = Vec::<u8>::with_capacity(bytes as usize + 44);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(s.channels.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * s.channels as u32 * 2).to_le_bytes());
    wav.extend((s.channels * 2).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for block in frames.chunks(8192) {
        check()?;
        for f in block {
            for x in &f[..s.channels as usize] {
                wav.extend(((x * scale * 32767.).round() as i16).to_le_bytes());
            }
        }
    }
    Ok(
        json!({"input":{"type":"input_audio","audio_url":format!("data:audio/wav;base64,{}",STANDARD.encode(wav))},
        "sample_rate":rate,"channels":s.channels,"frames":frames.len(),"gain_db":20.*scale.log10(),
        "source_start_frame":s.start,"source_sample_rate":s.rate,"sent":false}),
    )
}

fn peak(a: &[Frame]) -> usize {
    let mut env = 0.;
    let mut best = 0.;
    let mut result = 0;
    for (i, x) in a.iter().enumerate() {
        let p = x[0].abs().max(x[1].abs());
        let d = p - env;
        if d > best {
            result = i;
            best = d;
        }
        env = p.max(env * 0.99);
    }
    result
}
pub fn run(
    s: &mut Source,
    r: &Request,
    provider: &mut dyn Provider,
    check: &Check,
) -> Result<Value> {
    let v = &r.options;
    if let Some(obj) = v.as_object() {
        for (name, x) in obj {
            let valid = match (r.action.as_str(), name.as_str()) {
                ("align", "search_frames") => x.as_u64().is_some_and(|n| n <= 8192),
                ("analyze", "samples" | "spectrum" | "audio_preview") => x.is_boolean(),
                ("analyze", "channel") => x.as_u64().is_some_and(|c| c < s.channels as u64),
                ("analyze", "fft_size" | "start_bin" | "bins" | "rows") => x.is_u64(),
                _ => false,
            };
            ensure!(valid, "INVALID_INPUT: invalid analysis option {name}");
            if matches!(
                name.as_str(),
                "fft_size" | "channel" | "bins" | "rows" | "start_bin"
            ) {
                ensure!(
                    v["spectrum"] == true,
                    "INVALID_INPUT: {name} requires spectrum=true"
                );
            }
        }
    }
    if v["audio_preview"] == true {
        ensure!(
            s.frames <= s.rate as usize * 12,
            "INVALID_INPUT: select at most 12 seconds with input.start_frame and input.end_frame for audio_preview"
        );
    }
    let a = s.read(check)?;
    let onset = peak(&a);
    if r.action == "align" {
        let mut refsrc = Source::open(
            r.reference.as_ref().context("reference required")?,
            provider,
        )?;
        let b = refsrc.read(check)?;
        let anchor = peak(&b);
        let initial =
            anchor as i64 - (onset as f64 * refsrc.rate as f64 / s.rate as f64).round() as i64;
        let mut best = 0f64;
        let mut delta = initial;
        if s.rate == refsrc.rate {
            let n = v["search_frames"].as_u64().unwrap_or(512) as i64;
            // Evaluate the transient estimate first. Prefer nearby lags on ties,
            // and ignore correlations from tiny one-sample overlaps.
            for k in 0..=2 * n {
                let d = initial + if k % 2 == 0 { k / 2 } else { -(k + 1) / 2 };
                if d % 64 == 0 {
                    check()?;
                }
                let (mut xy, mut xx, mut yy) = (0., 0., 0.);
                let mut overlap = 0;
                for (i, x) in a
                    .iter()
                    .enumerate()
                    .take(onset + 3072)
                    .skip(onset.saturating_sub(1024))
                {
                    if let Some(y) = b.get((i as i64 + d) as usize) {
                        overlap += 1;
                        for c in 0..2 {
                            xx += x[c] * x[c];
                            xy += x[c] * y[c];
                            yy += y[c] * y[c];
                        }
                    }
                }
                if overlap < a.len().min(b.len()).min(256).div_ceil(2) {
                    continue;
                }
                let score = (xy / (xx * yy).sqrt().max(1e-18)).clamp(-1., 1.);
                if score.abs() > best.abs() {
                    best = score;
                    delta = d;
                }
            }
        }
        return Ok(
            json!({"source_anchor":s.start+onset as u64,"reference_anchor":refsrc.start+anchor as u64,"offset_frames":delta,"sample_rate":refsrc.rate,"confidence":best.abs(),"correlation":best,"polarity":if best<0.{"inverted"}else if best>0.{"normal"}else{"unknown"},
                "method":if s.rate==refsrc.rate{"normalized_correlation"}else{"transient_only"},"offset_basis":"selection_starts","applied":false}),
        );
    }
    let mut m = measure::Meter::new(s.rate, s.channels, s.frames as u64);
    let mut max = 0f64;
    let mut sum = 0.;
    for block in a.chunks(8192) {
        check()?;
        for x in block {
            let f = &x[..s.channels as usize];
            m.push(f);
            for y in f {
                max = max.max(y.abs());
                sum += y * y;
            }
        }
    }
    let mut result = json!({"start_frame":s.start,"sample_rate":s.rate,"channels":s.channels,"frames":a.len(),"peak":max,"rms":(sum/(s.frames*s.channels as usize)as f64).sqrt(),"transient_frame":s.start+onset as u64,"measurements":m.finish()});
    if v["audio_preview"] == true {
        result["audio_preview"] = preview(s, &a, check)?;
        result["transient_ms_from_selection"] = json!(onset as f64 * 1000. / s.rate as f64);
    }
    if v["samples"] == true {
        ensure!(a.len() <= 8192, "select at most 8192 frames");
        result["samples"] = json!(
            a.iter()
                .map(|x| &x[..s.channels as usize])
                .collect::<Vec<_>>()
        );
    }
    if v["spectrum"] == true {
        result["spectrum"] =
            audiolib_dsp::edit::spectrum(&a, s.rate, v).context("INVALID_INPUT: spectrum")?;
    }
    Ok(result)
}
