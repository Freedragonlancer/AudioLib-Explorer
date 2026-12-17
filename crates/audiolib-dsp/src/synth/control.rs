// crates/audiolib-dsp/src/synth/control.rs
//! Compile patch-local units, curves and feed-forward audio-rate routing.
use super::*;
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    pub source: String,
    pub target: String,
    pub depth: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Lane {
    pub target: String,
    points: Vec<Key>,
}

pub(super) fn sweep(target: String, duration: f64) -> Lane {
    Lane {
        target,
        points: vec![Key::Pair([0., 0.]), Key::Pair([duration, 1.])],
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Key {
    Pair([f64; 2]),
    Object {
        frame: Option<u64>,
        seconds: Option<f64>,
        ms: Option<f64>,
        value: f64,
        #[serde(default)]
        shape: Shape,
    },
}

impl Key {
    fn convert(self, clock: usize, os: usize) -> Result<Point> {
        let (seconds, value, shape) = match self {
            Key::Pair([s, y]) => (s, y, Shape::Linear),
            Key::Object {
                frame,
                seconds,
                ms,
                value,
                shape,
            } => {
                let time = match (frame, seconds, ms) {
                    (Some(f), None, None) => f as f64 * os as f64 / clock as f64,
                    (None, Some(s), None) => s,
                    (None, None, Some(t)) => t / 1000.,
                    _ => bail!("specify one of frame, ms, seconds"),
                };
                (time, value, shape)
            }
        };
        ensure!(seconds >= 0., "negative synth time");
        Ok(Point {
            frame: ((seconds * (clock / os) as f64).round() * os as f64) as u64,
            value,
            shape,
        })
    }
}

// Ordering is internal. Only names and engineering units are public.
pub(super) const HZ: usize = 0;
pub(super) const PITCH: usize = 1;
pub(super) const PHASE: usize = 2;
pub(super) const LEVEL: usize = 3;
pub(super) const DB: usize = 4;
pub(super) const PAN: usize = 5;
pub(super) const POS: usize = 6;
pub(super) const PW: usize = 7;
pub(super) const DETUNE: usize = 8;
pub(super) const SPREAD: usize = 9;
const FIELDS: [(&str, f64, f64); 10] = [
    ("frequency_hz", 0.001, 192000.),
    ("pitch", -120., 120.),
    ("phase", -128., 128.),
    ("level", -16., 16.),
    ("gain_db", -160., 24.),
    ("pan", -1., 1.),
    ("position", 0., 1.),
    ("pulse_width", 0.001, 0.999),
    ("detune_cents", 0., 2400.),
    ("spread", 0., 1.),
];
pub(super) type Values = [f64; FIELDS.len()];

pub(super) struct Controls {
    initial: Values,
    lanes: Vec<(usize, Vec<Point>)>,
    routes: Vec<(usize, usize, f64)>,
}
impl Controls {
    pub fn new(initial: Values) -> Result<Self> {
        for (v, (name, min, max)) in initial.iter().zip(FIELDS) {
            ensure!((min..=max).contains(v), "{name} outside {min}..{max}");
        }
        Ok(Self {
            initial,
            lanes: vec![],
            routes: vec![],
        })
    }
    pub fn at(&self, frame: u64, signals: &[f64]) -> Values {
        let mut v = self.initial;
        for (param, points) in &self.lanes {
            v[*param] = curve(points, frame, v[*param], *param == HZ);
        }
        for &(source, param, depth) in &self.routes {
            v[param] += signals[source] * depth;
        }
        if !self.routes.is_empty() {
            // Linear FM permits signed phase increments, including through zero.
            for (x, (_, min, max)) in v.iter_mut().zip(FIELDS).skip(1) {
                *x = x.clamp(min, max)
            }
        }
        v
    }
}

pub(super) fn wire(
    nodes: &mut [Node],
    routes: Vec<Route>,
    lanes: Vec<Lane>,
    clock: usize,
    length: usize,
    os: usize,
) -> Result<Vec<usize>> {
    let mut ids = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        ensure!(
            ids.insert(n.id.clone(), i).is_none(),
            "duplicate generator id {}",
            n.id
        );
    }
    let target = |s: &str| -> Result<(usize, usize)> {
        let (id, name) = s.split_once('.').context("use id.parameter")?;
        let i = *ids.get(id).context("unknown target generator")?;
        let param = FIELDS
            .iter()
            .position(|f| f.0 == name)
            .with_context(|| format!("unknown target {name}"))?;
        Ok((i, param))
    };
    for r in routes {
        let src = *ids.get(&r.source).context("unknown modulation source")?;
        let (i, param) = target(&r.target)?;
        ensure!(r.depth.abs() <= 192000., "excessive modulation depth");
        nodes[i].accept(param)?;
        nodes[i].params.routes.push((src, param, r.depth));
    }
    for lane in lanes {
        let (i, param) = target(&lane.target)?;
        nodes[i].accept(param)?;
        let ctrl = &mut nodes[i].params;
        ensure!(
            !ctrl.lanes.iter().any(|l| l.0 == param),
            "duplicate lane {}",
            lane.target
        );
        ensure!(
            (1..=4096).contains(&lane.points.len()),
            "expected 1..4096 envelope points"
        );
        let points = lane
            .points
            .into_iter()
            .map(|p| p.convert(clock, os))
            .collect::<Result<Vec<_>>>()?;
        let (_, lo, hi) = FIELDS[param];
        ensure!(
            points.windows(2).all(|p| p[0].frame < p[1].frame)
                && points
                    .iter()
                    .all(|p| p.frame <= length as u64 && (lo..=hi).contains(&p.value)),
            "non-increasing or out-of-range keys for {}",
            lane.target
        );
        ctrl.lanes.push((param, points));
    }
    let mut order = Vec::with_capacity(nodes.len());
    while order.len() < nodes.len() {
        let i = (0..nodes.len())
            .find(|i| {
                !order.contains(i) && nodes[*i].params.routes.iter().all(|r| order.contains(&r.0))
            })
            .context("modulation cycle: use feed-forward routes")?;
        order.push(i);
    }
    Ok(order)
}
