// crates/audiolib-dsp/src/glide.rs
//! Sample-clock pitch automation for exported track inserts. A host envelope
//! can be sampled only once or twice per block, even during an offline bounce.
use super::{Point, Settings, Shape, curve};
use anyhow::{Result, ensure};

/// The original curve and the frame rate of its project.
#[derive(Clone, Debug)]
pub struct Glide {
    rate: u32,
    initial: f64,
    points: Vec<Point>,
}

impl Glide {
    /// Preserve the recipe's keyframes without baking the pitch audio.
    pub fn from_settings(s: &Settings, rate: u32) -> Option<Self> {
        let i = s.index("semitones")?;
        let (_, points) = s.automation.iter().find(|(k, _)| *k == i)?;
        Some(Self {
            rate,
            initial: s.values[i],
            points: points.clone(),
        })
    }

    /// Initial smoother seed, independent of the last host automation event.
    pub fn initial(&self) -> f64 {
        self.initial
    }

    /// Evaluate in the source timebase, including when previewing at another rate.
    pub fn value(&self, frame: u64, rate: u32) -> f64 {
        let frame = if rate == self.rate {
            frame
        } else {
            (frame as f64 * self.rate as f64 / rate as f64).round() as u64
        };
        curve(&self.points, frame, self.initial, false)
    }

    /// Binary wrapper around the stable ALD1 parameter bank. Store exact
    /// floats, not display-rounded values or host-normalized parameters.
    pub fn encode(&self, s: &Settings) -> Result<Vec<u8>> {
        let bank = s.state();
        ensure!(
            s.kind == "pitch_shift" && (1..=3800).contains(&self.points.len()),
            "pitch glide needs 1..3800 points"
        );
        let mut bytes = b"ALG1".to_vec();
        bytes.extend((bank.len() as u32).to_le_bytes());
        bytes.extend(bank);
        bytes.extend(self.rate.to_le_bytes());
        bytes.extend(self.initial.to_le_bytes());
        for p in &self.points {
            bytes.extend(p.frame.to_le_bytes());
            bytes.extend(p.value.to_le_bytes());
            bytes.push(match p.shape {
                Shape::Linear => 0,
                Shape::Step => 1,
                Shape::Smooth => 2,
            });
        }
        ensure!(bytes.len() <= 65536, "glide state too large");
        Ok(bytes)
    }

    /// Accept existing ALD1 sessions without opting them into recipe playback.
    pub fn restore(s: &mut Settings, bytes: &[u8]) -> Result<Option<Self>> {
        if !bytes.starts_with(b"ALG1") {
            s.load_state(bytes)?;
            return Ok(None);
        }
        ensure!(
            s.kind == "pitch_shift" && (20..=65536).contains(&bytes.len()),
            "invalid glide header"
        );
        let n = u32::from_le_bytes(bytes[4..8].try_into()?) as usize;
        ensure!(n <= bytes.len() - 20, "invalid pitch state size");
        s.load_state(&bytes[8..8 + n])?;
        let data = &bytes[8 + n..];
        let rate = u32::from_le_bytes(data[..4].try_into()?);
        let initial = f64::from_le_bytes(data[4..12].try_into()?);
        let spec = &s.specs[s.index("semitones").unwrap()];
        let body = &data[12..];
        ensure!(
            (8000..=384000).contains(&rate)
                && spec.valid(initial, rate)
                && body.len().is_multiple_of(17)
                && (1..=3800).contains(&(body.len() / 17)),
            "invalid pitch curve"
        );
        let mut points = Vec::<Point>::with_capacity(body.len() / 17);
        for record in body.chunks_exact(17) {
            let frame = u64::from_le_bytes(record[..8].try_into()?);
            let value = f64::from_le_bytes(record[8..16].try_into()?);
            let shape = match record[16] {
                0 => Shape::Linear,
                1 => Shape::Step,
                2 => Shape::Smooth,
                _ => anyhow::bail!("invalid glide shape"),
            };
            ensure!(
                spec.valid(value, rate) && points.last().is_none_or(|p| p.frame < frame),
                "invalid glide point"
            );
            points.push(Point {
                frame,
                value,
                shape,
            });
        }
        Ok(Some(Self {
            rate,
            initial,
            points,
        }))
    }
}
