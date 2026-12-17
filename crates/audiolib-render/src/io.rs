// crates/audiolib-render/src/io.rs
//! Bounded PCM conversion, source range checks and metered file output.
use super::*;
use audiolib_audio::{PcmReader64, render_header};
use measure::Meter;
use sha2::{Digest, Sha256};
use std::io::{BufWriter, Write};

pub enum Reader {
    File(Box<PcmReader64>),
    Synth(std::sync::Arc<[Frame]>),
}
impl Reader {
    pub fn verify(&self) -> Result<()> {
        if let Self::File(file) = self {
            file.verify()?;
        }
        Ok(())
    }
    pub fn read_at(&mut self, start: u64, buf: &mut [Frame]) -> Result<()> {
        match self {
            Self::File(file) => file.read_at(start, buf)?,
            Self::Synth(pcm) => {
                let start = usize::try_from(start)?;
                let window = pcm
                    .get(start..)
                    .and_then(|s| s.get(..buf.len()))
                    .context("invalid synth interval")?;
                buf.copy_from_slice(window);
            }
        }
        Ok(())
    }
}
pub struct Source {
    pub input: Reader,
    pub start: u64,
    pub offset: u64,
    pub frames: usize,
    pub rate: u32,
    pub channels: u16,
}
impl Source {
    pub fn open(media: &Media, provider: &mut Session<'_>) -> Result<Self> {
        media.validate()?;
        if let Some(raw) = media.path.as_ref().and_then(|p| provider.generated.get(p)) {
            return Ok(Self {
                input: Reader::Synth(raw.data.clone()),
                rate: raw.rate,
                channels: raw.channels,
                frames: raw.data.len(),
                offset: 0,
                start: 0,
            });
        }
        let path = provider.files.resolve(media)?;
        let (input, offset) = match PcmReader64::open(&path) {
            Ok(r) => (r, media.start_frame),
            Err(_) => (PcmReader64::open(&provider.files.decode(&path, media)?)?, 0),
        };
        let m = input.metadata();
        let rate = m.sample_rate;
        let channels = m.channels;
        let end = m
            .frames
            .checked_add(media.start_frame - offset)
            .context("frame overflow")?;
        let end = media.end_frame.unwrap_or(end);
        ensure!(
            end > media.start_frame && end - media.start_frame <= m.frames.saturating_sub(offset),
            "source selection out of bounds"
        );
        let frames = usize::try_from(end - media.start_frame)?;
        Ok(Self {
            input: Reader::File(Box::new(input)),
            start: media.start_frame,
            offset,
            frames,
            rate,
            channels,
        })
    }
    pub fn read(&mut self, check: &Check) -> Result<Vec<Frame>> {
        ensure!(
            self.frames <= MAX,
            "selection exceeds in-memory edit limit, use an interval"
        );
        let mut a = vec![[0.; 2]; self.frames];
        for (i, b) in a.chunks_mut(32768).enumerate() {
            check()?;
            self.input.read_at(self.offset + (i * 32768) as u64, b)?;
        }
        Ok(a)
    }
}
pub fn safe(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty()
            && name.len() < 185
            && !name.starts_with('.')
            && !name.ends_with([' ', '.'])
            && !name.contains(['/', char::from(92), ':', '*', '?', '"', '<', '>', '|'])
            && !name.chars().any(char::is_control),
        "invalid output name"
    );
    Ok(())
}
pub fn ftype(format: &str) -> Result<(u16, bool)> {
    Ok(match format {
        "float32" => (32, true),
        "float64" => (64, true),
        "pcm16" => (16, false),
        "pcm24" => (24, false),
        "pcm32" => (32, false),
        _ => bail!("invalid output format"),
    })
}
pub struct Writer {
    file: BufWriter<fs::File>,
    meter: Meter,
    hash: Sha256,
    frames: u64,
    written: u64,
    ch: usize,
    bits: u16,
    float: bool,
    random: u64,
    peak: f64,
    over: u64,
    rate: u32,
    sum: f64,
}
impl Writer {
    pub fn new(path: &Path, rate: u32, ch: u16, len: usize, format: &str) -> Result<Self> {
        let (bits, float) = ftype(format)?;
        let mut file = BufWriter::with_capacity(262144, fs::File::create_new(path)?);
        file.write_all(&render_header(len as u64, rate, ch, bits, float)?)?;
        Ok(Self {
            file,
            meter: Meter::new(rate, ch, len as u64),
            hash: Sha256::new(),
            frames: len as u64,
            written: 0,
            ch: ch as usize,
            bits,
            float,
            random: 3199,
            peak: 0.,
            over: 0,
            rate,
            sum: 0.,
        })
    }
    fn rand(&mut self) -> f64 {
        self.random = self
            .random
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1);
        (self.random >> 32) as f64 / 4294967296.
    }
    pub fn push(&mut self, x: Frame) -> Result<()> {
        let mut frame = x;
        if self.ch == 1 {
            frame[0] = (x[0] + x[1]) * 0.5;
        }
        let mut bytes = [0; 16];
        let width = (self.bits / 8) as usize;
        for (v, b) in frame[..self.ch]
            .iter_mut()
            .zip(bytes.chunks_exact_mut(width))
        {
            ensure!(v.is_finite(), "nonfinite output");
            if self.float {
                if self.bits == 64 {
                    b.copy_from_slice(&v.to_le_bytes())
                } else {
                    let t = *v as f32;
                    ensure!(t.is_finite(), "float32 overflow");
                    b.copy_from_slice(&t.to_le_bytes());
                    *v = f64::from(t);
                }
            } else {
                let scale = 2f64.powi(self.bits as i32 - 1);
                ensure!(
                    *v >= -1. && *v < 1.,
                    "PCM_CLIPPING: explicit attenuation required"
                );
                let y = *v * scale;
                let noise = if y.fract() == 0. {
                    0.
                } else {
                    self.rand() - self.rand()
                };
                let t = (y + noise).round().clamp(-scale, scale - 1.) as i32;
                b.copy_from_slice(&t.to_le_bytes()[..width]);
                *v = t as f64 / scale;
            }
            self.peak = self.peak.max(v.abs());
            self.over += u64::from(v.abs() > 1.);
            self.sum += *v * *v;
        }
        self.written += 1;
        let b = &bytes[..self.ch * width];
        self.file.write_all(b)?;
        self.hash.update(b);
        self.meter.push(&frame[..self.ch]);
        Ok(())
    }
    pub fn finish(mut self, path: &Path) -> Result<Value> {
        ensure!(
            self.frames == self.written && self.written > 0,
            "frame count mismatch"
        );
        if self.written * self.ch as u64 * (self.bits as u64 / 8) % 2 == 1 {
            self.file.write_all(&[0])?;
        }
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        drop(self.file);
        let m = audiolib_audio::probe(path)?;
        ensure!(
            m.frames == self.frames
                && m.channels as usize == self.ch
                && m.sample_rate == self.rate
                && m.bit_depth == self.bits,
            "output verification failed"
        );
        let measured = self.meter.finish();
        Ok(
            json!({"frames":self.frames,"channels":self.ch,"sample_rate":self.rate,"encoding":m.encoding,"bit_depth":self.bits,"pcm_sha256":format!("{:x}",self.hash.finalize()),"peak":self.peak,"rms":(self.sum/(self.frames as f64*self.ch as f64)).sqrt(),"samples_over_full_scale":self.over,"headroom_warning":self.over>0||measured.true_peak_dbtp.is_some_and(|p|p>0.),"measurements":measured}),
        )
    }
}
/// Finalize a fixed-ceiling Maximizer using the same meter as analyze.
/// A sample-rate conversion, zero-padded cut or quantization can expose a
/// new peak. Stage only that case in f64, then dither *once* and verify.
pub fn final_output(
    path: &Path,
    fmt: &str,
    last: Option<&Settings>,
    check: &Check,
    render: impl FnOnce(&Path, &str) -> Result<(Value, Option<[f64; 2]>)>,
) -> Result<Value> {
    let Some(ceiling) = last.and_then(Settings::file_ceiling) else {
        let (mut report, levels) = render(path, fmt)?;
        if let Some([primary, safety]) = levels
            && last.is_some_and(|s| s.get("bypass") == 0.)
        {
            report["maximizer"] = json!({"peak_reduction_db":primary,"guard_reduction_db":safety,"ceiling_dbtp":null});
        }
        return Ok(report);
    };
    let stage = tempfile::tempdir_in(path.parent().context("missing stage")?)?;
    let raw = stage.path().join("prequantization.wav");
    let (pre, levels) = render(&raw, "float64")?;
    let (bits, float) = ftype(fmt)?;
    let limit = gain(ceiling);
    // Reserve the quantization error multiplied by the reconstruction filter
    // L1 norm, including the TPDF noise and rounding for integer destinations.
    let margin = match (float, bits) {
        (true, 64) => limit * 1e-12,
        (true, _) => limit * 4e-7,
        _ => 5. / 2f64.powi(bits as i32 - 1),
    };
    let peak = pre["measurements"]["true_peak_dbtp"]
        .as_f64()
        .map_or(0., gain);
    let trim = if peak > limit - margin {
        (limit - margin) / peak
    } else {
        1.
    };
    let mut input = PcmReader64::open(&raw)?;
    let m = input.metadata();
    let frames = usize::try_from(m.frames)?;
    let mut w = Writer::new(path, m.sample_rate, m.channels, frames, fmt)?;
    let mut block = vec![[0.; 2]; 8192];
    for start in (0..frames).step_by(block.len()) {
        check()?;
        let count = block.len().min(frames - start);
        input.read_at(start as u64, &mut block[..count])?;
        for x in &block[..count] {
            w.push(x.map(|s| s * trim))?;
        }
    }
    let mut result = w.finish(path)?;
    ensure!(
        result["measurements"]["true_peak_dbtp"]
            .as_f64()
            .is_none_or(|v| v <= ceiling),
        "True peak above requested ceiling after encoding"
    );
    let [primary, safety] = levels.context("missing Maximizer report")?;
    result["maximizer"] = json!({"peak_reduction_db":primary,"guard_reduction_db":safety,"file_trim_db":20.*trim.log10(),"ceiling_dbtp":ceiling});
    Ok(result)
}
pub fn write(
    path: &Path,
    a: &[Frame],
    rate: u32,
    ch: u16,
    fmt: &str,
    check: &Check,
) -> Result<Value> {
    let mut w = Writer::new(path, rate, ch, a.len(), fmt)?;
    for block in a.chunks(8192) {
        check()?;
        for x in block {
            w.push(*x)?;
        }
    }
    w.finish(path)
}
/// Deduplicate by actual selected PCM and format, not installation paths.
pub fn media(dir: &Path, a: &[Frame], rate: u32, ch: u16, check: &Check) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(rate.to_le_bytes());
    hash.update(ch.to_le_bytes());
    for b in a.chunks(8192) {
        check()?;
        for x in b {
            for v in &x[..ch as usize] {
                hash.update(v.to_le_bytes())
            }
        }
    }
    let name = format!("{:x}.wav", hash.finalize());
    let path = dir.join(&name);
    if !path.exists() {
        write(&path, a, rate, ch, "float64", check)?;
    }
    Ok(name)
}
