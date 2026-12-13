// crates/audiolib-dsp/src/edit.rs
//! Sample-accurate repairs and complex STFT editing of a bounded region.
use super::{gain, *};
use anyhow::{Context, bail};
use rustfft::{FftPlanner, num_complex::Complex64 as C};
use serde_json::json;
use std::f64::consts::{PI, TAU};
/// Gain edits use source-relative frame times. Selection geometry is static.
pub fn gain_lane(v: &Value) -> Result<Vec<Point>> {
    let Some(map) = v.get("automation") else {
        return Ok(Vec::new());
    };
    let obj = map.as_object().context("invalid edit automation")?;
    ensure!(
        v["mode"] == "gain" && obj.len() == 1 && obj.contains_key("gain_db"),
        "use gain_db automation on gain edits"
    );
    let lane: Vec<Point> = serde_json::from_value(obj["gain_db"].clone())?;
    ensure!(
        !lane.is_empty()
            && lane.windows(2).all(|w| w[0].frame < w[1].frame)
            && lane.iter().all(|p| (-240.0..=60.).contains(&p.value)),
        "invalid edit gain lane"
    );
    Ok(lane)
}
fn size(v: &Value, k: &str, d: usize) -> Result<usize> {
    v.get(k).map_or(Ok(d), |x| {
        usize::try_from(x.as_u64().context("expected integer frame")?).map_err(Into::into)
    })
}
fn num(v: &Value, k: &str, d: f64) -> Result<f64> {
    v.get(k)
        .map_or(Ok(d), |x| x.as_f64().context("expected number"))
}
fn fft_n(v: &Value) -> Result<usize> {
    let n = size(v, "fft_size", 8192)?;
    ensure!(
        (256..=131072).contains(&n) && n.is_power_of_two(),
        "invalid fft_size"
    );
    Ok(n)
}
fn channel(v: &Value) -> Result<usize> {
    let ch = size(v, "channel", 2)?;
    ensure!(ch <= 2, "channel 0/1 or 2 for both");
    Ok(ch)
}
/// Edits are relative to the selected dry take, in source frames.
pub fn apply(
    a: &mut [Frame],
    fs: u32,
    os: usize,
    v: &Value,
    check: &dyn Fn() -> Result<()>,
) -> Result<()> {
    ensure!(
        v.as_object().is_some_and(|obj| obj.keys().all(|k| matches!(
            k.as_str(),
            "type"
                | "mode"
                | "channel"
                | "start_frame"
                | "end_frame"
                | "gain_db"
                | "automation"
                | "from_frame"
                | "values"
                | "points"
                | "fft_size"
                | "low_hz"
                | "high_hz"
                | "polygon"
                | "feather_frames"
                | "feather_hz"
                | "from_hz"
        ))),
        "unknown edit field"
    );
    let start = size(v, "start_frame", 0)?;
    let end = size(v, "end_frame", a.len())?;
    ensure!(start < end && end <= a.len(), "invalid edit interval");
    let mode = v["mode"].as_str().context("edit mode required")?;
    let spectrum = v["type"] == "spectral_edit";
    for key in v.as_object().unwrap().keys() {
        let applies = match key.as_str() {
            "values" => !spectrum && mode == "write",
            "points" => !spectrum && mode == "draw",
            "gain_db" | "automation" => mode == "gain",
            "fft_size" | "low_hz" | "high_hz" | "polygon" | "feather_frames" | "feather_hz"
            | "from_hz" => spectrum,
            _ => true,
        };
        ensure!(applies, "{key} does not apply to {} {mode}", v["type"]);
    }
    let ch = channel(v)?;
    let from = size(v, "from_frame", 0)?;
    let len = end - start;
    let db = num(v, "gain_db", 0.)?;
    ensure!((-240.0..=60.).contains(&db), "gain out of range");
    if v["type"] == "spectral_edit" {
        return spectral(a, fs, os, v, start..end, check);
    }
    ensure!(v["type"] == "sample_edit", "unknown edit type");
    let lane = gain_lane(v)?;
    let copied = if mode == "copy" {
        Some(
            a.get(from..from.checked_add(len).context("invalid copy")?)
                .context("invalid copy")?
                .to_vec(),
        )
    } else {
        None
    };
    let vals = v.get("values").and_then(Value::as_array);
    let knots: Vec<Point> = serde_json::from_value(v.get("points").cloned().unwrap_or(json!([])))?;
    if mode == "draw" {
        ensure!(
            !knots.is_empty()
                && knots.windows(2).all(|p| p[0].frame < p[1].frame)
                && knots.last().is_some_and(|p| p.frame < len as u64),
            "invalid draw points"
        );
    }
    if mode == "write" {
        ensure!(
            vals.is_some_and(|x| x.len() == len),
            "one value per frame required"
        );
    }
    for c in 0..2 {
        if ch != 2 && ch != c {
            continue;
        }
        let left = a.get(start.wrapping_sub(1)).map_or(0., |x| x[c]);
        let right = a.get(end).map_or(0., |x| x[c]);
        let m0 = left - a.get(start.wrapping_sub(2)).map_or(left, |x| x[c]);
        let m1 = a.get(end + 1).map_or(right, |x| x[c]) - right;
        for (i, x) in a[start..end].iter_mut().enumerate() {
            if i % 4096 == 0 {
                check()?;
            }
            let t = i as f64 / (len - 1).max(1) as f64;
            x[c] = match mode {
                "write" => vals.unwrap()[i].as_f64().context("invalid sample")?,
                "draw" => curve(&knots, i as u64, x[c], false),
                "silence" => 0.,
                "invert" => -x[c],
                "gain" => x[c] * gain(curve(&lane, (start + i) as u64, db, false)),
                "fade_in" => x[c] * (PI * t / 2.).sin(),
                "fade_out" => x[c] * (PI * t / 2.).cos(),
                "copy" => copied.as_ref().unwrap()[i][c],
                "repair" => {
                    let t = (i + 1) as f64 / (len + 1) as f64;
                    left + (right - left) * t * t * (3. - 2. * t)
                        + t * (1. - t) * ((1. - t) * m0 - t * m1) * (len + 1).min(8) as f64
                }
                _ => bail!("unknown sample edit mode"),
            };
            ensure!(x[c].is_finite(), "invalid edited PCM");
        }
    }
    Ok(())
}
fn window(i: usize, n: usize) -> f64 {
    0.5 - 0.5 * (TAU * i as f64 / n as f64).cos()
}
fn feather(x: f64, w: f64) -> f64 {
    if x < 0. {
        0.
    } else if w <= 0. {
        1.
    } else {
        0.5 - 0.5 * (PI * (x / w).min(1.)).cos()
    }
}
fn mask(x: f64, y: f64, p: &[[f64; 2]], dx: f64, dy: f64) -> f64 {
    if p.is_empty() {
        return 1.;
    }
    let mut inside = false;
    let mut dist = f64::MAX;
    for (a, b) in p.iter().zip(p.iter().cycle().skip(1)) {
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        let (u, v) = ((b[0] - a[0]) / dx, (b[1] - a[1]) / dy);
        let (s, t) = ((x - a[0]) / dx, (y - a[1]) / dy);
        let r = ((u * s + v * t) / (u * u + v * v).max(1e-20)).clamp(0., 1.);
        dist = dist.min((s - r * u).hypot(t - r * v));
    }
    if inside { feather(dist, 1.) } else { 0. }
}
fn spectral(
    a: &mut [Frame],
    fs: u32,
    os: usize,
    v: &Value,
    range: std::ops::Range<usize>,
    check: &dyn Fn() -> Result<()>,
) -> Result<()> {
    let base = fft_n(v)?;
    let n = base * os;
    let hop = n / 8;
    let ch = channel(v)?;
    let mode = v["mode"].as_str().unwrap_or("");
    ensure!(
        matches!(mode, "gain" | "erase" | "repair" | "copy"),
        "unknown spectral operation"
    );
    let lo = num(v, "low_hz", 0.)?;
    let hi = num(v, "high_hz", fs as f64 / 2.)?;
    let dx = num(v, "feather_frames", 0.)?;
    let dy = num(v, "feather_hz", 0.)?;
    ensure!(
        0. <= lo && lo < hi && hi <= fs as f64 / 2. && dx >= 0. && dy >= 0.,
        "invalid spectral selection"
    );
    let poly: Vec<[f64; 2]> =
        serde_json::from_value(v.get("polygon").cloned().unwrap_or(json!([])))?;
    ensure!(
        poly.is_empty() || (3..=256).contains(&poly.len()),
        "invalid polygon"
    );
    let from = size(v, "from_frame", 0)?;
    if mode == "copy" {
        ensure!(from <= a.len() - range.len(), "copy outside source");
    }
    let src_hz = num(v, "from_hz", lo)?;
    ensure!(
        src_hz >= 0. && src_hz + hi - lo <= fs as f64 / 2.,
        "copy outside band"
    );
    let lane = gain_lane(v)?;
    let base_db = num(v, "gain_db", 0.)?;
    let first = range.start.saturating_sub(2 * base).min(if mode == "copy" {
        from.saturating_sub(base)
    } else {
        usize::MAX
    });
    let last = a.len().min((range.end + 2 * base).max(if mode == "copy" {
        from + range.len() + base
    } else {
        0
    }));
    let len = last - first;
    let mut selected = false;
    let mut delta = a[first..last].to_vec();
    oversampled(&mut delta, os, |data| {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(n);
        let ifft = planner.plan_fft_inverse(n);
        let win: Vec<_> = (0..n).map(|i| window(i, n)).collect();
        for c in 0..2 {
            if ch != 2 && ch != c {
                for x in data.iter_mut() {
                    x[c] = 0.;
                }
                continue;
            }
            let mut samples = vec![0.; data.len()];
            let spectrum = |center: isize| {
                let mut z: Vec<_> = win
                    .iter()
                    .enumerate()
                    .map(|(i, w)| {
                        C::new(
                            w * data
                                .get((center + i as isize - (n / 2) as isize) as usize)
                                .map_or(0., |x| x[c]),
                            0.,
                        )
                    })
                    .collect();
                fft.process(&mut z);
                z
            };
            let l = (range.start - first) * os;
            let r = (range.end - first) * os;
            let before = l as isize - (n / 2) as isize;
            let after = (r + n / 2) as isize;
            let context = if mode == "repair" {
                ensure!(
                    range.start >= base || range.end + base <= a.len(),
                    "repair needs surrounding audio"
                );
                Some((
                    spectrum(before),
                    spectrum(after),
                    spectrum(before - hop as isize),
                    spectrum(after + hop as isize),
                ))
            } else {
                None
            };
            // A sub-hop selection otherwise sees only its left edge, where
            // a nonzero feather or polygon mask can have zero weight.
            let first_center = if r - l <= hop { l + (r - l) / 2 } else { l };
            for center in (first_center..r).step_by(hop) {
                check()?;
                let mut z = spectrum(center as isize);
                let copy = (mode == "copy").then(|| {
                    spectrum(center as isize + (from as isize - range.start as isize) * os as isize)
                });
                let t = (center as isize - before) as f64 / (after - before) as f64;
                let x = first as f64 + center as f64 / os as f64;
                let g = if mode == "erase" {
                    0.
                } else {
                    gain(curve(&lane, x as u64, base_db, false))
                };
                let hz = fs as f64 / base as f64;
                for k in 0..=n / 2 {
                    let y = k as f64 * hz;
                    let old = z[k];
                    let w = feather((x - range.start as f64).min(range.end as f64 - x), dx)
                        * feather((y - lo).min(hi - y), dy);
                    let w = if w > 0. {
                        w * mask(x, y, &poly, dx.max(1e-6), dy.max(1e-6))
                    } else {
                        0.
                    };
                    selected |= w > 0.;
                    let new = if w == 0. {
                        old
                    } else if let Some((a, b, prev, next)) = &context {
                        let freq = TAU * k as f64 / n as f64;
                        let predict = |u: C, v: C, d: f64| {
                            let slope = freq
                                + ((v * u.conj()).arg() - freq * hop as f64 + PI).rem_euclid(TAU)
                                    / hop as f64
                                - PI / hop as f64;
                            slope * d
                        };
                        let left =
                            a[k].arg() + predict(prev[k], a[k], center as f64 - before as f64);
                        let right =
                            b[k].arg() + predict(b[k], next[k], center as f64 - after as f64);
                        let wt = if range.start < base {
                            1.
                        } else if range.end + base > first + len {
                            0.
                        } else {
                            t
                        };
                        let phase = left + ((right - left + PI).rem_euclid(TAU) - PI) * wt;
                        C::from_polar(a[k].norm() * (1. - wt) + b[k].norm() * wt, phase)
                    } else if let Some(src) = &copy {
                        let shift = ((src_hz - lo) / hz).round() as isize;
                        src[(k as isize + shift).clamp(0, (n / 2) as isize) as usize]
                            * C::from_polar(
                                1.,
                                -TAU * shift as f64 * (center - l) as f64 / n as f64,
                            )
                    } else {
                        old * g
                    };
                    z[k] = (new - old) * w;
                    if k == 0 || k == n / 2 {
                        z[k].im = 0.;
                    } else {
                        z[n - k] = z[k].conj();
                    }
                }
                ifft.process(&mut z);
                for (i, v) in z.iter().enumerate() {
                    if let Some(s) = samples.get_mut((center + i).wrapping_sub(n / 2)) {
                        *s += v.re * win[i] / (3. * n as f64);
                    }
                }
            }
            for (x, y) in data.iter_mut().zip(samples) {
                x[c] = y;
            }
        }
        Ok(())
    })?;
    ensure!(
        selected,
        "spectral selection missed every bin; adjust time, band, feather or FFT size"
    );
    for (x, d) in a[first..last].iter_mut().zip(delta) {
        for c in 0..2 {
            x[c] += d[c];
        }
    }
    Ok(())
}
/// Query a bounded complex spectrum tile. The same bins are used for edits.
pub fn spectrum(a: &[Frame], fs: u32, v: &Value) -> Result<Value> {
    let n = fft_n(v)?;
    let ch = size(v, "channel", 0)?;
    ensure!(ch < 2, "spectrum needs channel 0 or 1");
    let rows = size(v, "rows", 1)?;
    let start = size(v, "start_bin", 0)?;
    let bins = size(v, "bins", (n / 2 + 1).saturating_sub(start).min(256))?;
    ensure!(
        (1..=512).contains(&rows)
            && bins > 0
            && bins <= 65536 / rows
            && start <= n / 2
            && start + bins <= n / 2 + 1,
        "invalid spectrum tile"
    );
    let fft = FftPlanner::new().plan_fft_forward(n);
    let mut data = vec![];
    for offset in (0..a.len()).step_by(n / 8).take(rows) {
        let mut z: Vec<_> = (0..n)
            .map(|i| C::new(a.get(i + offset).map_or(0., |x| x[ch]) * window(i, n), 0.))
            .collect();
        fft.process(&mut z);
        data.push(
            z[start..start + bins]
                .iter()
                .enumerate()
                .map(|(j, y)| {
                    [
                        y.norm()
                            * if j + start == 0 || j + start == n / 2 {
                                2.
                            } else {
                                4.
                            }
                            / n as f64,
                        y.arg(),
                    ]
                })
                .collect::<Vec<_>>(),
        );
    }
    Ok(
        json!({"fft_size":n,"hop":n/8,"bin_hz":fs as f64/n as f64,"start_bin":start,"columns":["amplitude","phase_rad"],"data":data}),
    )
}
