// app/audiolib-cli/src/agent/reapeaks.rs
//! Read-only Cockos ReaPeaks reader (https://www.reaper.fm/sdk/reapeaks.txt).
//! Keep cached envelope coverage separate from the original asset's frame count.
use super::*;
use audiolib_audio::{WaveformData, WaveformPeak, spectral_color};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

struct Level {
    division: i32,
    count: u64,
    offset: u64,
}

fn decode(sample: i16, large: bool) -> f32 {
    let value = f32::from(sample);
    if !large {
        value / 32768.
    } else if value.abs() <= 24576. {
        value / 24576.
    } else {
        value.signum() * ((value.abs() - 24576.) / 1024.).exp2()
    }
}

fn word(reader: &mut impl Read) -> Result<[u8; 4]> {
    let mut b = [0; 4];
    reader
        .read_exact(&mut b)
        .context("INVALID_PEAKS: truncated data")?;
    Ok(b)
}

pub(super) fn read(input: &Value, cancel: &AtomicBool) -> Result<Value> {
    let path = Path::new(string(input, "path")?);
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("reapeaks"))
            && path.is_file(),
        "INVALID_INPUT: expected a regular .reapeaks file"
    );
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let mut header = [0; 18];
    file.read_exact(&mut header)
        .context("INVALID_PEAKS: truncated header")?;
    let magic = &header[..4];
    ensure!(
        matches!(magic, b"RPKN" | b"RPKL"),
        "INVALID_PEAKS: expected RPKN or RPKL paired peaks"
    );
    let channels = u16::from(header[4]);
    let rate = u32::from_le_bytes(header[6..10].try_into()?);
    let levels = header[5];
    ensure!(
        (1..=16).contains(&levels) && channels > 0 && rate > 0,
        "INVALID_PEAKS: invalid header"
    );
    let q = waveform::query(input, rate, channels)?;
    let mut offset = 18 + u64::from(levels) * 8;
    let mut maps = Vec::new();
    for _ in 0..levels {
        let division = i32::from_le_bytes(word(&mut file)?);
        let count = u64::from(u32::from_le_bytes(word(&mut file)?));
        maps.push(Level {
            division,
            count,
            offset,
        });
        // Each directory count is in 32-bit slots per channel, including packed
        // spectrogram/loudness slots. Only sample and spectral maps are consumed.
        offset += count * u64::from(channels) * 4;
        ensure!(offset <= meta.len(), "INVALID_PEAKS: truncated map");
    }
    let main = &maps[0];
    ensure!(
        main.division > 0 && main.count > 0,
        "INVALID_PEAKS: missing sample peaks"
    );
    let stride = u64::from(main.division.unsigned_abs());
    let coverage = main.count * stride;
    let first = q.start_frame.unwrap_or(0) / stride;
    let stop = q.end_frame.unwrap_or(coverage).div_ceil(stride);
    ensure!(
        first < stop && stop <= main.count,
        "INVALID_INPUT: outside cached coverage"
    );
    let group = (stop - first).div_ceil(u64::from(q.buckets));
    let width =
        u32::try_from(group * stride).context("INVALID_INPUT: narrow the requested range")?;
    let count = (stop - first).div_ceil(group) as usize;
    ensure!(
        (stop - first) * u64::from(channels) <= 16_777_216,
        "INVALID_INPUT: narrow the requested range"
    );
    let spectral = maps
        .iter()
        .find(|m| m.division == -115)
        .filter(|m| q.colors && m.count > 0);
    // Separate handles: File::try_clone would share the file cursor.
    let open_at = |m: &Level| -> Result<_> {
        let mut f = File::open(path)?;
        f.seek(SeekFrom::Start(m.offset + first * u64::from(channels) * 4))?;
        Ok(BufReader::new(f))
    };
    let mut audio = open_at(main)?;
    let mut tones = spectral.map(open_at).transpose()?;
    let mut data = WaveformData {
        channels,
        sample_rate: rate,
        frames: (stop - first) * stride,
        samples_per_pixel: width,
        peaks: vec![Vec::with_capacity(count); usize::from(channels)],
    };
    for i in first..stop {
        if (i - first).is_multiple_of(2048) && cancel.load(Ordering::Acquire) {
            bail!("CANCELLED");
        }
        let new = (i - first).is_multiple_of(group);
        for row in &mut data.peaks {
            let [a, b, c, d] = word(&mut audio)?;
            let max = decode(i16::from_le_bytes([a, b]), magic == b"RPKL");
            let min = decode(i16::from_le_bytes([c, d]), magic == b"RPKL");
            ensure!(min <= max, "INVALID_PEAKS: inverted min/max");
            if new {
                row.push(WaveformPeak {
                    min,
                    max,
                    ..Default::default()
                });
            }
            let p = row.last_mut().expect("first sample opens a bucket");
            let strongest = new || max.abs().max(min.abs()) > p.min.abs().max(p.max.abs());
            p.min = p.min.min(min);
            p.max = p.max.max(max);
            if let (Some(m), Some(reader)) = (spectral, tones.as_mut())
                && i < m.count
            {
                let feature = u32::from_le_bytes(word(reader)?);
                if strongest {
                    p.dominant_hz = (feature & 0x7fff) as f32;
                    p.tonality = ((feature >> 15) & 0x3fff) as f32 / 16383.;
                    p.color = Some(spectral_color(p.dominant_hz, p.tonality, 1., 0.38));
                }
            } else if strongest {
                p.color = None;
            }
        }
    }
    let after = std::fs::metadata(path)?;
    ensure!(
        meta.len() == after.len() && meta.modified()? == after.modified()?,
        "SOURCE_CHANGED: cache changed during analysis"
    );
    let mut result = waveform::render(&data, first * stride, "reapeaks", input, false)?;
    result["total_frames"] = Value::Null;
    result["cache"] = json!({"format":std::str::from_utf8(magic)?,"native_bucket_frames":stride,
        "coverage_frames_upper_bound":coverage,"source_verified":false,
        "source_size_low32":u32::from_le_bytes(header[14..18].try_into()?),
        "source_mtime_low32":u32::from_le_bytes(header[10..14].try_into()?),
        "spectral_buckets":spectral.map(|m|m.count),"rms_available":false});
    Ok(result)
}
