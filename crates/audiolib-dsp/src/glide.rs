// crates/audiolib-dsp/src/glide.rs
//! Track-insert automation at the compensated input clock. Older single
//! pitch glides keep their binary encoding and host control ID.
use super::{Point, Settings, Shape, curve};
use anyhow::{Context, Result, ensure};

#[derive(Clone, Debug)]
struct Lane {
    index: usize,
    initial: f64,
    points: Vec<Point>,
    logarithmic: bool,
}
/// Original keyframes and smoother seeds, independent of the last host event.
#[derive(Clone, Debug)]
pub struct Glide {
    rate: u32,
    lanes: Vec<Lane>,
}
impl Glide {
    /// Track automation in engineering units. Rebuilds are rendered offline.
    pub fn from_settings(s: &Settings, rate: u32) -> Option<Self> {
        if s.automation.is_empty() || s.has_switches() {
            return None;
        }
        Some(Self {
            rate,
            lanes: s
                .automation
                .iter()
                .map(|(i, points)| Lane {
                    index: *i,
                    initial: s.values[*i],
                    points: points.clone(),
                    logarithmic: s.specs[*i].policy() == "log",
                })
                .collect(),
        })
    }

    fn frame(&self, frame: u64, rate: u32) -> u64 {
        if rate == self.rate {
            frame
        } else {
            (frame as f64 * self.rate as f64 / rate as f64).round() as u64
        }
    }
    /// First lane value for inspection and legacy pitch callers.
    pub fn value(&self, frame: u64, rate: u32) -> f64 {
        let p = &self.lanes[0];
        curve(&p.points, self.frame(frame, rate), p.initial, p.logarithmic)
    }
    /// Restore each smoothing seed before processing a new timeline.
    pub fn seed(&self, s: &mut Settings) {
        for p in &self.lanes {
            s.values[p.index] = p.initial;
        }
    }
    pub(super) fn update(
        &self,
        frame: u64,
        rate: u32,
        env_delay: usize,
        s: &mut Settings,
        control: &mut [f64],
    ) {
        for lane in &self.lanes {
            let i = lane.index;
            let direct = env_delay > 0 && i >= 5;
            let t = if direct {
                frame.saturating_sub(env_delay as u64)
            } else {
                frame
            };
            let v = curve(
                &lane.points,
                self.frame(t, rate),
                lane.initial,
                lane.logarithmic,
            );
            if s.specs[i].valid(v, rate) {
                s.values[i] = v;
                if direct {
                    control[i] = v;
                }
            }
        }
    }

    /// Encode stable parameter IDs, exact values and strictly ordered points.
    pub fn encode(&self, s: &Settings) -> Result<Vec<u8>> {
        let legacy = s.kind == "pitch_shift"
            && self.lanes.len() == 1
            && s.specs[self.lanes[0].index].name == "semitones";
        let bank = s.state();
        let mut bytes = if legacy { b"ALG1" } else { b"ALG2" }.to_vec();
        bytes.extend((bank.len() as u32).to_le_bytes());
        bytes.extend(bank);
        bytes.extend(self.rate.to_le_bytes());
        for lane in &self.lanes {
            ensure!(
                lane.points.len() <= 3800,
                "at most 3800 embedded keyframes per lane"
            );
            if !legacy {
                bytes.extend(s.specs[lane.index].id.to_le_bytes());
                bytes.extend((lane.points.len() as u16).to_le_bytes());
            }
            bytes.extend(lane.initial.to_le_bytes());
            for p in &lane.points {
                bytes.extend(p.frame.to_le_bytes());
                bytes.extend(p.value.to_le_bytes());
                bytes.push(match p.shape {
                    Shape::Linear => 0,
                    Shape::Step => 1,
                    Shape::Smooth => 2,
                });
            }
            ensure!(
                bytes.len() <= 65536,
                "embedded track automation exceeds 64 KiB; simplify points"
            );
        }
        Ok(bytes)
    }

    /// Accept unwrapped legacy chunks and reject malformed or structural lanes.
    pub fn restore(s: &mut Settings, bytes: &[u8]) -> Result<Option<Self>> {
        let legacy = bytes.starts_with(b"ALG1");
        if !legacy && !bytes.starts_with(b"ALG2") {
            s.load_state(bytes)?;
            return Ok(None);
        }
        ensure!(
            (20..=65536).contains(&bytes.len()),
            "invalid automation header"
        );
        let n = u32::from_le_bytes(bytes[4..8].try_into()?) as usize;
        ensure!(n <= bytes.len() - 20, "invalid parameter bank size");
        s.load_state(&bytes[8..8 + n])?;
        let mut data = &bytes[8 + n..];
        let rate = u32::from_le_bytes(data[..4].try_into()?);
        ensure!((8000..=384000).contains(&rate), "invalid project rate");
        data = &data[4..];
        let mut lanes = Vec::<Lane>::new();
        while !data.is_empty() {
            ensure!(data.len() >= if legacy { 8 } else { 14 }, "short lane");
            let (index, count) = if legacy {
                ensure!((data.len() - 8).is_multiple_of(17), "short pitch curve");
                (
                    s.index("semitones").context("expected a pitch state")?,
                    (data.len() - 8) / 17,
                )
            } else {
                let id = u32::from_le_bytes(data[..4].try_into()?);
                let count = u16::from_le_bytes(data[4..6].try_into()?) as usize;
                data = &data[6..];
                (
                    s.specs
                        .iter()
                        .position(|p| p.id == id)
                        .context("unknown lane ID")?,
                    count,
                )
            };
            let initial = f64::from_le_bytes(data[..8].try_into()?);
            data = &data[8..];
            let spec = &s.specs[index];
            ensure!(
                !spec.structural
                    && !matches!(spec.name.as_str(), "glide_source" | "automation_source")
                    && !lanes.iter().any(|l| l.index == index)
                    && spec.valid(initial, rate)
                    && (1..=3800).contains(&count)
                    && data.len() >= count * 17,
                "invalid automation lane"
            );
            let mut points = Vec::<Point>::with_capacity(count);
            for record in data[..count * 17].chunks_exact(17) {
                let frame = u64::from_le_bytes(record[..8].try_into()?);
                let value = f64::from_le_bytes(record[8..16].try_into()?);
                let shape = match record[16] {
                    0 => Shape::Linear,
                    1 => Shape::Step,
                    2 => Shape::Smooth,
                    _ => anyhow::bail!("invalid shape"),
                };
                ensure!(
                    spec.valid(value, rate)
                        && (spec.choices.is_empty() || matches!(shape, Shape::Step))
                        && points.last().is_none_or(|p| p.frame < frame),
                    "invalid automation point"
                );
                points.push(Point {
                    frame,
                    value,
                    shape,
                });
            }
            data = &data[count * 17..];
            lanes.push(Lane {
                index,
                initial,
                points,
                logarithmic: spec.policy() == "log",
            });
        }
        ensure!(!lanes.is_empty(), "empty automation state");
        Ok(Some(Self { rate, lanes }))
    }
}
