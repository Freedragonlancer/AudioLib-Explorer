// crates/audiolib-audio/src/timbre/preview.rs
//! Short, explicit Agent previews. Never write temporary PCM or re-open source paths.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

/// Return original source coordinates and a mono little-endian PCM16 WAV for an authorized handle.
pub fn render(
    mut file: File,
    range: Range,
    ms: u32,
    cancel: &AtomicBool,
) -> Result<(Range, u32, String)> {
    file.rewind()?;
    let len = file.metadata()?.len();
    let info = crate::wav::read_info_reader(&mut file, len, false, false)?;
    let rate = info.metadata.sample_rate;
    let channels = info.metadata.channels as usize;
    let frames = info.metadata.frames;
    let requested = if range.end == 0 { frames } else { range.end };
    if !(100..=5000).contains(&ms)
        || !(1000..=768000).contains(&rate)
        || !(1..=64).contains(&channels)
        || range.start >= requested
        || requested > frames
    {
        return Err(Error::Validation("Invalid preview interval".into()));
    }
    let end = requested.min(range.start.saturating_add((rate as u64 * ms as u64) / 1000));
    let decoder = Decoder::open_analysis(file, info)?;
    let mut reader = ResampledDecoder::new_bounded(decoder, RATE as u32, range.start, end)?;
    let mut samples = vec![];
    let mut levels = vec![];
    let limit = (ms as usize) * 16;
    while samples.len() < limit {
        if cancel.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        let block = reader.next()?;
        if block.is_empty() {
            break;
        }
        for chunk in block.chunks(TICK * channels) {
            mix(chunk, channels, &mut samples, &mut levels);
        }
    }
    samples.truncate(limit);
    if samples.is_empty() {
        return Err(Error::Validation("Empty preview".into()));
    }
    let bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(bytes as usize + 44);
    out.extend(b"RIFF");
    out.extend((bytes + 36).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend((RATE as u32).to_le_bytes());
    out.extend((2 * RATE as u32).to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend(bytes.to_le_bytes());
    for x in samples {
        out.extend(((x.clamp(-1., 1.) * 32767.).round() as i16).to_le_bytes());
    }
    Ok((
        Range {
            start: range.start,
            end,
        },
        rate,
        STANDARD.encode(out),
    ))
}

/// Validate preview geometry before handing a response to a tool host.
pub fn validate(encoded: &str, ms: u32) -> Result<()> {
    let invalid = || Error::Validation("Invalid preview audio".into());
    if !(100..=5000).contains(&ms) || encoded.len() > 214000 {
        return Err(invalid());
    }
    let b = STANDARD.decode(encoded).map_err(|_| invalid())?;
    if b.len() < 46
        || b.len() > 44 + 32 * ms as usize
        || !b.len().is_multiple_of(2)
        || &b[..4] != b"RIFF"
        || b[4..8] != ((b.len() - 8) as u32).to_le_bytes()
        || &b[8..40] != b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\x00\x7d\0\0\x02\0\x10\0data"
        || b[40..44] != ((b.len() - 44) as u32).to_le_bytes()
    {
        return Err(invalid());
    }
    Ok(())
}
