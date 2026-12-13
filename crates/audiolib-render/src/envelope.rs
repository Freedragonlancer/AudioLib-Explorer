// crates/audiolib-render/src/envelope.rs
//! Translate compact Agent lanes into the ordinary, portable FX document.
//! A target addresses the original chain. Appended convenience inserts never
//! renumber existing effects and a lane cannot silently overwrite another.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lane {
    target: String,
    points: Vec<Key>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    frame: Option<u64>,
    ms: Option<f64>,
    seconds: Option<f64>,
    value: Value,
    shape: Option<audiolib_dsp::Shape>,
}
impl Key {
    fn canonical(&self, rate: u32) -> Result<Value> {
        let frame = match (self.frame, self.ms, self.seconds) {
            (Some(f), None, None) => f,
            (None, ms, seconds) if ms.is_some() != seconds.is_some() => {
                let t = ms.map_or_else(|| seconds.unwrap(), |v| v / 1000.);
                ensure!((0.0..=86400.).contains(&t), "time outside 0..24 hours");
                (t * rate as f64).round() as u64
            }
            _ => bail!("specify one of frame, ms, seconds per point"),
        };
        let mut v = json!({"frame":frame,"value":self.value});
        if let Some(shape) = self.shape {
            v["shape"] = json!(shape);
        }
        Ok(v)
    }
}

pub(super) fn compile_lanes(fx: &mut Vec<Value>, lanes: &[Lane], rate: u32) -> Result<()> {
    bind(fx, lanes, rate, rate)
}
fn bind(fx: &mut Vec<Value>, lanes: &[Lane], rate: u32, source_rate: u32) -> Result<()> {
    ensure!(
        lanes.len() <= 256 && (8000..=384000).contains(&rate),
        "invalid sample rate or lane count"
    );
    let mut gain = json!({"type":"envelope"});
    let mut pitch = json!({"type":"pitch_shift"});
    for lane in lanes {
        ensure!(
            (1..=4096).contains(&lane.points.len()),
            "need 1..4096 points per lane"
        );
        let (effect, param) = match lane.target.as_str() {
            "pitch" | "semitones" => (&mut pitch, "semitones"),
            "volume_db" => (&mut gain, "volume_db"),
            "pan" => (&mut gain, "pan"),
            target => {
                let (index, name) = target
                    .strip_prefix("fx.")
                    .and_then(|v| v.split_once('.'))
                    .context("use volume_db, pan, pitch or fx.<zero-based index>.<parameter>")?;
                (
                    fx.get_mut(index.parse::<usize>()?)
                        .context("effect index out of range")?,
                    name,
                )
            }
        };
        let clock = if offline(effect) { source_rate } else { rate };
        let points = lane
            .points
            .iter()
            .map(|p| p.canonical(clock))
            .collect::<Result<Vec<_>>>()?;
        ensure!(effect.is_object(), "expected effect object");
        if effect["type"] == "varispeed" && param == "rate" {
            ensure!(effect.get("points").is_none(), "duplicate rate lane");
            effect["points"] = Value::Array(points);
            continue;
        }
        ensure!(
            effect.get("automation").is_none_or(Value::is_object),
            "invalid automation object"
        );
        ensure!(
            effect["automation"].get(param).is_none(),
            "duplicate lane {}",
            lane.target
        );
        effect["automation"][param] = Value::Array(points);
    }
    for insert in [pitch, gain] {
        if insert.get("automation").is_some() {
            fx.push(insert);
        }
    }
    Ok(())
}
fn expand_scope(obj: &mut Value, field: &str, rate: u32, source_rate: u32) -> Result<()> {
    let Some(map) = obj.as_object_mut() else {
        return Ok(());
    };
    let Some(lanes) = map.remove("envelopes") else {
        return Ok(());
    };
    let lanes: Vec<Lane> = serde_json::from_value(lanes)?;
    let mut effects: Vec<Value> =
        serde_json::from_value(map.remove(field).unwrap_or_else(|| json!([])))?;
    bind(&mut effects, &lanes, rate, source_rate)?;
    map.insert(field.to_owned(), Value::Array(effects));
    Ok(())
}
pub(super) fn project(p: &mut Value, provider: &mut dyn Provider) -> Result<()> {
    let rate = u32::try_from(p["sample_rate"].as_u64().unwrap_or(48000))?;
    expand_scope(p, "master", rate, rate)?;
    if let Some(tracks) = p.get_mut("tracks").and_then(Value::as_array_mut) {
        for track in tracks {
            expand_scope(track, "effects", rate, rate)?;
            for item in track
                .get_mut("items")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                for take in item
                    .get_mut("takes")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    // Destructive edits and speed run before project SRC.
                    // Do not resolve unrelated takes during lane binding.
                    let source_rate = if take.get("envelopes").is_some()
                        && take["effects"]
                            .as_array()
                            .is_some_and(|fx| fx.iter().any(offline))
                    {
                        let media: Media = serde_json::from_value(take["input"].clone())?;
                        Source::open(&media, provider)?.rate
                    } else {
                        rate
                    };
                    expand_scope(take, "effects", rate, source_rate)?;
                }
            }
        }
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    sample_rate: u32,
    #[serde(default)]
    effects: Vec<Value>,
    #[serde(default)]
    quality: Quality,
    envelopes: Vec<Lane>,
    #[serde(default)]
    probe_frames: Vec<u64>,
}
/// Validate a set of lanes and inspect engineering-unit targets without
/// resolving media or contacting a library. Returned effects are executable.
pub fn plan(mut v: Value) -> Result<Value> {
    if let Some(obj) = v.as_object_mut() {
        obj.remove("action");
    }
    let mut p: Plan = serde_json::from_value(v)?;
    ensure!(
        !p.envelopes.is_empty() && p.probe_frames.len() <= 256,
        "need lanes and at most 256 probes"
    );
    let rate = p.sample_rate;
    let os = p.quality.oversampling.unwrap_or(4);
    ensure!(matches!(os, 4 | 8), "oversampling must be 4 or 8");
    compile_lanes(&mut p.effects, &p.envelopes, rate)?;
    let mut controls = Vec::new();
    let mut external = false;
    let mut printed = false;
    ensure!(p.effects.len() <= 64, "too many effects");
    let mut live = false;
    for (i, e) in p.effects.iter().enumerate() {
        if offline(e) {
            ensure!(!live, "offline edits must precede live FX");
        } else {
            live = true;
        }
        let mut report = |name: &str, unit: &str, initial: f64, lane: &[Point], policy: &str| {
            let values: Vec<_> = p
                .probe_frames
                .iter()
                .map(|&f| audiolib_dsp::curve(lane, f, initial, policy == "log"))
                .collect();
            controls.push(json!({"target":format!("fx.{i}.{name}"),"unit":unit,"policy":policy,"values":values}));
        };
        if e["type"] == "varispeed" {
            let (initial, points) = speed(e)?;
            if !points.is_empty() {
                report("rate", "x", initial, &points, "log");
            }
        } else if offline(e) {
            let lane = audiolib_dsp::edit::gain_lane(e)?;
            if !lane.is_empty() {
                report(
                    "gain_db",
                    "dB",
                    e["gain_db"].as_f64().unwrap_or(0.),
                    &lane,
                    "continuous",
                );
            }
        } else {
            let s = Settings::parse(e, rate, os)?;
            external |= s.needs_key();
            printed |= s.has_switches();
            for (idx, lane) in &s.automation {
                let spec = &s.specs[*idx];
                report(
                    &spec.name,
                    spec.unit,
                    s.values[*idx],
                    lane,
                    s.automation_policy(*idx),
                );
            }
        }
    }
    Ok(
        json!({"valid":true,"sample_rate":rate,"quality":{"oversampling":os},"effects":p.effects,"probe_frames":p.probe_frames,
        "target_values_before_smoothing":controls,"requires_external_key":external,"offline_switches":printed}),
    )
}
