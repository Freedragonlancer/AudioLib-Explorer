// crates/audiolib-db/src/timbre/ranking.rs
//! Shift the prompt, not the library. Warp short contours only after file selection.
use super::codec;
use audiolib_core::timbre::{Bias, Feature, Mode, Options, SHIFTS};

/// Invert a proposed audition shift to predict the spectrum to look for at native pitch.
pub(super) fn projections(features: &[Feature], transpose: bool) -> Vec<(i8, Feature)> {
    let mut out = Vec::new();
    let mel = |hz: f32| (1. + hz / 700.).ln();
    let step = (mel(7600.) - mel(40.)) / 49.;
    for &shift in &SHIFTS[..if transpose { SHIFTS.len() } else { 1 }] {
        let ratio = 2f32.powf(shift as f32 / 12.);
        let sample: [f32; 48] = std::array::from_fn(|i| {
            let hz = 700. * ((mel(40.) + step * (i + 1) as f32).exp() - 1.);
            (mel(hz * ratio) - mel(40.)) / step - 1.
        });
        for source in features {
            let mut target = source.clone();
            if shift != 0 {
                for offset in [0, 48, 96, 144, 192, 252] {
                    let src = &source.values[offset..offset + 48];
                    let dst = &mut target.values[offset..offset + 48];
                    for (val, &pos) in dst.iter_mut().zip(&sample) {
                        *val = if (0.0..=47.).contains(&pos) {
                            let k = pos as usize;
                            let a = src[k] as f32;
                            (a + (src[(k + 1).min(47)] as f32 - a) * pos.fract()).round() as u8
                        } else {
                            0
                        };
                    }
                    // Restore the block's energy after interpolation on the nonlinear Mel axis.
                    let scale = codec::inv_all(dst) / codec::inv_all(src);
                    for v in dst {
                        *v = (*v as f32 * scale).round() as u8;
                    }
                }
                target.peak_hz = (source.peak_hz as f32 / ratio).round() as u16;
                if target.peak_hz > 8000 {
                    continue;
                }
                for x in &mut target.values[344..356] {
                    if *x >= 24 {
                        *x = (*x as f32 - shift as f32 * 223. / 96.)
                            .round()
                            .clamp(32., 255.) as u8;
                    }
                }
            }
            out.push((shift, target));
        }
    }
    out
}

fn cosine(a: &[u8], b: &[u8]) -> f32 {
    codec::dot(a, b) as f32 * codec::inv_all(a) * codec::inv_all(b)
}
fn closeness(a: &[u8], b: &[u8]) -> f32 {
    1. - a
        .iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y) as f32)
        .sum::<f32>()
        / (255. * a.len() as f32)
}
fn pitch_bin(a: u8, b: u8) -> f32 {
    match (a >= 24, b >= 24) {
        (true, true) => 1. / (1. + (a.abs_diff(b) as f32 / 12.).powi(2)),
        (false, false) => 0.5,
        _ => 0.,
    }
}
fn pitch(a: &[u8], b: &[u8]) -> f32 {
    let mut sum = 0.;
    let mut n = 0;
    for (&x, &y) in a[344..356].iter().zip(&b[344..356]) {
        if x >= 24 || y >= 24 {
            sum += pitch_bin(x, y);
            n += 1;
        }
    }
    if n == 0 { 0. } else { sum / n as f32 }
}
/// Inverse norms shared by all pitch projections for this row.
pub(super) fn scales(v: &[u8], overall: f32) -> [f32; 4] {
    [
        overall,
        codec::inv_all(&v[..48]),
        codec::inv_all(&v[48..240]),
        codec::inv_all(&v[240..252]),
    ]
}

/// Each of the four dot products is computed only once. Their integer sum is
/// exactly the full legacy block dot product, even for the nine-shift search.
pub(super) fn custom(a: &[u8], b: &[u8], sa: &[f32; 4], sb: &[f32; 4], w: [f32; 5]) -> f32 {
    let colour = codec::dot(&a[..48], &b[..48]);
    let motion = codec::dot(&a[48..240], &b[48..240]);
    let envelope = codec::dot(&a[240..252], &b[240..252]);
    let full = colour + motion + envelope + codec::dot(&a[252..304], &b[252..304]);
    let pitched = if w[4] == 0. { 0. } else { w[4] * pitch(a, b) };
    full as f32 * sa[0] * sb[0] * w[0]
        + colour as f32 * sa[1] * sb[1] * w[1]
        + motion as f32 * sa[2] * sb[2] * w[2]
        + envelope as f32 * sa[3] * sb[3] * w[3]
        + pitched
}
pub(super) fn coarse_pitch(a: &[u8], b: &[u8]) -> f32 {
    pitch(a, b)
}

/// Sakoe-Chiba band of two bins with a step penalty. Both endpoints remain anchored.
fn align(a: &[u8], b: &[u8], pitch_weight: f32) -> f32 {
    let mut prev = [f32::INFINITY; 13];
    prev[0] = 0.;
    let peak = |v: &[u8]| *v[240..252].iter().max().unwrap() as f32;
    let pa = peak(a).max(1.);
    let pb = peak(b).max(1.);
    for i in 0usize..12 {
        let mut next = [f32::INFINITY; 13];
        for j in i.saturating_sub(2)..=(i + 2).min(11) {
            let e = (a[240 + i] as f32 / pa - b[240 + j] as f32 / pb).abs();
            let (x, y) = (a[344 + i], b[344 + j]);
            let cost = if x < 24 && y < 24 {
                e
            } else {
                e * (1. - pitch_weight) + pitch_weight * (1. - pitch_bin(x, y))
            };
            next[j + 1] = cost + prev[j].min(prev[j + 1].min(next[j]) + 0.045);
        }
        prev = next;
    }
    (1. - prev[12] / 12.).clamp(0., 1.)
}

/// Pure pitch queries require stable peaks even without a one-semitone restriction.
pub(super) fn requires_peak(opt: &Options) -> bool {
    opt.strict_pitch
        || opt.mode == Mode::Pitch
        || (opt.mode == Mode::Custom && matches!(opt.weights.values(), [0, 0, 0, 0, _]))
}

pub(super) fn score(a: &Feature, f: &Feature, shift: i8, opt: &Options) -> Option<f32> {
    let ratio = a.duration_ms as f32 / f.duration_ms as f32;
    if opt.strict_duration && !(0.75..=1.333334).contains(&ratio) {
        return None;
    }
    let pitched = a.peak_hz != 0 && f.peak_hz != 0;
    let semitones = if pitched {
        (a.peak_hz as f32 / f.peak_hz as f32).log2().abs() * 12.
    } else {
        f32::INFINITY
    };
    if (opt.strict_pitch && semitones > 1.) || (!pitched && requires_peak(opt)) {
        return None;
    }
    let (x, y) = (&a.values, &f.values);
    let p = if pitched {
        0.55 / (1. + (semitones / 2.).powi(2)) + 0.45 * pitch(x, y)
    } else {
        pitch(x, y)
    };
    let timbre = cosine(&x[..48], &y[..48]);
    let texture =
        closeness(&x[356..364], &y[356..364]) * 0.55 + closeness(&x[376..384], &y[376..384]) * 0.45;
    // MFCCs use the original filter bank. Do not compare an unshifted cepstrum to a shifted one.
    let colour = if shift == 0 {
        0.70 * timbre + 0.17 * closeness(&x[304..344], &y[304..344]) + 0.13 * texture
    } else {
        0.87 * timbre + 0.13 * texture
    };
    let movement =
        0.86 * cosine(&x[48..240], &y[48..240]) + 0.14 * closeness(&x[380..384], &y[380..384]);
    let envelope =
        0.78 * cosine(&x[240..252], &y[240..252]) + 0.22 * closeness(&x[364..372], &y[364..372]);
    let full = 0.64 * cosine(&x[..304], &y[..304])
        + 0.22 * colour
        + 0.08 * envelope
        + 0.06 * closeness(&x[372..376], &y[372..376]);
    let full = if pitched {
        0.87 * full + 0.13 * p
    } else {
        full
    };
    let mut similarity = match opt.mode {
        Mode::Overall => full,
        Mode::Timbre => colour,
        Mode::Envelope => envelope,
        Mode::Movement => movement,
        Mode::Pitch => p,
        Mode::Custom => {
            let weights = opt.weights.values().map(f32::from);
            let total = weights.iter().sum::<f32>();
            weights
                .iter()
                .zip([full, colour, movement, envelope, p])
                .map(|(w, v)| w * v)
                .sum::<f32>()
                / total.max(1.)
        }
    };
    if opt.dtw {
        let (mix, pitch_weight) = match opt.mode {
            Mode::Pitch => (0.32, 1.),
            Mode::Envelope => (0.46, 0.),
            Mode::Movement => (0.28, 0.4),
            Mode::Overall => (0.18, 0.33),
            Mode::Timbre => (0., 0.),
            Mode::Custom => {
                let [overall, _, movement, envelope, pitch] = opt.weights.values().map(f32::from);
                let total = opt
                    .weights
                    .values()
                    .into_iter()
                    .map(f32::from)
                    .sum::<f32>()
                    .max(1.);
                let mix =
                    (0.18 * overall + 0.28 * movement + 0.46 * envelope + 0.32 * pitch) / total;
                (
                    mix,
                    (0.06 * overall + 0.112 * movement + 0.32 * pitch) / (total * mix).max(1e-6),
                )
            }
        };
        if mix > 0. {
            similarity = similarity * (1. - mix) + mix * align(x, y, pitch_weight);
        }
    }
    let (t, n) = f.fractions();
    let affinity = match opt.bias {
        Bias::Auto => {
            let mut diff = 0.;
            let mut count = 0.;
            for (&l, &r) in a.tone.iter().zip(&f.tone) {
                if l == 255 || r == 255 {
                    continue;
                }
                diff += ((l >> 4).abs_diff(r >> 4) + (l & 15).abs_diff(r & 15)) as f32 / 30.;
                count += 1.;
            }
            if count > 0. {
                1. - diff / count
            } else {
                similarity
            }
        }
        Bias::Tonal => t,
        Bias::Noise => n,
    };
    let weight = if opt.bias == Bias::Auto { 0.08 } else { 0.35 };
    Some(
        (similarity * (1. - weight) + affinity * weight - 0.0015 * shift.unsigned_abs() as f32)
            .clamp(0., 1.),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warping_follows_small_time_offsets_but_not_reversed_events() {
        let mut a = vec![0; 384];
        let mut b = a.clone();
        let mut c = a.clone();
        a[242] = 210;
        b[243] = 210;
        c[249] = 210;
        assert!(align(&a, &b, 0.) > align(&a, &c, 0.));
        assert!(align(&a, &a, 0.) > align(&a, &b, 0.));
    }
}

#[cfg(test)]
#[test]
fn custom_coarse_score_is_the_weighted_sum_of_normalized_aspects() {
    let a: Vec<_> = (0..384).map(|i| (i * 17 % 256) as u8).collect();
    let b: Vec<_> = (0..384).map(|i| (i * 3 % 127) as u8).collect();
    let w = [0.18, 0.22, 0.37, 0.13, 0.1];
    let direct = cosine(&a[..304], &b[..304]) * w[0]
        + cosine(&a[..48], &b[..48]) * w[1]
        + cosine(&a[48..240], &b[48..240]) * w[2]
        + cosine(&a[240..252], &b[240..252]) * w[3]
        + pitch(&a, &b) * w[4];
    let sa = scales(&a, codec::inv(&a, Mode::Overall));
    let sb = scales(&b, codec::inv(&b, Mode::Overall));
    assert!((custom(&a, &b, &sa, &sb, w) - direct).abs() < 1e-6);
}
