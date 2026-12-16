// app/audiolib-desktop/src/waveform_view.rs
//! Waveform viewport and pixel rendering, independent of transport processing.
use audiolib_audio::{SPECTRAL_PEAK_BASE, WaveformData, spectral_color};

const SPECTRAL_BACKGROUND: [u8; 4] = [132, 144, 148, 255];
const NORMAL_BACKGROUND: [u8; 4] = [29, 35, 40, 255];

#[derive(Clone, Copy, Debug)]
pub(crate) struct WaveView {
    pub zoom: f64,
    pub scroll: f64,
    pub gain_db: f32,
    pub opacity: f32,
    pub noise: f32,
    pub variance: f32,
    pub spectral: bool,
}
impl Default for WaveView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            scroll: 0.0,
            gain_db: 0.0,
            opacity: 0.85,
            noise: 1.0,
            variance: 0.38,
            spectral: true,
        }
    }
}
impl WaveView {
    pub fn range(self, duration: f64) -> (f64, f64) {
        let span = duration / self.zoom.clamp(1.0, 128.0);
        let start = (duration - span).max(0.0) * self.scroll.clamp(0.0, 1.0);
        (start, start + span)
    }
    pub fn zoom_at(&mut self, factor: f64, position: f64, duration: f64) {
        let (start, end) = self.range(duration);
        let anchor = if (start..=end).contains(&position) {
            position
        } else {
            (start + end) * 0.5
        };
        self.zoom = (self.zoom * factor).clamp(1.0, 128.0);
        let span = duration / self.zoom;
        self.scroll = if duration > span {
            (anchor - span * 0.5).clamp(0.0, duration - span) / (duration - span)
        } else {
            0.0
        };
    }

    /// Accumulates zoom around a source time from the displayed Waveform.
    /// The caller resolves `anchor` from the displayed range, which can differ
    /// from this pending view while rendering. The anchor keeps its pointer
    /// fraction unless a source boundary constrains it; invalid inputs are ignored.
    pub fn zoom_at_anchor(&mut self, factor: f64, anchor: f64, fraction: f64, duration: f64) {
        if !factor.is_finite()
            || factor <= 0.0
            || !anchor.is_finite()
            || !fraction.is_finite()
            || !duration.is_finite()
            || duration <= 0.0
            || !self.zoom.is_finite()
            || !self.scroll.is_finite()
        {
            return;
        }
        let anchor = anchor.clamp(0.0, duration);
        let fraction = fraction.clamp(0.0, 1.0);
        let zoom = (self.zoom.clamp(1.0, 128.0) * factor).clamp(1.0, 128.0);
        let span = duration / zoom;
        let travel = (duration - span).max(0.0);
        let scroll = if travel > 0.0 {
            (anchor - span * fraction).clamp(0.0, travel) / travel
        } else {
            0.0
        };
        self.zoom = zoom;
        self.scroll = scroll;
    }

    /// Interpolate source bounds at constant perceived magnification speed
    /// with an ease-out. A shared pointer anchor stays at the same pixel.
    pub(crate) fn towards(self, target: Self, progress: f64) -> Self {
        if progress >= 1.0 || self.zoom == target.zoom {
            return target;
        }
        if progress <= 0.0 {
            return self;
        }
        let t = 1.0 - (1.0 - progress).powi(3);
        let zoom = self.zoom * (target.zoom / self.zoom).powf(t);
        let (left, _) = self.range(1.0);
        let (right, _) = target.range(1.0);
        let span = zoom.recip();
        let fraction = (span - self.zoom.recip()) / (target.zoom.recip() - self.zoom.recip());
        let start = left + (right - left) * fraction;
        let scroll = if span < 1.0 {
            (start / (1.0 - span)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self {
            zoom,
            scroll,
            ..target
        }
    }
}

/// One time-ruler tick: its position as a fraction of the visible range and, on
/// major ticks, its time label.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RulerMark {
    pub fraction: f64,
    pub label: Option<String>,
}

/// Label steps in seconds, each with the minor divisions drawn between labels.
const RULER_STEPS: &[(f64, u32)] = &[
    (0.001, 5),
    (0.002, 4),
    (0.005, 5),
    (0.01, 5),
    (0.02, 4),
    (0.05, 5),
    (0.1, 5),
    (0.2, 4),
    (0.5, 5),
    (1.0, 5),
    (2.0, 4),
    (5.0, 5),
    (10.0, 5),
    (15.0, 3),
    (30.0, 6),
    (60.0, 6),
    (120.0, 4),
    (300.0, 5),
    (600.0, 5),
    (900.0, 3),
    (1800.0, 6),
    (3600.0, 6),
];
/// At most this many labelled intervals fit the visible range.
const RULER_MAX_LABELS: f64 = 10.0;

/// Ticks on round times for the visible `start..end` seconds, so labels name
/// the time under their tick exactly (`0:03`, `0:03.5`, `1:02:00`).
pub(crate) fn ruler_marks(start: f64, end: f64) -> Vec<RulerMark> {
    let span = end - start;
    if !start.is_finite() || !end.is_finite() || span <= 0.0 || start < 0.0 {
        return Vec::new();
    }
    let (step, divisions) = RULER_STEPS
        .iter()
        .copied()
        .find(|(step, _)| span / step <= RULER_MAX_LABELS)
        .unwrap_or_else(|| ((span / RULER_MAX_LABELS / 3600.0).ceil() * 3600.0, 6));
    let minor = step / f64::from(divisions);
    // A small tolerance keeps ticks that land on the edges despite rounding.
    let first = (start / minor - 1e-9).ceil() as i64;
    let last = (end / minor + 1e-9).floor() as i64;
    let decimals = if step < 0.01 {
        3
    } else if step < 0.1 {
        2
    } else if step < 1.0 {
        1
    } else {
        0
    };
    let hours = end >= 3600.0;
    (first..=last)
        .map(|index| {
            let time = index as f64 * minor;
            let major = index.rem_euclid(i64::from(divisions)) == 0;
            RulerMark {
                fraction: ((time - start) / span).clamp(0.0, 1.0),
                label: major.then(|| ruler_label(time, decimals, hours)),
            }
        })
        .collect()
}

fn ruler_label(seconds: f64, decimals: usize, hours: bool) -> String {
    let scale = 10_u64.pow(decimals as u32);
    let units = (seconds.max(0.0) * scale as f64).round() as u64;
    let whole = units / scale;
    let mut text = if hours {
        format!(
            "{}:{:02}:{:02}",
            whole / 3600,
            (whole / 60) % 60,
            whole % 60
        )
    } else {
        format!("{}:{:02}", whole / 60, whole % 60)
    };
    if decimals > 0 {
        text.push_str(&format!(".{:0width$}", units % scale, width = decimals));
    }
    text
}

type WavePixels = slint::SharedPixelBuffer<slint::Rgba8Pixel>;

/// Pixel coordinates remain fractional until coverage is computed. A column
/// represents the full min/max interval, including isolated single-frame hits.
#[derive(Clone, Copy)]
struct Column {
    high: f32,
    low: f32,
    rms: f32,
    color: [u8; 3],
    strength: f32,
}

impl Column {
    fn color_between(self, left: Self, right: Self) -> [u8; 3] {
        // Blend the mapped hues, never frequencies. Keep gated noise black and
        // never let a loud transient acquire the hue of a quiet neighbour.
        if self.color == SPECTRAL_PEAK_BASE {
            return self.color;
        }
        let weight = |p: Self| {
            if p.color == SPECTRAL_PEAK_BASE || p.strength <= 0.0 {
                return 0.0;
            }
            0.5 * p.strength.min(self.strength) / p.strength.max(self.strength)
        };
        let l = weight(left);
        let r = weight(right);
        std::array::from_fn(|i| {
            ((f32::from(self.color[i])
                + l * f32::from(left.color[i])
                + r * f32::from(right.color[i]))
                / (1.0 + l + r))
                .round() as u8
        })
    }

    /// Each column owns its own extrema. Joining adjacent *envelopes*
    /// would paint a halo halfway up either side of an isolated transient.
    /// Connect only actual sample points at sample-level zoom.
    fn bounds(self, left: Self, right: Self, samples: bool) -> (f32, f32) {
        if !samples || self.high != self.low {
            return (self.high, self.low);
        }
        let midpoint = |p: Self| {
            if p.high == p.low {
                (self.high + p.high) * 0.5
            } else {
                self.high
            }
        };
        let a = midpoint(left);
        let b = midpoint(right);
        (self.high.min(a).min(b), self.low.max(a).max(b))
    }
}

/// Tighten the edge ramp to a fraction of one physical pixel. A sample
/// exactly between two rows still has visible coverage on both.
fn edge_coverage(distance: f32) -> f32 {
    ((0.75 - distance) / 0.35).clamp(0.0, 1.0)
}

/// Precompute solid pixels once per column. Only fractional RMS boundaries
/// and anti-aliased outline pixels need the full blend.
struct Stroke {
    first: u32,
    last: u32,
    high: f32,
    low: f32,
    rms: f32,
    edge: slint::Rgba8Pixel,
    core: slint::Rgba8Pixel,
    delta: [f32; 3],
}

/// Rasterize the spectral/normal image and optional Studio coverage in one pass.
pub(crate) fn render_waveform_layers(
    data: &WaveformData,
    width: u32,
    height: u32,
    view: WaveView,
    studio: bool,
) -> (WavePixels, Option<WavePixels>) {
    let count = width as usize * height as usize;
    let background = if view.spectral {
        SPECTRAL_BACKGROUND
    } else {
        NORMAL_BACKGROUND
    };
    let mut image = WavePixels::new(width, height);
    let mut coverage = studio.then(|| WavePixels::new(width, height));
    if count == 0 {
        return (image, coverage);
    }
    let rgba = image.make_mut_slice();
    rgba.fill(slint::Rgba8Pixel::from(background));
    let mut mask = coverage.as_mut().map(WavePixels::make_mut_slice);
    if let Some(pixels) = &mut mask {
        pixels.fill(slint::Rgba8Pixel::new(255, 255, 255, 0));
    }
    let channels = data.peaks.len().max(1);
    let lane = height as f32 / channels as f32;
    let gain = 10.0_f32.powf(view.gain_db.clamp(-12.0, 36.0) / 20.0);
    let line = if view.spectral {
        [98, 111, 116, 255]
    } else {
        [55, 66, 72, 255]
    };
    // Limit the working set and write short scanlines instead of striding
    // vertically through two large images at the display's physical resolution.
    const TILE: usize = 64;
    let mut strokes = Vec::with_capacity(TILE);
    for (channel, peaks) in data.peaks.iter().enumerate() {
        let center = lane * (channel as f32 + 0.5);
        let amplitude = (lane * 0.44).max(1.0);
        let top = (channel as f32 * lane) as u32;
        let bottom = (((channel + 1) as f32 * lane) as u32)
            .saturating_sub(1)
            .min(height - 1);
        if peaks.is_empty() {
            continue;
        }
        let opacity = view.opacity.clamp(0.0, 1.0);
        let columns: Vec<_> = (0..width as usize)
            .map(|x| {
                let peak = &peaks[x * peaks.len() / width as usize];
                let color = if view.spectral {
                    let spectral =
                        spectral_color(peak.dominant_hz, peak.tonality, view.noise, view.variance);
                    spectral.map(|v| {
                        (f32::from(v) * opacity
                            + f32::from(SPECTRAL_PEAK_BASE[0]) * (1.0 - opacity))
                            .round() as u8
                    })
                } else {
                    [143, 174, 166]
                };
                let ordinate = |v: f32| {
                    (center - (v * gain).clamp(-1.0, 1.0) * amplitude)
                        .clamp(top as f32, bottom as f32)
                };
                Column {
                    high: ordinate(peak.max.max(peak.min)),
                    low: ordinate(peak.min.min(peak.max)),
                    rms: peak.rms * gain * amplitude,
                    color,
                    strength: peak.max.abs().max(peak.min.abs()) * gain,
                }
            })
            .collect();
        let mid = (center as u32).min(bottom);
        let start = mid as usize * width as usize;
        rgba[start..start + width as usize].fill(slint::Rgba8Pixel::from(line));
        if let Some(mask) = &mut mask {
            mask[start..start + width as usize].fill(slint::Rgba8Pixel::new(255, 255, 255, 45));
        }
        for (block, tile) in columns.chunks(TILE).enumerate() {
            strokes.clear();
            let mut first = height;
            let mut last = 0;
            for (i, &column) in tile.iter().enumerate() {
                let x = block * TILE + i;
                let left = columns[x.saturating_sub(1)];
                let right = columns[(x + 1).min(columns.len() - 1)];
                let samples = data.samples_per_pixel == 1;
                let (high, low) = column.bounds(left, right, samples);
                if column.strength < 0.00001 && (!samples || high == low) {
                    strokes.push(None);
                    continue;
                }
                // Keep the original spectral colour at the outline. Only the
                // darker RMS interior can mix hues with neighbouring columns.
                let interior = if view.spectral && !samples {
                    column.color_between(left, right)
                } else {
                    column.color
                };
                let delta = std::array::from_fn(|j| {
                    0.78 * f32::from(interior[j]) - f32::from(column.color[j])
                });
                let full = |j: usize| (f32::from(column.color[j]) + delta[j]).round() as u8;
                let stroke = Stroke {
                    first: (high.floor() as u32).max(top),
                    last: (low.ceil() as u32).min(bottom),
                    high,
                    low,
                    rms: column.rms,
                    edge: slint::Rgba8Pixel::new(
                        column.color[0],
                        column.color[1],
                        column.color[2],
                        255,
                    ),
                    core: slint::Rgba8Pixel::new(full(0), full(1), full(2), 255),
                    delta,
                };
                first = first.min(stroke.first);
                last = last.max(stroke.last);
                strokes.push(Some(stroke));
            }
            for y in first..=last {
                let offset = y as usize * width as usize + block * TILE;
                let pos = y as f32;
                let distance = (pos - center).abs();
                let base = if y == mid { line } else { background };
                for (i, stroke) in strokes.iter().enumerate() {
                    let Some(stroke) = stroke else { continue };
                    if y < stroke.first || y > stroke.last {
                        continue;
                    }
                    let index = offset + i;
                    let core = (stroke.rms - distance).clamp(0.0, 1.0);
                    if pos >= stroke.high && pos <= stroke.low && (core == 0.0 || core == 1.0) {
                        rgba[index] = if core == 0.0 {
                            stroke.edge
                        } else {
                            stroke.core
                        };
                        if let Some(mask) = &mut mask {
                            mask[index].a = 255;
                        }
                        continue;
                    }
                    let alpha = edge_coverage((stroke.high - pos).max(pos - stroke.low));
                    if alpha < 1.0 / 128.0 {
                        continue;
                    }
                    let mix = |j: usize| {
                        let edge = f32::from(tile[i].color[j]);
                        let ink = edge + core * stroke.delta[j];
                        (ink * alpha + f32::from(base[j]) * (1.0 - alpha)).round() as u8
                    };
                    rgba[index] = slint::Rgba8Pixel::new(mix(0), mix(1), mix(2), 255);
                    if let Some(mask) = &mut mask {
                        mask[index].a = mask[index].a.max((alpha * 255.0).round().max(1.0) as u8);
                    }
                }
            }
        }
    }
    (image, coverage)
}

#[cfg(test)]
pub(crate) fn render_waveform(
    data: &WaveformData,
    width: u32,
    height: u32,
    view: WaveView,
) -> Vec<u8> {
    render_waveform_layers(data, width, height, view, false)
        .0
        .as_bytes()
        .to_vec()
}

#[cfg(test)]
pub(crate) fn render_waveform_mask(
    data: &WaveformData,
    width: u32,
    height: u32,
    view: WaveView,
) -> Vec<u8> {
    render_waveform_layers(data, width, height, view, true)
        .1
        .unwrap()
        .as_bytes()
        .to_vec()
}

pub(crate) fn db_from_gain(gain: f32) -> f32 {
    if gain <= 0.001 {
        -60.0
    } else {
        (20.0 * gain.log10()).clamp(-60.0, 0.0)
    }
}
pub(crate) fn gain_from_db(db: f32) -> f32 {
    if db <= -60.0 {
        0.0
    } else {
        10.0_f32.powf(db.clamp(-60.0, 0.0) / 20.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animated_zoom_preserves_the_pointer_and_retargets_from_the_visible_frame() {
        let full = WaveView::default();
        let mut target = full;
        target.zoom_at_anchor(16.0, 3.25, 0.325, 10.0);
        let mut last = full;
        for i in 1..=10 {
            let frame = full.towards(target, f64::from(i) / 10.0);
            let (a, b) = frame.range(10.0);
            assert!(frame.zoom > last.zoom && a >= 0.0 && b <= 10.0);
            assert!((a + (b - a) * 0.325 - 3.25).abs() < 1e-8);
            last = frame;
        }
        assert_eq!(last.range(10.0), target.range(10.0));
        let visible = full.towards(target, 0.37);
        let mut reverse = visible;
        reverse.zoom_at_anchor(0.125, 0.0, 0.0, 10.0);
        assert_eq!(
            visible.towards(reverse, 0.0).range(10.0),
            visible.range(10.0)
        );
        let mid = visible.towards(reverse, 0.5);
        assert!(mid.zoom < visible.zoom && mid.zoom > reverse.zoom);
        assert_eq!(visible.towards(full, 1.0).range(10.0), (0.0, 10.0));
    }

    #[test]
    fn ruler_marks_use_round_times_and_label_major_ticks() {
        let labels = |start: f64, end: f64| {
            ruler_marks(start, end)
                .into_iter()
                .filter_map(|mark| mark.label)
                .collect::<Vec<_>>()
        };
        // 30.21 s: 5 s labels, never the odd 3.021 s steps of an even split.
        assert_eq!(
            labels(0.0, 30.21),
            ["0:00", "0:05", "0:10", "0:15", "0:20", "0:25", "0:30"]
        );
        // Zoomed into 5.2..5.9 s: tenths.
        assert_eq!(
            labels(5.2, 5.9),
            [
                "0:05.2", "0:05.3", "0:05.4", "0:05.5", "0:05.6", "0:05.7", "0:05.8", "0:05.9"
            ]
        );
        assert_eq!(
            labels(0.0, 0.004),
            ["0:00.000", "0:00.001", "0:00.002", "0:00.003", "0:00.004"]
        );
        assert_eq!(
            labels(3540.0, 3720.0),
            [
                "0:59:00", "0:59:30", "1:00:00", "1:00:30", "1:01:00", "1:01:30", "1:02:00"
            ]
        );
        // Every mark lies inside the range, in order, with minor ticks between labels.
        let marks = ruler_marks(12.5, 62.5);
        assert!(
            marks
                .windows(2)
                .all(|pair| pair[0].fraction < pair[1].fraction)
        );
        assert!(
            marks
                .iter()
                .all(|mark| (0.0..=1.0).contains(&mark.fraction))
        );
        assert!(marks.iter().filter(|mark| mark.label.is_none()).count() > marks.len() / 2);
        let first = marks.iter().find(|mark| mark.label.is_some()).unwrap();
        assert_eq!(first.label.as_deref(), Some("0:15"));
        assert!((first.fraction - 0.05).abs() < 1e-9);
        // Empty or invalid ranges draw nothing.
        assert!(ruler_marks(5.0, 5.0).is_empty());
        assert!(ruler_marks(0.0, f64::INFINITY).is_empty());
    }

    #[test]
    fn mouse_zoom_keeps_source_anchor_when_zooming_in_and_out() {
        let duration = 137.5;
        for fraction in [0.1, 0.27, 0.5, 0.85] {
            let mut view = WaveView {
                zoom: 4.0,
                scroll: 0.43,
                ..Default::default()
            };
            let initial = view.range(duration);
            let anchor = initial.0 + (initial.1 - initial.0) * fraction;
            for factor in [2.0, 0.25, 2.0] {
                view.zoom_at_anchor(factor, anchor, fraction, duration);
                let (start, end) = view.range(duration);
                let actual_anchor = start + (end - start) * fraction;
                assert!((actual_anchor - anchor).abs() < 1e-10);
            }
            assert!((view.scroll - 0.43).abs() < 1e-10);
            assert_eq!(view.zoom, 4.0);
        }
    }

    #[test]
    fn mouse_zoom_anchors_to_displayed_range_while_prior_render_is_pending() {
        let duration = 100.0;
        let displayed = (0.0, 100.0);
        let source_at = |fraction| displayed.0 + (displayed.1 - displayed.0) * fraction;
        let mut pending = WaveView::default();
        pending.zoom_at_anchor(2.0, source_at(0.25), 0.25, duration);
        assert_eq!(pending.range(duration), (12.5, 62.5));

        // The first render is still pending, so moving the pointer to 75%
        // refers to 75 seconds in the displayed range, not 50 in the pending one.
        pending.zoom_at_anchor(2.0, source_at(0.75), 0.75, duration);
        assert_eq!(pending.zoom, 4.0);
        assert_eq!(pending.range(duration), (56.25, 81.25));
        let (start, end) = pending.range(duration);
        assert_eq!(start + (end - start) * 0.75, 75.0);

        // Reversing a wheel step also accumulates zoom while anchoring to what
        // remains visible, even when the pointer has moved to the other side.
        let mut pending = WaveView {
            zoom: 4.0,
            scroll: 0.5,
            ..Default::default()
        };
        let displayed = pending.range(duration);
        let source_at = |fraction| displayed.0 + (displayed.1 - displayed.0) * fraction;
        pending.zoom_at_anchor(2.0, source_at(0.25), 0.25, duration);
        assert_eq!(pending.range(duration), (40.625, 53.125));
        pending.zoom_at_anchor(0.5, source_at(0.75), 0.75, duration);
        assert_eq!(pending.zoom, 4.0);
        assert_eq!(pending.range(duration), displayed);
    }

    #[test]
    fn mouse_zoom_clamps_edges_and_restores_full_source() {
        for (fraction, scroll) in [(-20.0, 0.0), (0.0, 0.0), (1.0, 1.0), (20.0, 1.0)] {
            let mut view = WaveView::default();
            let anchor = if scroll == 0.0 { -20.0 } else { 120.0 };
            view.zoom_at_anchor(f64::MAX, anchor, fraction, 100.0);
            assert_eq!(view.zoom, 128.0);
            assert_eq!(view.scroll, scroll);
            let (start, end) = view.range(100.0);
            assert!(start >= 0.0 && end <= 100.0);
            view.zoom_at_anchor(1.0 / 4096.0, anchor, fraction, 100.0);
            assert_eq!(view.zoom, 1.0);
            assert_eq!(view.scroll, 0.0);
            assert_eq!(view.range(100.0), (0.0, 100.0));
        }

        let mut right = WaveView {
            zoom: 8.0,
            scroll: 1.0,
            ..Default::default()
        };
        right.zoom_at_anchor(0.5, 87.5, 0.0, 100.0);
        assert_eq!(right.range(100.0), (75.0, 100.0));
        assert_eq!(right.scroll, 1.0);
        let mut left = WaveView {
            zoom: 8.0,
            scroll: 0.0,
            ..Default::default()
        };
        left.zoom_at_anchor(0.5, 12.5, 1.0, 100.0);
        assert_eq!(left.range(100.0), (0.0, 25.0));
        assert_eq!(left.scroll, 0.0);
    }

    #[test]
    fn mouse_zoom_ignores_invalid_parameters() {
        let initial = WaveView {
            zoom: 8.0,
            scroll: 0.4,
            ..Default::default()
        };
        for (factor, anchor, fraction, duration) in [
            (0.0, 50.0, 0.5, 100.0),
            (-1.0, 50.0, 0.5, 100.0),
            (f64::NAN, 50.0, 0.5, 100.0),
            (f64::INFINITY, 50.0, 0.5, 100.0),
            (f64::NEG_INFINITY, 50.0, 0.5, 100.0),
            (2.0, f64::NAN, 0.5, 100.0),
            (2.0, f64::INFINITY, 0.5, 100.0),
            (2.0, f64::NEG_INFINITY, 0.5, 100.0),
            (2.0, 50.0, f64::NAN, 100.0),
            (2.0, 50.0, f64::INFINITY, 100.0),
            (2.0, 50.0, f64::NEG_INFINITY, 100.0),
            (2.0, 50.0, 0.5, 0.0),
            (2.0, 50.0, 0.5, -100.0),
            (2.0, 50.0, 0.5, f64::NAN),
            (2.0, 50.0, 0.5, f64::INFINITY),
            (2.0, 50.0, 0.5, f64::NEG_INFINITY),
        ] {
            let mut view = initial;
            view.zoom_at_anchor(factor, anchor, fraction, duration);
            assert_eq!(view.zoom, initial.zoom);
            assert_eq!(view.scroll, initial.scroll);
            assert_eq!(view.range(100.0), initial.range(100.0));
        }
    }

    #[test]
    fn zoom_and_pan_stay_within_source_and_gain_db_roundtrips() {
        let mut view = WaveView::default();
        view.zoom_at(8.0, 98.0, 100.0);
        let (start, end) = view.range(100.0);
        assert!(start >= 0.0 && end <= 100.0 && end == 100.0);
        view.zoom_at(1.0 / 128.0, 98.0, 100.0);
        assert_eq!(view.range(100.0), (0.0, 100.0));
        assert!((gain_from_db(-12.1) - 0.2483).abs() < 0.0001);
        assert!((db_from_gain(0.5) + 6.0206).abs() < 0.001);
        assert_eq!(gain_from_db(-60.0), 0.0);
    }
    #[test]
    fn noise_stays_black_through_opacity_and_display_gain_on_visible_background() {
        use audiolib_audio::WaveformPeak;
        let data = WaveformData {
            sample_rate: 48000,
            channels: 1,
            frames: 100,
            samples_per_pixel: 100,
            peaks: vec![vec![WaveformPeak {
                min: -0.5,
                max: 0.5,
                rms: 0.0,
                dominant_hz: 619.0,
                tonality: 0.003,
                ..Default::default()
            }]],
        };
        for opacity in [0.0, 0.5, 0.85, 1.0] {
            for gain_db in [-6.0, 0.0, 6.0] {
                let pixels = render_waveform(
                    &data,
                    1,
                    20,
                    WaveView {
                        opacity,
                        gain_db,
                        ..Default::default()
                    },
                );
                assert_eq!(&pixels[10 * 4..11 * 4], &[14, 14, 14, 255]);
                assert_eq!(&pixels[0..4], &SPECTRAL_BACKGROUND);
            }
        }
        let normal = render_waveform(
            &data,
            1,
            20,
            WaveView {
                spectral: false,
                ..Default::default()
            },
        );
        assert_eq!(&normal[0..4], &NORMAL_BACKGROUND);
        assert_eq!(&normal[10 * 4..11 * 4], &[143, 174, 166, 255]);
    }

    #[test]
    fn waveform_subpixel_edges_keep_transients_and_gate_colour_at_silence() {
        use audiolib_audio::WaveformPeak;
        let lane = (0..960)
            .map(|x| {
                let t = x as f32 / 960.;
                let strength = match x {
                    0..=14 | 945.. => 0.0,
                    250 => 1.0,
                    _ => (0.08 + 0.67 * (t * 13.0).sin().abs()) * (0.96 + 0.04 * (t * 732.).sin()),
                };
                WaveformPeak {
                    min: -strength * 0.85,
                    max: strength,
                    rms: strength * 0.6,
                    dominant_hz: 32.0 * 2.0_f32.powf(t * 8.0),
                    tonality: if (440..470).contains(&x) { 0.0 } else { 0.91 },
                    ..Default::default()
                }
            })
            .collect::<Vec<_>>();
        let data = WaveformData {
            sample_rate: 48_000,
            channels: 1,
            frames: 9600,
            samples_per_pixel: 10,
            peaks: vec![lane],
        };
        let (pixels, mask) = render_waveform_layers(&data, 960, 140, WaveView::default(), true);
        let mask = mask.unwrap();
        let coverage = |x: usize, y: usize| mask.as_slice()[y * 960 + x].a;
        assert_eq!(coverage(250, 8), 255, "transient tip must stay sharp");
        for x in [249, 251] {
            assert_eq!(coverage(x, 40), 0, "a steep peak bled into its neighbour");
            assert_eq!(coverage(x, 100), 0, "negative peak bled into its neighbour");
        }
        assert_eq!(coverage(10, 68), 0);
        assert_eq!(coverage(200, 70), 255);
        let mut fractional = false;
        for x in 0..960 {
            for rows in [0..70, 71..140] {
                let partial = rows.filter(|&y| (1..255).contains(&coverage(x, y))).count();
                assert!(partial <= 1, "soft fringe in column {x}");
                fractional |= partial == 1;
            }
        }
        assert!(
            fractional,
            "subpixel edges should not be rounded off entirely"
        );
        let noise = pixels.as_slice()[70 * 960 + 440];
        assert_eq!((noise.r, noise.g, noise.b), (11, 11, 11));
        if let Some(dir) = std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR") {
            image::save_buffer(
                std::path::Path::new(&dir).join("waveform-antialias.png"),
                pixels.as_bytes(),
                960,
                140,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }

    #[test]
    fn waveform_sample_trace_is_connected_at_a_zero_crossing() {
        let data = WaveformData {
            sample_rate: 48_000,
            channels: 1,
            frames: 3,
            samples_per_pixel: 1,
            peaks: vec![
                [0.9, 0.0, -0.9]
                    .into_iter()
                    .map(|value| audiolib_audio::WaveformPeak {
                        min: value,
                        max: value,
                        ..Default::default()
                    })
                    .collect(),
            ],
        };
        let (_, mask) = render_waveform_layers(&data, 3, 100, WaveView::default(), true);
        let mask = mask.unwrap();
        for row in mask.as_slice().chunks_exact(3).take(90).skip(11) {
            assert!(row.iter().any(|pixel| pixel.a >= 128), "disconnected trace");
        }
    }

    #[test]
    fn progress_mask_preserves_channel_geometry_gain_and_transparent_background() {
        use audiolib_audio::WaveformPeak;

        let data = WaveformData {
            sample_rate: 48_000,
            channels: 2,
            frames: 128,
            samples_per_pixel: 16,
            peaks: vec![
                vec![WaveformPeak {
                    min: -0.6,
                    max: 0.8,
                    ..Default::default()
                }],
                vec![WaveformPeak {
                    min: -0.2,
                    max: 0.3,
                    ..Default::default()
                }],
            ],
        };
        for gain_db in [-6.0, 0.0, 6.0] {
            let view = WaveView {
                gain_db,
                ..Default::default()
            };
            let normal = render_waveform(
                &data,
                8,
                40,
                WaveView {
                    spectral: false,
                    ..view
                },
            );
            let mask = render_waveform_mask(&data, 8, 40, view);
            assert_eq!(mask.len(), normal.len());
            for (original, masked) in normal.chunks_exact(4).zip(mask.chunks_exact(4)) {
                assert_eq!(masked[..3], [255; 3]);
                assert_eq!(masked[3] == 0, original == NORMAL_BACKGROUND);
            }
            assert!(
                mask[..20 * 8 * 4]
                    .chunks_exact(4)
                    .any(|pixel| pixel[3] == 255)
            );
            assert!(
                mask[20 * 8 * 4..]
                    .chunks_exact(4)
                    .any(|pixel| pixel[3] == 255)
            );
        }
        assert!(render_waveform_mask(&data, 0, 40, WaveView::default()).is_empty());
    }
}
