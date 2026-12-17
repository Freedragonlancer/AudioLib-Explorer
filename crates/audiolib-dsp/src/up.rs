// crates/audiolib-dsp/src/up.rs
//! Half-band polyphase cascade. All delays are integral base-rate frames.
use super::{Frame, Point, curve};
use anyhow::{Result, ensure};
use std::f64::consts::PI;
pub(crate) fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.
    } else {
        (PI * x).sin() / (PI * x)
    }
}
pub(crate) fn window(x: f64) -> f64 {
    // Four-term continuous-derivative cosine product (Blackman-Harris squared).
    let c = (PI * x).cos();
    let v = 0.35875 + 0.48829 * c + 0.14128 * (2. * c * c - 1.) + 0.01168 * c * (4. * c * c - 3.);
    v * v
}
struct Half {
    h: Vec<f64>,
    even: Vec<Frame>,
    odd: Vec<Frame>,
    pos: usize,
}
impl Half {
    fn new(n: usize) -> Self {
        let mut h: Vec<_> = (0..n)
            .map(|i| {
                let d = (2 * i + 1) as f64 - n as f64;
                sinc(d * 0.5) * window(d / n as f64)
            })
            .collect();
        let sum = h.iter().sum::<f64>();
        for x in &mut h {
            *x /= sum;
        }
        Self {
            h,
            even: vec![[0.; 2]; 2 * n],
            odd: vec![[0.; 2]; 2 * n],
            pos: 0,
        }
    }
    fn step(&mut self, x: Frame, odd: Option<Frame>) -> [Frame; 2] {
        let n = self.h.len();
        let p = self.pos;
        self.even[p] = x;
        self.even[p + n] = x;
        let mid = self.even[p + n / 2];
        let buf = if odd.is_some() {
            &self.odd[p + 1..=p + n]
        } else {
            &self.even[p..p + n]
        };
        let mut y = [0.; 2];
        for (i, &a) in self.h[..n / 2].iter().enumerate() {
            for c in 0..2 {
                y[c] += (buf[i][c] + buf[n - i - 1][c]) * a;
            }
        }
        if let Some(x) = odd {
            self.odd[p] = x;
            self.odd[p + n] = x;
        }
        self.pos = if p == 0 { n - 1 } else { p - 1 };
        [mid, y]
    }
}
pub(crate) struct Cascade {
    stages: Vec<Half>,
    pub delay: usize,
}
impl Cascade {
    pub fn new(os: usize) -> Self {
        // The synthesis-only stages also use integral base-rate delays.
        // Keep the original 4x/8x filters for existing processors.
        debug_assert!(matches!(os, 4 | 8 | 16 | 32 | 64));
        let sizes = &[192, 48, 32, 32, 32, 64][..os.ilog2() as usize];
        Self {
            stages: sizes.iter().copied().map(Half::new).collect(),
            delay: sizes.iter().enumerate().map(|(i, n)| n >> (i + 1)).sum(),
        }
    }
    pub fn reset(&mut self) {
        for stage in &mut self.stages {
            stage.even.fill([0.; 2]);
            stage.odd.fill([0.; 2]);
            stage.pos = 0;
        }
    }
    pub fn up(&mut self, x: Frame, b: &mut [Frame; 8]) {
        debug_assert!(self.stages.len() <= 3);
        b[0] = x;
        for (i, s) in self.stages.iter_mut().enumerate() {
            let mut out = [[0.; 2]; 8];
            for j in 0..(1 << i) {
                [out[2 * j], out[2 * j + 1]] = s.step(b[j], None);
            }
            *b = out;
        }
    }
    pub fn down(&mut self, b: &mut [Frame]) -> Frame {
        debug_assert!(b.len() >= 1 << self.stages.len());
        for (i, s) in self.stages.iter_mut().enumerate().rev() {
            for j in 0..(1 << i) {
                let [a, z] = s.step(b[2 * j], Some(b[2 * j + 1]));
                b[j] = [(a[0] + z[0]) * 0.5, (a[1] + z[1]) * 0.5];
            }
        }
        b[0]
    }
}
/// Operate on an oversampled selection, compensating FIR delay at both edges.
pub fn oversampled(
    samples: &mut [Frame],
    os: usize,
    run: impl FnOnce(&mut [Frame]) -> Result<()>,
) -> Result<()> {
    ensure!(
        matches!(os, 4 | 8) && samples.len() <= 16_777_216 / os,
        "invalid or oversized oversampled selection"
    );
    let mut up = Cascade::new(os);
    let d = up.delay;
    let mut high = vec![[0.; 2]; (samples.len() + 2 * d) * os];
    let mut b = [[0.; 2]; 8];
    for (i, dest) in high.chunks_exact_mut(os).enumerate() {
        up.up(samples.get(i).copied().unwrap_or_default(), &mut b);
        dest.copy_from_slice(&b[..os]);
    }
    // Zero the upsampler guard interval. An edit can return a delta signal,
    // which must have no contribution outside the operation.
    high[..d * os].fill([0.; 2]);
    high[(d + samples.len()) * os..].fill([0.; 2]);
    run(&mut high[d * os..(d + samples.len()) * os])?;
    let mut down = Cascade::new(os);
    for (i, input) in high.chunks_exact(os).enumerate() {
        b[..os].copy_from_slice(input);
        let y = down.down(&mut b);
        if i >= 2 * d {
            samples[i - 2 * d] = y;
        }
    }
    Ok(())
}
/// Continuous source-time integral. Sinc interpolation is evaluated at os times
/// the destination rate and anti-aliased before decimation.
pub fn convert(
    input: &[Frame],
    (src, dst): (u32, u32),
    rate: f64,
    points: &[Point],
    os: usize,
    max_frames: usize,
    check: &dyn Fn() -> Result<()>,
) -> Result<Vec<Frame>> {
    ensure!(
        (8000..=384000).contains(&src)
            && (8000..=384000).contains(&dst)
            && matches!(os, 4 | 8)
            && (0.25..=4.).contains(&rate)
            && points.iter().all(|p| (0.25..=4.).contains(&p.value))
            && points.windows(2).all(|p| p[0].frame < p[1].frame),
        "invalid rate"
    );
    // A constant envelope is the same operation as a fixed rate. Use the
    // exact passthrough at unity and identical duration rounding otherwise.
    let rate = points
        .first()
        .filter(|p| p.frame == 0)
        .map_or(rate, |p| p.value);
    let points = if points.iter().all(|p| p.value == rate) {
        &[][..]
    } else {
        points
    };
    if rate == 1. && points.is_empty() && src == dst {
        return Ok(input.to_vec());
    }
    // Phase table sampled on the positive half of the symmetric sinc kernel.
    // Cubic interpolation keeps fractional-position error below the noise floor.
    const GRID: f64 = 512.;
    let kernel: Vec<_> = (-1..=40962)
        .map(|i| {
            let x = i as f64 / GRID;
            sinc(x) * window(x / 80.)
        })
        .collect();
    let weight = |x: f64| {
        let x = x.abs() * GRID;
        if x >= 40960. {
            return 0.;
        }
        let i = x as usize;
        let t = x - i as f64;
        let (a, b, c, d) = (kernel[i], kernel[i + 1], kernel[i + 2], kernel[i + 3]);
        b + t / 2. * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
    };
    let mut pos = 0.;
    let mut out = Vec::new();
    let mut down = Cascade::new(os);
    let mut b = [[0.; 2]; 8];
    let mut n = 0;
    while pos < input.len() as f64 {
        if n % 1024 == 0 {
            check()?;
        }
        ensure!(n < max_frames, "render frame budget exceeded");
        let inc = curve(points, n as u64, rate, true) * src as f64 / dst as f64;
        let cutoff = (1. / inc).min(1.);
        let half = (80. / cutoff).ceil() as isize;
        for x in &mut b[..os] {
            let base = pos as isize;
            let mut sum = [0.; 2];
            let mut scale = 0.;
            for j in base - half + 1..=base + half {
                let d = j as f64 - pos;
                let w = weight(d * cutoff);
                scale += w;
                if let Some(v) = input.get(j as usize) {
                    sum[0] += v[0] * w;
                    sum[1] += v[1] * w;
                }
            }
            *x = sum.map(|v| v / scale);
            pos += inc / os as f64;
        }
        let y = down.down(&mut b);
        if n >= down.delay {
            out.push(y);
        }
        n += 1;
    }
    let len = if points.is_empty() {
        (input.len() as f64 * dst as f64 / (rate * src as f64)).round() as usize
    } else {
        n
    };
    for i in 0..down.delay {
        b.fill([0.; 2]);
        let y = down.down(&mut b);
        if i + n >= down.delay {
            out.push(y);
        }
    }
    out.truncate(len);
    Ok(out)
}
