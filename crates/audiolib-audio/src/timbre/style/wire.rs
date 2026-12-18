// crates/audiolib-audio/src/timbre/style/wire.rs
//! Lossless transport for Style leases. No changes to DSP, Mel quantization or disk vectors.
use audiolib_core::{
    Error, Result,
    style::{Batch, MAX_WIRE_BATCH, Submit, Vector, WIDTH},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, Decompress, FlushDecompress, Status, write::ZlibEncoder};
use std::io::Write;

/// An explicit Accept on claim negotiates a binary reply and permits binary submissions.
pub const MEDIA: &str = "application/vnd.audiolib.style-v1";
/// Optional number of slots, including skips, in this lease.
pub const LIMIT: &str = "x-audiolib-style-batch";
/// Includes a bounded JSON metadata prefix and length-prefixed compressed Mel frames.
pub const MAX_BODY: usize = 1024 + MAX_WIRE_BATCH * 75004;

fn invalid() -> Error {
    Error::Validation("Invalid binary Style frame".into())
}
fn frame(tag: &[u8; 4], header: &impl serde::Serialize) -> Result<Vec<u8>> {
    let meta = serde_json::to_vec(header).map_err(|_| invalid())?;
    if meta.len() > 1000 {
        return Err(invalid());
    }
    let mut bytes = Vec::from(*tag);
    bytes.extend_from_slice(&(meta.len() as u16).to_le_bytes());
    bytes.extend(meta);
    Ok(bytes)
}
fn header<T: serde::de::DeserializeOwned>(input: &mut &[u8], tag: &[u8; 4]) -> Result<T> {
    if input.len() < 6 || input.len() > MAX_BODY || &input[..4] != tag {
        return Err(invalid());
    }
    let n = u16::from_le_bytes([input[4], input[5]]) as usize;
    if n > 1000 || input.len() < 6 + n {
        return Err(invalid());
    }
    let meta = serde_json::from_slice(&input[6..6 + n]).map_err(|_| invalid())?;
    *input = &input[6 + n..];
    Ok(meta)
}
/// Keep compressed spectrum frames intact. Strip only the JSON Base64 representation.
pub fn pack_batch(mut batch: Batch) -> Result<Vec<u8>> {
    let spectra = std::mem::take(&mut batch.spectra);
    if spectra.len() > MAX_WIRE_BATCH {
        return Err(invalid());
    }
    let mut out = frame(b"ASB1", &batch)?;
    out.push(spectra.len() as u8);
    for data in spectra {
        let raw = STANDARD.decode(data).map_err(|_| invalid())?;
        if raw.is_empty() || raw.len() > 75000 {
            return Err(invalid());
        }
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend(raw);
    }
    Ok(out)
}
/// Restore the shared batch contract used by local and remote encoders.
pub fn unpack_batch(mut bytes: &[u8]) -> Result<Batch> {
    let mut batch: Batch = header(&mut bytes, b"ASB1")?;
    if !batch.spectra.is_empty() {
        return Err(invalid());
    }
    let (&count, rest) = bytes.split_first().ok_or_else(invalid)?;
    bytes = rest;
    while !bytes.is_empty() {
        let prefix = bytes.first_chunk::<4>().ok_or_else(invalid)?;
        let n = u32::from_le_bytes(*prefix) as usize;
        if !(1..=75000).contains(&n) || batch.spectra.len() >= MAX_WIRE_BATCH || n > bytes.len() - 4
        {
            return Err(invalid());
        }
        batch.spectra.push(STANDARD.encode(&bytes[4..4 + n]));
        bytes = &bytes[4 + n..];
    }
    if batch.spectra.len() != count as usize {
        return Err(invalid());
    }
    Ok(batch)
}
/// Preserve the lease and model identity. Store raw INT8 if compression does not help.
pub fn pack_submit(job: &Submit) -> Result<Vec<u8>> {
    if job.vectors.len() > MAX_WIRE_BATCH {
        return Err(invalid());
    }
    let mut out = frame(
        b"ASV1",
        &Submit {
            model: job.model.clone(),
            token: job.token.clone(),
            vectors: vec![],
        },
    )?;
    let mut raw = Vec::with_capacity(job.vectors.len() * WIDTH);
    for v in &job.vectors {
        v.validate()?;
        raw.extend(v.0.iter().map(|&b| b as u8));
    }
    let mut codec = ZlibEncoder::new(Vec::new(), Compression::fast());
    codec.write_all(&raw)?;
    let compressed = codec.finish()?;
    let use_z = compressed.len() < raw.len();
    out.push(job.vectors.len() as u8);
    out.push(u8::from(use_z));
    out.extend(if use_z { compressed } else { raw });
    Ok(out)
}
/// Decode a single bounded payload, including an empty release of a prefetched lease.
pub fn unpack_submit(mut bytes: &[u8]) -> Result<Submit> {
    const MAX: usize = WIDTH * MAX_WIRE_BATCH;
    let mut job: Submit = header(&mut bytes, b"ASV1")?;
    let (&count, rest) = bytes.split_first().ok_or_else(invalid)?;
    let (&coding, body) = rest.split_first().ok_or_else(invalid)?;
    if !job.vectors.is_empty() || body.len() > MAX {
        return Err(invalid());
    }
    let mut raw = Vec::new();
    match coding {
        0 => raw.extend_from_slice(body),
        1 => {
            let mut decoder = Decompress::new(true);
            raw.resize(MAX + 1, 0);
            let status = decoder
                .decompress(body, &mut raw, FlushDecompress::Finish)
                .map_err(|_| invalid())?;
            if status != Status::StreamEnd
                || decoder.total_in() != body.len() as u64
                || decoder.total_out() > MAX as u64
            {
                return Err(invalid());
            }
            raw.truncate(decoder.total_out() as usize);
        }
        _ => return Err(invalid()),
    }
    if raw.len() != count as usize * WIDTH {
        return Err(invalid());
    }
    for row in raw.chunks_exact(WIDTH) {
        let v = Vector(row.iter().map(|&b| b as i8).collect());
        v.validate()?;
        job.vectors.push(v);
    }
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_reject_invalid_frames() {
        let mut batch = Batch {
            token: "lease".into(),
            next: 42,
            spectra: vec![STANDARD.encode([5, 6, 7, 8]); MAX_WIRE_BATCH],
            prefetch: true,
            skipped: 0,
            quiet: 0,
            done: false,
        };
        let mut data = pack_batch(batch).unwrap();
        batch = unpack_batch(&data).unwrap();
        assert_eq!(batch.spectra.len(), MAX_WIRE_BATCH);
        assert_eq!(batch.spectra[0], STANDARD.encode([5, 6, 7, 8]));
        data.pop();
        assert!(unpack_batch(&data).is_err());
        for count in [0, 1, 8, MAX_WIRE_BATCH] {
            let job = Submit {
                token: "lease".into(),
                model: "model".into(),
                vectors: vec![Vector(vec![127; WIDTH]); count],
            };
            let mut payload = pack_submit(&job).unwrap();
            assert_eq!(unpack_submit(&payload).unwrap().vectors, job.vectors);
            assert!(unpack_submit(&payload[..payload.len() - 1]).is_err());
            payload.push(4);
            assert!(unpack_submit(&payload).is_err());
        }
    }
}
