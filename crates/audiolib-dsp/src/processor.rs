// crates/audiolib-dsp/src/processor.rs
//! Fixed-state process path for offline and host-managed audio blocks.
use super::{
    dispersion::Dispersion,
    dynamics::Band,
    filter::{AllPass, Filter, Linear, Lr},
    loudness::{Clipper, Curve, Maximizer},
    transient::Transient,
    up::Cascade,
    waveshaper::Modulator,
    *,
};
use audio_stretch::AudioStretch;

// SAFETY: In pinned audio-stretch 0.1.0 only custom_freq_map is !Send.
// This private wrapper never installs a callback or exposes the inner object.
// All DSP buffers are owned and the shared FFT plans are Send + Sync.
struct Pitch(Box<AudioStretch<f64>>);
unsafe impl Send for Pitch {}
struct Delay {
    data: Vec<Frame>,
    p: usize,
}
impl Delay {
    fn new(len: usize) -> Self {
        Self {
            data: vec![[0.; 2]; len],
            p: 0,
        }
    }
    fn tick(&mut self, x: Frame) -> Frame {
        if self.data.is_empty() {
            return x;
        }
        let y = std::mem::replace(&mut self.data[self.p], x);
        self.p = (self.p + 1) % self.data.len();
        y
    }
}
struct Split {
    linear: Option<Linear>,
    lr: Vec<Lr>,
    delay: Delay,
}
impl Split {
    fn new(fs: f64, cut: &[f64], linear: bool, eq: &[(Filter, usize)]) -> Self {
        let linear =
            (linear && (!cut.is_empty() || !eq.is_empty())).then(|| Linear::new(fs, cut, eq));
        let delay = Delay::new(linear.as_ref().map_or(0, |l| l.delay));
        Self {
            linear,
            lr: cut.iter().map(|f| Lr::new(fs, *f)).collect(),
            delay,
        }
    }
    fn tick(&mut self, x: Frame) -> [Frame; 8] {
        let mut v = [[0.; 2]; 8];
        v[0] = x;
        if let Some(l) = &mut self.linear {
            l.tick(x, &mut v);
            if !self.lr.is_empty() {
                let n = self.lr.len();
                v[n] = self.delay.tick(x);
                for i in (1..=n).rev() {
                    v[i] = std::array::from_fn(|c| v[i][c] - v[i - 1][c]);
                }
            }
        } else {
            for (i, l) in self.lr.iter_mut().enumerate() {
                l.split(&mut v, i);
            }
        }
        v
    }
}
struct BandState {
    dynamics: Band,
    modulator: Option<Modulator>,
    transient: Option<Transient>,
    start: usize,
    clip_start: Option<usize>,
    clipper: Clipper,
}
/// One effect. Allocate and configure outside the callback. Process exactly one
/// base-rate stereo sample at a time so host block sizes do not affect timing.
pub struct Processor {
    pub settings: Settings,
    pub latency: usize,
    kind: usize,
    os: usize,
    fs: f64,
    up: Cascade,
    key_up: Cascade,
    down: Cascade,
    filters: Vec<(Filter, usize)>,
    bands: Vec<BandState>,
    clipper: Clipper,
    maximizer: Option<Box<Maximizer>>,
    split: Split,
    key_split: Split,
    pitch: Option<Pitch>,
    dispersion: Option<Dispersion>,
    look: Delay,
    dry: Delay,
    dry_phase: Vec<AllPass>,
    base: Delay,
    control: Vec<f64>,
    initial: Vec<f64>,
    slew: f64,
    frame: u64,
    side: Option<usize>,
    key_mode: Option<usize>,
    attack: f64,
    slow: f64,
}
impl Processor {
    pub fn new(s: Settings, rate: u32) -> Result<Self> {
        s.validate(rate)?;
        ensure!(
            !s.has_switches(),
            "structural automation requires offline render passes"
        );
        let kind = TYPES
            .iter()
            .position(|&v| v == s.kind)
            .ok_or_else(|| anyhow::anyhow!("unknown processor"))?;
        let os = s.values[4] as usize;
        let fs = rate as f64 * os as f64;
        let mut filters = vec![];
        let mut bands = vec![];
        let mut cut = vec![];
        let multi = s.kind.starts_with("multiband_") || s.kind == "ott";
        let transient = s.kind == "multiband_transient_shaper";
        let linear = if kind < 2 {
            s.get("phase") == 1.
        } else {
            multi && s.get("phase") == 0.
        };
        for i in 1..=s.count() {
            let start = if multi || kind == 1 {
                s.index(&format!("band{i}.bypass")).unwrap() + 1
            } else {
                0
            };
            if i > 1 && multi {
                cut.push(s.get(&format!("crossover{}", i - 1)));
            }
            if kind < 2 {
                let j = if kind == 0 {
                    s.index("mode").unwrap()
                } else {
                    start
                };
                let mut f = Filter::default();
                f.configure(fs, s.values[j..j + 6].try_into().unwrap());
                if linear {
                    ensure!(
                        s.values[j + 5] == 0. && s.automation.iter().all(|(idx, _)| *idx < 4),
                        "linear EQ requires static stereo filters"
                    );
                }
                if !linear || kind == 0 || s.values[j - 1] < 0.5 {
                    filters.push((f, j));
                }
            } else if kind < 9 || transient {
                let j = if multi {
                    start
                } else if kind == 6 {
                    s.index("drive_db").unwrap()
                } else {
                    s.index("threshold_db").unwrap()
                };
                bands.push(BandState {
                    dynamics: Band::default(),
                    modulator: if kind == 7 {
                        Some(Modulator::new(
                            s.index(&format!("band{i}.trim_db")).unwrap(),
                            s.xy[i - 1].as_ref(),
                            fs,
                        )?)
                    } else {
                        None
                    },
                    transient: transient
                        .then(|| Transient::new(fs, cut.last().copied().unwrap_or(20.))),
                    start: j,
                    clip_start: if kind == 3 {
                        s.index(&format!("band{i}.mode"))
                    } else {
                        None
                    },
                    clipper: Clipper::default(),
                });
            }
        }
        let split = Split::new(fs, &cut, linear, &filters);
        let key_split = Split::new(fs, &cut, linear, &[]);
        let look = (s.get("lookahead_ms") * rate as f64 / 1000.).round() as usize * os;
        let mut inner = split.delay.data.len() + look;
        let dispersion =
            (s.kind == "bass_drop_shaper").then(|| Dispersion::new(&s, rate as usize, os));
        if let Some(d) = &dispersion {
            inner += d.latency();
        }
        let pitch = if kind == 9 {
            let mut p = AudioStretch::with_seed(472);
            let step = (fs * 0.015).round() as usize / os * os;
            p.configure(2, step * 8, step, false);
            inner += p.input_latency() + p.output_latency();
            Some(Pitch(Box::new(p)))
        } else {
            None
        };
        let up = Cascade::new(os);
        let latency = up.delay * 2 + inner / os;
        let maximizer = (s.kind == "maximizer").then(|| Box::new(Maximizer::new(look, fs, rate)));
        let guard_delay = maximizer.as_ref().map_or(0, |m| m.latency());
        let initial = s.values.clone();
        let side = s.index("sidechain");
        Ok(Self {
            control: initial.clone(),
            key_mode: s.index("key_mode"),
            settings: s,
            latency: latency + guard_delay,
            maximizer,
            clipper: Clipper::default(),
            kind,
            os,
            fs,
            up,
            key_up: Cascade::new(os),
            down: Cascade::new(os),
            filters,
            bands,
            split,
            key_split,
            pitch,
            dispersion,
            look: Delay::new(look),
            base: Delay::new(latency),
            dry: Delay::new(inner),
            dry_phase: cut
                .iter()
                .filter(|_| !linear)
                .map(|&hz| AllPass::new(fs, hz, std::f64::consts::FRAC_1_SQRT_2, 1))
                .collect(),
            initial,
            slew: 1. - (-2000. / rate as f64).exp(),
            frame: 0,
            side,
            attack: 0.,
            slow: 0.,
        })
    }
    /// Reserve a stable host delay for rate-factor and lookahead changes
    /// between CLAP activation and restoration of the saved project state.
    /// The offline processor always uses its actual, shorter delay.
    pub fn host_latency(&self) -> usize {
        let rate = self.fs / self.os as f64;
        let os_delay = Cascade::new(8).delay * 2;
        let look = self.settings.index("lookahead_ms").map_or(0, |i| {
            (self.settings.specs[i].max * rate / 1000.).round() as usize
        });
        let fir = if self.split.linear.is_some() {
            [4, 8]
                .map(|n| Linear::fft_len(rate * n as f64) * 3 / 4 / n)
                .into_iter()
                .max()
                .unwrap()
        } else {
            0
        };
        let other = if self.dispersion.is_some() {
            Dispersion::host_delay(rate as usize)
        } else if self.pitch.is_some() {
            // Eight analysis hops with the hop rounded at the internal rate.
            8 * ((rate * 0.015).ceil() as usize + 1)
        } else {
            self.maximizer.as_ref().map_or(0, |m| m.latency())
        };
        self.latency.max(os_delay + look + fir + other)
    }
    /// Additional tail to request from a CLAP host after the input stops.
    pub fn tail_frames(&self) -> usize {
        if self.dispersion.is_none() {
            return 0;
        }
        let rate = self.fs / self.os as f64;
        let seconds = if self.settings.get("mode") == 0. {
            self.settings.get("spread_ms") * 0.001 + 0.128
        } else {
            let frequency = self.settings.get("frequency_hz");
            let q = self.settings.get("q").max(1.);
            // Allow a conservative decay margin beyond the peak group delay.
            (self.settings.get("stages") + 24.) * q / frequency
        };
        (rate * seconds).ceil() as usize
    }
    /// Use precise per-frame control values in place of held host events.
    pub fn follow_project(&mut self, program: &glide::Glide, frame: u64, rate: u32) {
        program.update(
            frame,
            rate,
            if self.kind == 14 { self.up.delay } else { 0 },
            &mut self.settings,
            &mut self.control,
        );
    }
    /// Apply host changes without allocation; structural changes require reactivation.
    pub fn set(&mut self, i: usize, x: f64) {
        let p = &self.settings.specs[i];
        if !p.structural && p.valid(x, (self.fs / self.os as f64) as u32) {
            self.settings.values[i] = x;
        }
    }
    pub fn tick(&mut self, x: Frame, key: Frame) -> Frame {
        let Self {
            settings: s,
            control: a,
            ..
        } = self;
        for (i, points) in &s.automation {
            s.values[*i] = curve(
                points,
                if self.kind == 14 && *i >= 5 {
                    self.frame.saturating_sub(self.up.delay as u64)
                } else {
                    self.frame
                },
                self.initial[*i],
                s.specs[*i].name.ends_with("frequency_hz"),
            );
        }
        self.frame += 1;
        for (i, v) in a.iter_mut().enumerate() {
            let target = s.values[i];
            if *v != target {
                *v = if self.kind == 14 && i >= 5 && s.automation.iter().any(|(j, _)| *j == i) {
                    target
                } else if s.specs[i].choices.is_empty() {
                    *v + self.slew * (target - *v)
                } else {
                    target
                };
            }
        }
        let mut hi = [[0.; 2]; 8];
        let mut sc = hi;
        let external = self.side.is_some_and(|i| a[i] >= 0.5);
        self.up.up(x, &mut hi);
        if external {
            self.key_up.up(key, &mut sc);
        }
        let input = gain(a[1]);
        let output = gain(a[2]);
        let mix = if a[0] >= 0.5 { 0. } else { a[3] };
        let mut dry = [[0.; 2]; 8];
        for j in 0..self.os {
            dry[j] = self.dry.tick(hi[j]);
            hi[j] = hi[j].map(|v| v * input);
        }
        if let Some(d) = &mut self.dispersion {
            for x in &mut hi[..self.os] {
                *x = d.tick(*x);
            }
        } else if self.kind == 14 {
            let level = gain(a[5]);
            for x in &mut hi[..self.os] {
                x[0] *= level * (1. - a[6].max(0.));
                x[1] *= level * (1. + a[6].min(0.));
            }
        } else if self.kind == 10 {
            let clip = Curve::new(a[5], a[6], if a[8] >= 0.5 { 0. } else { a[7] });
            for x in &mut hi[..self.os] {
                *x = self.clipper.tick(*x, &clip, 1.);
            }
        } else if let Some(m) = &mut self.maximizer {
            let drive = gain(a[5]);
            let ceiling = gain(a[6]);
            for v in &mut hi[..self.os] {
                let x = v.map(|s| s * drive);
                *v = m.process(x, self.look.tick(x), ceiling, a[8], a[9]);
            }
        } else if let Some(Pitch(p)) = &mut self.pitch {
            p.set_transpose_semitones(a[5], 0.);
            p.set_formant_semitones(0., a[6] >= 0.5);
            let mut y = [[0.; 2]; 8];
            p.process_interleaved(hi.as_flattened(), self.os, y.as_flattened_mut(), self.os);
            for j in 0..self.os {
                let level = dry[j][0].abs().max(dry[j][1].abs()) * input;
                self.attack = level.max(self.attack * (1. - 250. / self.fs));
                self.slow += (self.attack - self.slow) * (50. / self.fs);
                let t = if a[5].abs() < 1e-10 {
                    1.
                } else {
                    ((self.attack / (self.slow + 1e-6) - 3.) * 0.2).clamp(0., 1.) * a[7]
                };
                hi[j] = std::array::from_fn(|c| y[j][c] * (1. - t) + t * dry[j][c] * input);
            }
        } else if self.kind < 2 && self.split.linear.is_none() {
            for (f, i) in &mut self.filters {
                if self.kind == 1 && a[*i - 1] >= 0.5 {
                    continue;
                }
                f.configure(self.fs, a[*i..*i + 6].try_into().unwrap());
                for x in &mut hi[..self.os] {
                    *x = f.tick(*x);
                }
            }
        } else {
            let multiband = self.bands.len() > 1;
            let soloed = self
                .bands
                .iter()
                .any(|b| b.transient.is_some() && a[b.start + 7] >= 0.5);
            for j in 0..self.os {
                let x = hi[j];
                let parts = self.split.tick(self.look.tick(x));
                if self.kind < 2 {
                    hi[j] = parts[0];
                    continue;
                }
                let keys = if external || !self.look.data.is_empty() {
                    self.key_split.tick(if external { sc[j] } else { x })
                } else {
                    parts
                };
                // Recombine the aligned detector bands. With FIR crossovers
                // this preserves the split delay on the full-band key too.
                let wide_key = if self.key_mode.is_some_and(|idx| a[idx] >= 0.5) {
                    if self.split.linear.is_some() {
                        Some(std::array::from_fn(|c| {
                            keys[..self.bands.len()].iter().map(|v| v[c]).sum()
                        }))
                    } else {
                        Some(if external { sc[j] } else { x })
                    }
                } else {
                    None
                };
                let mut y = [0.; 2];
                for (b, band) in self.bands.iter_mut().enumerate() {
                    let p = &a[band.start..];
                    let disabled = multiband && a[band.start - 1] >= 0.5;
                    let clip = band
                        .clip_start
                        .map(|i| &a[i..i + 5])
                        .filter(|q| q[0] != 0. && !disabled);
                    let mut v = if let Some(detector) = &mut band.transient {
                        detector.tick(parts[b], keys[b], p, disabled, soloed)
                    } else if disabled || clip.is_some_and(|q| q[0] == 1.) {
                        parts[b]
                    } else if let Some(m) = &mut band.modulator {
                        let key = wide_key.unwrap_or(keys[b]);
                        let controls = m.controls(key, p, &a[m.start..]);
                        let wet = band.dynamics.saturation(
                            parts[b],
                            &controls,
                            self.fs,
                            m.curve.as_ref(),
                        );
                        m.finish(wet, &controls)
                    } else if self.kind == 6 {
                        // Single-band mix is global. A trailing CLAP selector
                        // must never be interpreted as the band's wet fraction.
                        band.dynamics.saturation(parts[b], &p[..4], self.fs, None)
                    } else {
                        band.dynamics.dynamics(
                            parts[b],
                            keys[b],
                            p,
                            self.fs,
                            self.kind,
                            if self.kind == 8 {
                                [a[8], a[9]]
                            } else {
                                [1.; 2]
                            },
                        )
                    };
                    if let Some(q) = clip {
                        v = band.clipper.tick(v, &Curve::new(q[1], q[2], q[3]), q[4]);
                    }
                    for c in 0..2 {
                        y[c] += v[c];
                    }
                }
                hi[j] = y;
            }
        }
        // The sum of an LR4 split carries one second-order all-pass per
        // crossover. Match that phase on the parallel path, before the common
        // decimator. Delay-only dry otherwise nulls the crossover at 50% mix.
        let parallel = !self.dry_phase.is_empty();
        for (y, mut unprocessed) in hi[..self.os].iter_mut().zip(dry) {
            for stage in &mut self.dry_phase {
                unprocessed = stage.tick(unprocessed);
            }
            for (v, d) in y.iter_mut().zip(unprocessed) {
                *v *= output;
                if parallel {
                    *v = d * (1. - mix) + mix * *v;
                }
            }
        }
        let direct = self.base.tick(x);
        let wet = self.down.down(&mut hi);
        let y = if mix == 0. {
            direct
        } else if parallel {
            wet
        } else {
            std::array::from_fn(|c| direct[c] * (1. - mix) + mix * wet[c])
        };
        if let Some(m) = &mut self.maximizer {
            m.finish(y, gain(a[6]), a[0] >= 0.5)
        } else {
            y
        }
    }
    /// Positive maximum gain reduction of the linked limiter and the post-SRC
    /// true-peak guard, in dB. The two maxima may occur at different instants.
    pub fn reduction_db(&self) -> Option<[f64; 2]> {
        self.maximizer.as_ref().map(|m| m.reduction_db())
    }
    /// Offline compensation flushes every delayed frame before returning.
    pub fn apply(
        &mut self,
        a: &mut [Frame],
        key: Option<&[Frame]>,
        check: &dyn Fn() -> Result<()>,
    ) -> Result<()> {
        for n in 0..a.len() + self.latency {
            if n % 1024 == 0 {
                check()?;
            }
            let y = self.tick(
                a.get(n).copied().unwrap_or_default(),
                key.and_then(|k| k.get(n)).copied().unwrap_or_default(),
            );
            if n >= self.latency {
                ensure!(y.iter().all(|v| v.is_finite()), "nonfinite DSP output");
                a[n - self.latency] = y;
            }
        }
        Ok(())
    }
}
impl Delay {
    fn reset(&mut self) {
        self.data.fill([0.; 2]);
        self.p = 0;
    }
}
impl Processor {
    /// Flush transport history after a host seek. No heap allocation.
    pub fn reset(&mut self) {
        self.frame = 0;
        self.attack = 0.;
        self.slow = 0.;
        self.base.reset();
        self.dry.reset();
        for stage in &mut self.dry_phase {
            stage.reset();
        }
        self.look.reset();
        self.up.reset();
        self.key_up.reset();
        self.down.reset();
        if let Some(Pitch(p)) = &mut self.pitch {
            p.reset();
        }
        for s in [&mut self.split, &mut self.key_split] {
            s.delay.reset();
            for b in &mut s.lr {
                b.reset();
            }
            if let Some(l) = &mut s.linear {
                l.reset();
            }
        }
        for (f, _) in &mut self.filters {
            f.reset();
        }
        if let Some(m) = &mut self.maximizer {
            m.reset();
        }
        if let Some(d) = &mut self.dispersion {
            d.reset();
        }
        self.clipper = Clipper::default();
        for b in &mut self.bands {
            b.dynamics = Band::default();
            if let Some(m) = &mut b.modulator {
                m.reset();
            }
            if let Some(t) = &mut b.transient {
                t.reset();
            }
            b.clipper = Clipper::default();
        }
        self.control.copy_from_slice(&self.settings.values);
    }
}
