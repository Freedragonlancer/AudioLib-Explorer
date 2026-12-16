// crates/audiolib-db/src/timbre/codec.rs
//! Bounded per-file grouping. A real event is the anchor; other vectors store signed residuals.
use audiolib_core::{
    Error, Result,
    timbre::{DIMS, Event, Feature, Mode, Range},
};
use std::sync::atomic::{AtomicBool, Ordering};
pub(super) const MAX_EVENTS: usize = 32768;
const HEADER: usize = 32;
pub(super) const FULL: usize = HEADER + DIMS;
pub(super) const DELTA: usize = HEADER + DIMS / 2;
fn invalid() -> Error {
    Error::Database("Invalid acoustic index payload".into())
}
pub(super) fn dot(a: &[u8], b: &[u8]) -> u32 {
    a.iter()
        .zip(b)
        .map(|(&x, &y)| u32::from(x) * u32::from(y))
        .sum()
}
pub(super) fn inv_all(x: &[u8]) -> f32 {
    1. / norm(x)
}
fn norm(x: &[u8]) -> f32 {
    (dot(x, x) as f32).sqrt().max(1.)
}
pub(super) fn band(mode: Mode) -> std::ops::Range<usize> {
    match mode {
        Mode::Overall | Mode::Custom => 0..audiolib_core::timbre::BASE_DIMS,
        Mode::Pitch => 344..356,
        Mode::Timbre => 0..48,
        Mode::Movement => 48..240,
        Mode::Envelope => 240..252,
    }
}
pub(super) fn inv(x: &[u8], mode: Mode) -> f32 {
    1. / norm(&x[band(mode)])
}
fn distance(a: &Feature, b: &Feature, na: f32, nb: f32) -> Option<f32> {
    let duration = (a.duration_ms as f32 / b.duration_ms as f32).log2().abs();
    if duration > 1. {
        return None;
    }
    let mut diff = [0u32; 2];
    let mut n = 0;
    for (&l, &r) in a.tone.iter().zip(&b.tone) {
        if l == 255 || r == 255 {
            continue;
        }
        diff[0] += u32::from((l >> 4).abs_diff(r >> 4));
        diff[1] += u32::from((l & 15).abs_diff(r & 15));
        n += 15;
    }
    let tone = diff[0].max(diff[1]) as f32 / n.max(1) as f32;
    if tone > 0.38 {
        return None;
    }
    let cosine = dot(&a.values[..304], &b.values[..304]) as f32 * na * nb;
    (cosine >= 0.94).then_some(1. - cosine + 0.014 * duration + 0.06 * tone)
}
/// Partition pathological recordings into bounded groups to avoid quadratic memory growth.
fn assign(events: &[Event], cancel: &AtomicBool) -> Result<Vec<usize>> {
    let mut out = Vec::with_capacity(events.len());
    for block in events.chunks(128) {
        let offset = out.len();
        let n = block.len();
        let norms: Vec<_> = block
            .iter()
            .map(|e| inv(&e.feature.values, Mode::Overall))
            .collect();
        let mut cost = vec![vec![f32::INFINITY; n]; n];
        for i in 0..n {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            for j in 0..=i {
                if let Some(d) = distance(&block[i].feature, &block[j].feature, norms[i], norms[j])
                {
                    cost[i][j] = d;
                    cost[j][i] = d;
                }
            }
        }
        let mut left: Vec<usize> = (0..n).collect();
        let mut selected = Vec::new();
        while !left.is_empty() {
            let gain = |i: usize| {
                left.iter()
                    .map(|&j| (1. - cost[i][j] * 0.3).max(0.))
                    .sum::<f32>()
            };
            let best = (0..n)
                .map(|i| (i, gain(i)))
                .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
                .unwrap()
                .0;
            selected.push(best);
            left.retain(|&j| !cost[best][j].is_finite());
        }
        for row in cost {
            let best = *selected
                .iter()
                .min_by(|&&a, &&b| row[a].total_cmp(&row[b]))
                .unwrap();
            out.push(offset + best);
        }
    }
    Ok(out)
}
pub(super) struct Encoded {
    pub heads: Vec<u8>,
    pub tails: Vec<u8>,
}
pub(super) fn encode(events: &[Event], cancel: &AtomicBool) -> Result<Encoded> {
    if events.len() > MAX_EVENTS {
        return Err(invalid());
    }
    for e in events {
        e.feature.validate()?;
    }
    let anchors = assign(events, cancel)?;
    let mut heads = vec![];
    let mut tails = vec![];
    for (i, e) in events.iter().enumerate() {
        let rep = anchors[i];
        let f = &e.feature;
        let data = if i == rep { &mut heads } else { &mut tails };
        let length = u32::try_from(e.range.end.checked_sub(e.range.start).ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        data.extend(e.range.start.to_le_bytes());
        data.extend(length.to_le_bytes());
        data.extend((i as u16).to_le_bytes());
        data.extend((rep as u16).to_le_bytes());
        data.extend(f.duration_ms.to_le_bytes());
        data.extend(f.peak_hz.to_le_bytes());
        data.extend(f.tone);
        if rep == i {
            data.extend([0, 0]);
            data.extend(&f.values);
        } else {
            let a = &events[rep].feature.values;
            let diff = |k: usize| f.values[k] as i16 - a[k] as i16;
            let max = (0..DIMS)
                .map(|k| diff(k).unsigned_abs())
                .max()
                .unwrap()
                .max(1);
            data.extend(max.to_le_bytes());
            let code = |k: usize| ((diff(k) as f32 * 7. / max as f32).round() as i8 + 7) as u8;
            for k in (0..DIMS).step_by(2) {
                data.push(code(k) << 4 | code(k + 1));
            }
        }
    }
    Ok(Encoded { heads, tails })
}
pub(super) fn head_values(data: &[u8]) -> &[u8] {
    &data[HEADER..]
}
pub(super) struct Candidate {
    pub event: Event,
    pub ordinal: u32,
    pub representative: u32,
}
pub(super) fn decode(heads: &[u8], tails: &[u8], frames: u64) -> Result<Vec<Candidate>> {
    let n = heads.len() / FULL + tails.len() / DELTA;
    if n > MAX_EVENTS || !heads.len().is_multiple_of(FULL) || !tails.len().is_multiple_of(DELTA) {
        return Err(invalid());
    }
    let mut anchors = vec![None; n];
    let mut seen = vec![false; n];
    let mut out = Vec::with_capacity(n);
    for data in heads.chunks_exact(FULL).chain(tails.chunks_exact(DELTA)) {
        let u16_at = |p| u16::from_le_bytes([data[p], data[p + 1]]);
        let u32_at = |p: usize| u32::from_le_bytes(data[p..p + 4].try_into().unwrap());
        let start = u64::from_le_bytes(data[..8].try_into().unwrap());
        let end = start
            .checked_add(u64::from(u32_at(8)))
            .ok_or_else(invalid)?;
        let (i, rep) = (usize::from(u16_at(12)), usize::from(u16_at(14)));
        if i >= n || rep >= n || seen[i] || end <= start || end > frames {
            return Err(invalid());
        }
        seen[i] = true;
        let max = u16_at(30);
        let values = if data.len() == FULL {
            if rep != i || max != 0 {
                return Err(invalid());
            }
            anchors[i] = Some(head_values(data));
            head_values(data).to_vec()
        } else {
            let anchor = anchors[rep].ok_or_else(invalid)?;
            if max == 0 || max > 255 {
                return Err(invalid());
            }
            let mut values = Vec::with_capacity(DIMS);
            for (&v, d) in anchor
                .iter()
                .zip(head_values(data).iter().flat_map(|b| [b >> 4, b & 15]))
            {
                if d > 14 {
                    return Err(invalid());
                }
                values.push(
                    (v as f32 + ((d as f32 - 7.) * max as f32 / 7.).round()).clamp(0., 255.) as u8,
                );
            }
            let base = &mut values[..audiolib_core::timbre::BASE_DIMS];
            let peak = *base.iter().max().unwrap();
            if peak == 0 {
                return Err(invalid());
            }
            for v in base {
                *v = (*v as f32 * 255. / peak as f32).round() as u8;
            }
            values
        };
        let feature = Feature {
            values,
            duration_ms: u32_at(16),
            peak_hz: u16_at(20),
            tone: data[22..30].try_into().unwrap(),
        };
        feature.validate()?;
        out.push(Candidate {
            event: Event {
                range: Range { start, end },
                feature,
            },
            ordinal: i as u32 + 1,
            representative: rep as u32 + 1,
        });
    }
    Ok(out)
}
