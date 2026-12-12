// crates/audiolib-remote/src/short_slice.rs
//! Exact partial retrieval of short PCM intervals for desktop and CLI export.
use crate::{DownloadCache, DownloadItem, MemoryCache, OriginalVersion, RemoteError};
use std::{path::Path, sync::atomic::AtomicBool};

/// Return a complete WAV for a cheap range request, or None to use the pinned original.
pub fn short_pcm_slice(
    cache: &DownloadCache,
    item: &DownloadItem,
    version: &OriginalVersion,
    range: audiolib_core::AudioFrameRange,
    cancel: &AtomicBool,
) -> Result<Option<Vec<u8>>, RemoteError> {
    let file = &item.file;
    if range.start_frame >= range.end_frame {
        return Ok(None);
    }
    const PREFIX: u64 = 64 * 1024;
    if version.offline
        || version.length < 4 * PREFIX
        || !Path::new(&file.filename)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "wav" | "wave" | "bwf" | "rf64" | "bw64"
                )
            })
        || (range.end_frame - range.start_frame) as f64 * 2.0
            >= file.duration * f64::from(range.sample_rate)
    {
        return Ok(None);
    }

    if cache.has_slice_original(item, version, MemoryCache::global()) {
        return Ok(None);
    }
    let read = |bytes| crate::read_original_range(&item.source, version, bytes, cancel);
    let Some(prefix) = read(0..PREFIX)? else {
        return Ok(None);
    };
    let Some(plan) = audiolib_audio::pcm_wave_slice(&prefix, version.length, range) else {
        return Ok(None);
    };
    let span = plan.source_bytes;
    if span.end - span.start > crate::MAX_SLICE_RANGE_BYTES {
        return Ok(None);
    }
    let mut wav = plan.header;
    if span.end <= PREFIX {
        wav.extend_from_slice(&prefix[span.start as usize..span.end as usize]);
    } else {
        if span.start < PREFIX {
            wav.extend_from_slice(&prefix[span.start as usize..]);
        }
        let Some(data) = read(span.start.max(PREFIX)..span.end)? else {
            return Ok(None);
        };
        wav.extend_from_slice(&data);
    }
    if !wav.len().is_multiple_of(2) {
        wav.push(0);
    }
    Ok(Some(wav))
}
