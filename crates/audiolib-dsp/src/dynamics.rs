// crates/audiolib-dsp/src/dynamics.rs
//! Feed-forward dynamics with dB-domain smoothing and first-order ADAA.
use super::{Frame, gain};
#[derive(Default)]
pub struct Band {
    env: Frame,
    rms: Frame,
    hold: [usize; 2],
    open: [bool; 2],
    last: Frame,
    dc: Frame,
    prev: Frame,
}
fn knee(x: f64, width: f64) -> f64 {
    if x <= -width / 2. {
        0.
    } else if x >= width / 2. {
        x
    } else {
        (x + width / 2.).powi(2) / (2. * width)
    }
}
impl Band {
    pub fn dynamics(
        &mut self,
        x: Frame,
        key: Frame,
        p: &[f64],
        fs: f64,
        kind: usize,
        ott: [f64; 2],
    ) -> Frame {
        let [
            threshold,
            ratio,
            width,
            attack,
            release,
            hold,
            link,
            range,
            makeup,
            rms,
            ..,
        ] = *p
        else {
            unreachable!()
        };
        let mut levels = key.map(f64::abs);
        if rms >= 0.5 {
            let k = 1. - (-100. / fs).exp();
            for (i, l) in levels.iter_mut().enumerate() {
                self.rms[i] += k * (*l * *l - self.rms[i]);
                *l = self.rms[i].sqrt();
            }
        }
        let max = levels[0].max(levels[1]);
        std::array::from_fn(|i| {
            let db = 20. * (levels[i] + link * (max - levels[i])).max(1e-12).log10();
            let mut db_gain = match kind {
                4 | 5 => match p[10].round() as usize {
                    1 => knee(db - threshold, width) * (ratio - 1.),
                    2 => {
                        self.open[i] = db >= threshold - if self.open[i] { p[11] } else { 0. };
                        if self.open[i] { 0. } else { -range }
                    }
                    _ => -knee(threshold - db, width) * (ratio - 1.),
                },
                8 => {
                    // Fade upward gain out below the useful signal and stop boosting on attacks.
                    let gate = ((db + 90.) / 24.).clamp(0., 1.);
                    let target = ott[0]
                        * (gate * knee(p[10] - db, width) * (1. - 1. / p[11])
                            - knee(db - threshold, width) * (1. - 1. / ratio));
                    self.env[i] = self.env[i].min((p[10] - db).max(0.));
                    target
                }
                _ => -knee(db - threshold, width) * (1. - 1. / ratio),
            };
            db_gain = db_gain.clamp(-range, range);
            let env = &mut self.env[i];
            let attacking = if matches!(kind, 4 | 5) {
                db_gain > *env
            } else {
                db_gain.abs() > env.abs()
            };
            if attacking {
                self.hold[i] = (hold * fs / 1000.) as usize;
            }
            if !attacking && self.hold[i] > 0 {
                self.hold[i] -= 1;
            } else {
                let ms = if attacking { attack } else { release };
                let time = if kind == 8 { ott[1] } else { 1. };
                *env += (-(-1000. / (fs * ms * time)).exp_m1()) * (db_gain - *env);
            }
            x[i] * gain(*env + makeup)
        })
    }
    pub fn saturation(
        &mut self,
        x: Frame,
        p: &[f64],
        fs: f64,
        curve: Option<&super::waveshaper::Transfer>,
    ) -> Frame {
        let d = gain(p[0]);
        let mode = p[1].round() as usize;
        let offset = p[2]
            + match mode {
                1 => 0.5,
                3 => 0.25,
                _ => 0.,
            };
        let f = |x: f64| match mode {
            2 => x / (1. + x * x).sqrt(),
            3 => x.atan(),
            4 => x / (1. + x.abs()),
            _ => x.tanh(),
        };
        let integral = |x: f64| match mode {
            2 => (1. + x * x).sqrt(),
            3 => x * x.atan() - 0.5 * (x * x).ln_1p(),
            4 => x.abs() - x.abs().ln_1p(),
            _ => x.abs() + (-2. * x.abs()).exp().ln_1p(),
        };
        let mix = p.get(4).copied().unwrap_or(1.);
        std::array::from_fn(|i| {
            let now = x[i] * d + offset;
            let old = self.last[i] * d + offset;
            self.last[i] = x[i];
            let v = if (now - old).abs() < 1e-5 {
                f((now + old) * 0.5)
            } else {
                (integral(now) - integral(old)) / (now - old)
            };
            let mut centered = v - f(offset);
            if mode == 5
                && let Some(shape) = curve
            {
                // Evaluate both endpoints with this sample's drive and bias,
                // so automation never appears in the ADAA denominator.
                centered = shape.centered(now, old, offset, centered, p[5]);
            }
            let w = centered / d.powf(p[3] * 0.7);
            self.dc[i] = w - self.prev[i] + (-std::f64::consts::TAU * 5. / fs).exp() * self.dc[i];
            self.prev[i] = w;
            x[i] + mix * (self.dc[i] - x[i])
        })
    }
}
