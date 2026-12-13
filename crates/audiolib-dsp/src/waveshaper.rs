// crates/audiolib-dsp/src/waveshaper.rs
//! Shape-preserving piecewise cubics with an analytic first antiderivative.
//! Coefficients and primitive offsets are computed outside the audio callback.
use super::{Frame, gain};
use anyhow::{Result, ensure};

pub(super) const GRID: usize = 8192;
struct Segment {
    x: f64,
    width: f64,
    y: f64,
    b: f64,
    c: f64,
    d: f64,
    area: f64,
}
impl Segment {
    fn value(&self, t: f64) -> f64 {
        self.y + t * (self.b + t * (self.c + t * self.d))
    }
    fn primitive(&self, t: f64) -> f64 {
        self.area
            + self.width * t * (self.y + t * (self.b / 2. + t * (self.c / 3. + t * self.d / 4.)))
    }
}
pub(super) struct Shape {
    segments: Vec<Segment>,
    top: f64,
    total: f64,
    uniform: bool,
    scale: f64,
}
impl Shape {
    pub fn new(points: &[[f64; 2]]) -> Result<Self> {
        ensure!(
            (2..=64).contains(&points.len())
                && points[0][0] == -1.
                && points.last().unwrap()[0] == 1.
                && points.iter().flatten().all(|v| (-1.0..=1.0).contains(v))
                && points.windows(2).all(|w| w[1][0] - w[0][0] >= 0.0001),
            "xy needs 2..64 finite [x,y] in [-1,1], x from -1 to 1, spacing >= 0.0001"
        );
        Self::build(points, false, 1.)
    }
    pub fn grid(points: &[[f64; 2]], scale: f64) -> Result<Self> {
        ensure!(points.len() == GRID + 1, "invalid transfer table");
        Self::build(points, true, scale)
    }
    fn build(points: &[[f64; 2]], uniform: bool, scale: f64) -> Result<Self> {
        let mut segments = Vec::with_capacity(points.len() - 1);
        let slope = |i: usize| {
            // Flat endpoint slopes join the constant tails C1. At folds use
            // a horizontal tangent. Else use the nonuniform PCHIP mean.
            if i == 0 || i + 1 == points.len() {
                return 0.;
            }
            let [x, y] = points[i];
            let left = x - points[i - 1][0];
            let right = points[i + 1][0] - x;
            let a = (y - points[i - 1][1]) / left;
            let b = (points[i + 1][1] - y) / right;
            if a * b <= 0. {
                0.
            } else {
                3. * (left + right) / ((left + 2. * right) / a + (2. * left + right) / b)
            }
        };
        let mut total = 0.;
        for (i, w) in points.windows(2).enumerate() {
            let [x, y] = w[0];
            let width = w[1][0] - x;
            let dy = w[1][1] - y;
            let b = slope(i) * width;
            let end = slope(i + 1) * width;
            let seg = Segment {
                x,
                width,
                y,
                b,
                c: 3. * dy - 2. * b - end,
                d: b + end - 2. * dy,
                area: total,
            };
            total = seg.primitive(1.);
            segments.push(seg);
        }
        Ok(Self {
            segments,
            top: points.last().unwrap()[1],
            total,
            uniform,
            scale,
        })
    }
    fn segment(&self, x: f64) -> &Segment {
        if self.uniform {
            return &self.segments[(((1. + x) * 0.5 * GRID as f64) as usize).min(GRID - 1)];
        }
        &self.segments[self
            .segments
            .partition_point(|s| s.x <= x)
            .saturating_sub(1)]
    }
    pub fn value(&self, x: f64) -> f64 {
        if x <= -1. {
            return self.segments[0].y;
        }
        if x >= 1. {
            return self.top;
        }
        let s = self.segment(x);
        s.value((x - s.x) / s.width)
    }
    fn integral(&self, x: f64) -> f64 {
        if x <= -1. {
            return (x + 1.) * self.segments[0].y;
        }
        if x >= 1. {
            return self.total + (x - 1.) * self.top;
        }
        let s = self.segment(x);
        s.primitive((x - s.x) / s.width)
    }
    pub fn adaa(&self, x: f64, old: f64) -> f64 {
        // For nearly identical inputs avoid subtracting close primitive values.
        if (x - old).abs() < 1e-7 || (x >= 1. && old >= 1.) || (x <= -1. && old <= -1.) {
            self.value((x + old) * 0.5)
        } else {
            (self.integral(x) - self.integral(old)) / (x - old)
        }
    }
}

/// User-designed transfer functions. The stored representation contains
/// only data. It is revalidated when plugin state is recalled.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Definition {
    Xy(Vec<[f64; 2]>),
    Function(super::Formula),
}

pub(super) struct Transfer {
    a: Shape,
    b: Option<Shape>,
}
impl Definition {
    pub(super) fn prepare(&self) -> Result<Transfer> {
        Ok(match self {
            Self::Xy(xy) => Transfer {
                a: Shape::new(xy)?,
                b: None,
            },
            Self::Function(f) => Transfer {
                a: f.compile(&f.expr)?,
                b: f.to.as_ref().map(|expr| f.compile(expr)).transpose()?,
            },
        })
    }
}
impl Transfer {
    pub fn centered(&self, x: f64, prev: f64, bias: f64, base: f64, amount: f64) -> f64 {
        let y = |s: &Shape| s.adaa(x, prev) - s.value(bias);
        let (a, b) = if let Some(other) = &self.b {
            (y(&self.a), y(other))
        } else {
            (base, y(&self.a))
        };
        a + amount * (b - a)
    }
    fn value(&self, x: f64, mix: f64) -> f64 {
        let (a, b) = if let Some(other) = &self.b {
            (self.a.value(x), other.value(x))
        } else {
            (x.tanh(), self.a.value(x))
        };
        a + mix * (b - a)
    }
}

/// Return the static transfer and harmonic signature for Agent inspection.
pub fn preview(v: &serde_json::Value) -> Result<serde_json::Value> {
    use anyhow::Context;
    use serde_json::json;
    use std::f64::consts::TAU;
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Options {
        function: Option<super::Formula>,
        xy: Option<Vec<[f64; 2]>>,
        curve_mix: Option<f64>,
        drive_db: Option<f64>,
        bias: Option<f64>,
        amplitude: Option<f64>,
        samples: Option<usize>,
    }
    let o: Options = serde_json::from_value(v.clone())?;
    ensure!(
        o.function.is_some() != o.xy.is_some(),
        "specify exactly one of function or xy"
    );
    let shape = if let Some(f) = o.function {
        Definition::Function(f)
    } else {
        Definition::Xy(o.xy.context("missing xy")?)
    };
    let t = shape.prepare()?;
    let n = o.samples.unwrap_or(33);
    let morph = o.curve_mix.unwrap_or(1.);
    let bias = o.bias.unwrap_or_default();
    let drive = o.drive_db.unwrap_or_default();
    let amp = o.amplitude.unwrap_or(0.5);
    ensure!(
        (3..=513).contains(&n)
            && (0.0..=1.).contains(&morph)
            && (-0.9..=0.9).contains(&bias)
            && (0.0..=48.).contains(&drive)
            && (0.0..=1.).contains(&amp),
        "invalid preview range"
    );
    let g = gain(drive);
    let center = t.value(bias, morph);
    let sample = |x: f64| t.value(x * g + bias, morph) - center;
    let points: Vec<_> = (0..n)
        .map(|i| {
            let x = i as f64 * 2. / (n - 1) as f64 - 1.;
            [x, sample(x)]
        })
        .collect();
    let mut bins = [[0f64; 2]; 16];
    let mut dc = 0.;
    for i in 0..4096 {
        let angle = TAU * i as f64 / 4096.;
        let v = sample(amp * angle.sin());
        dc += v;
        for (j, b) in bins.iter_mut().enumerate() {
            let (s, c) = (angle * (j + 1) as f64).sin_cos();
            b[0] += c * v;
            b[1] += s * v;
        }
    }
    let harmonics = bins.map(|[re, im]| 20. * (re.hypot(im) / 2048.).max(1e-9).log10());
    Ok(
        json!({"transfer":points,"peak_divisors":[t.a.scale,t.b.as_ref().map(|s|s.scale)],"morph":t.b.is_some(),
        "sine_amplitude":amp,"dc":dc/4096.,"harmonics_dbfs":harmonics,"measurement":"static centered transfer, harmonics 1..16 before ADAA, DC blocker, match, mix or sidechain"}),
    )
}

pub(super) struct Modulator {
    pub curve: Option<Transfer>,
    pub start: usize,
    level: f64,
    tone: Frame,
    pole: f64,
    fs: f64,
    times: [f64; 2],
    coeff: [f64; 2],
}
impl Modulator {
    pub fn new(start: usize, xy: Option<&Definition>, fs: f64) -> Result<Self> {
        Ok(Self {
            curve: xy.map(Definition::prepare).transpose()?,
            start,
            level: 0.,
            tone: [0.; 2],
            pole: -(-std::f64::consts::TAU * 900. / fs).exp_m1(),
            fs,
            times: [0.; 2],
            coeff: [0.; 2],
        })
    }
    pub fn reset(&mut self) {
        self.level = 0.;
        self.tone = [0.; 2];
    }
    pub fn controls(&mut self, key: Frame, base: &[f64], p: &[f64]) -> [f64; 8] {
        let [
            trim,
            tilt,
            morph,
            threshold,
            range,
            attack,
            release,
            drive,
            bias,
            mix,
            amount,
            out,
            ..,
        ] = *p
        else {
            unreachable!()
        };
        if self.times != [attack, release] {
            self.times = [attack, release];
            self.coeff = self.times.map(|ms| -(-1000. / (ms * self.fs)).exp_m1());
        }
        let peak = key[0].abs().max(key[1].abs());
        self.level += (peak - self.level) * self.coeff[usize::from(peak < self.level)];
        let e = ((20. * self.level.max(1e-12).log10() - threshold) / range).clamp(0., 1.);
        [
            (base[0] + e * drive).clamp(0., 48.),
            base[1],
            (base[2] + e * bias).clamp(-0.9, 0.9),
            base[3],
            (base[4] + e * mix).clamp(0., 1.),
            (morph + e * amount).clamp(0., 1.),
            gain((trim + e * out).clamp(-48., 24.)),
            gain(tilt),
        ]
    }
    pub fn finish(&mut self, v: Frame, p: &[f64; 8]) -> Frame {
        std::array::from_fn(|i| {
            self.tone[i] += self.pole * (v[i] - self.tone[i]);
            (v[i] + (v[i] - self.tone[i]) * (p[7] - 1.)) * p[6]
        })
    }
}
