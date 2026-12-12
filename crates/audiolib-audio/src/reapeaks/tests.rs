// crates/audiolib-audio/src/reapeaks/tests.rs
use super::*;
use detail::Pair;
use discovery::{Shared, adjacent, generate, hashed};
use std::{fs, io::Cursor};

fn sample() -> WaveformData {
    let row = (0..301)
        .map(|i| WaveformPeak {
            min: -0.25,
            max: if i == 300 { 1.5 } else { 0.75 },
            rms: 0.31,
            dominant_hz: 440.,
            tonality: 0.91,
            color: Some([1, 2, 3]),
        })
        .collect::<Vec<_>>();
    WaveformData {
        sample_rate: 48000,
        channels: 2,
        frames: 48019,
        samples_per_pixel: 160,
        peaks: vec![row.clone(), row],
    }
}
#[test]
fn paired_levels_extra_maps_and_partial_final_peak() {
    let w = sample();
    let stop = AtomicBool::new(false);
    let bins = std::array::from_fn(|i| ((i * 503) % 4096) as u16);
    let extra = ExtraMaps {
        spectrogram: vec![vec![bins; 6], vec![bins; 2]],
        loudness: vec![vec![[0.123, 0.065]; 6], vec![[0., 0.]; 2]],
    };
    let bytes = encode_with_extras(&w, Stamp::default(), true, &extra, &stop).unwrap();
    assert_eq!(&bytes[..4], b"RPKL");
    let mut file = Cursor::new(&bytes);
    let h = Header::read(&mut file).unwrap();
    assert_eq!(
        h.levels.iter().map(|m| m.division).collect::<Vec<_>>(),
        [160, 2400, 48000, -115, -115, -115, -103, -103, -114, -114]
    );
    let aux = h.analysis(&mut file, 1, 1, 3).unwrap();
    assert_eq!(aux.loudness, extra.loudness[0][2..]);
    assert_eq!(aux.spectrogram, extra.spectrogram[0][2..]);
    let last = h.envelope(&mut file, 48000, 48019, 1, true, &stop).unwrap();
    assert_eq!(last.start, 48000);
    let p = &last.wave.peaks[1][0];
    assert!((p.max - 1.5).abs() < 0.001);
    assert_eq!(p.min, -0.25);
    assert_eq!(p.dominant_hz, 440.);
    assert!(Header::read(&mut Cursor::new(&bytes[..bytes.len() - 1])).is_err());
    stop.store(true, Ordering::Relaxed);
    assert!(matches!(
        encode(&w, Stamp::default(), false, &stop),
        Err(Error::Cancelled)
    ));
}

#[test]
fn source_bound_pairs_require_exact_range_digest_and_receipt() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("view.reapeaks");
    let w = sample();
    let stop = AtomicBool::new(false);
    let mut partial = sample();
    partial.peaks[0][300].rms = 0.;
    let full = Pair::new(&partial, 0, partial.frames, Stamp::default(), &stop).unwrap();
    let projected = full.project(47841, None, 1, true, &stop).unwrap();
    assert_eq!(projected.start, 47840);
    assert_eq!(projected.wave.frames, 179);
    assert!((projected.wave.peaks[0][0].rms - 0.31 * (160f32 / 179.).sqrt()).abs() < 1e-6);
    let pair = Pair::new(&w, 51, 60000, Stamp::default(), &stop).unwrap();
    let mut bytes = pair.packet();
    let data = Pair::from_packet(&bytes).unwrap().decode(&stop).unwrap();
    assert_eq!(
        (data.start, data.wave.frames, data.total),
        (51, 48019, 60000)
    );
    assert_eq!(data.wave.peaks[0][300].rms, 0.31);
    assert!((data.wave.peaks[0][300].max - 1.5).abs() < 0.001);
    bytes[27] ^= 1;
    assert!(Pair::from_packet(&bytes).is_err());
    pair.store(&target, b"source-v1").unwrap();
    assert!(Pair::load(&target, b"source-v1").is_ok());
    assert!(Pair::load(&target, b"source-v2").is_err());
    fs::write(&target, b"changed").unwrap();
    assert!(Pair::load(&target, b"source-v1").is_err());
}

#[test]
fn shared_lookup_rejects_replaced_audio_and_does_not_clobber() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = root.join("Actual Source.wav");
    let stop = AtomicBool::new(false);
    let samples = vec![0.625_f32.to_le_bytes(); 48001].concat();
    crate::tests::write_wav(&source, 48000, 1, 32, 3, &samples, false, false);
    let target = hashed(root, &source);
    generate(&source, &target, 300, &stop).unwrap();
    let mut shared = Shared::find(&source, Some(root)).unwrap();
    assert_eq!(shared.header.stride(), 160);
    assert!(shared.header.large);
    let result = shared.read(0, 48001, 128, true, &stop).unwrap();
    assert_eq!(result.wave.frames, 48001);
    assert_eq!(result.wave.peaks[0][0].max, 0.625);
    let bytes = fs::read(&target).unwrap();
    assert!(generate(&source, &target, 400, &stop).is_err());
    assert_eq!(fs::read(&target).unwrap(), bytes);
    fs::copy(&target, adjacent(&source)).unwrap();
    assert!(Shared::find(&source, None).is_some());
    crate::tests::write_wav(&source, 48000, 1, 32, 3, &samples[..1024], false, false);
    assert!(Shared::find(&source, Some(root)).is_none());
}

#[test]
fn loudness_uses_complete_second_averages_and_holds_a_short_tail() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("power.wav");
    let target = adjacent(&source);
    let mut samples = Vec::new();
    for i in 0..49200 {
        let sample = (i as f64 * std::f64::consts::TAU * 440. / 48000.).sin() as f32;
        samples.extend((0.625 * sample).to_le_bytes());
        samples.extend((0.125 * sample).to_le_bytes());
    }
    crate::tests::write_wav(&source, 48000, 2, 32, 3, &samples, false, false);
    discovery::generate_with_loudness(&source, &target, 300, true, &AtomicBool::new(false))
        .unwrap();
    let mut r = fs::File::open(&target).unwrap();
    let h = Header::read(&mut r).unwrap();
    let fine = h.analysis(&mut r, 1, 0, 21).unwrap().loudness;
    let coarse = h.analysis(&mut r, 2, 0, 2).unwrap().loudness;
    assert_eq!(fine.len(), 42);
    assert_eq!(fine[38..40], fine[40..]);
    assert_eq!(coarse.len(), 2);
    assert!((fine[0][0] - 0.02438348).abs() < 1e-6);
    assert!((coarse[0][0] - 0.16141).abs() < 1e-5);
    for (left, right) in coarse[0].into_iter().zip(coarse[1]) {
        assert!((right * 25. - left).abs() < 1e-6);
    }
}

#[cfg(windows)]
#[test]
fn sha1_path_lookup_matches_reaper() {
    // Lower-cased UTF-8, not UTF-16 or forward slashes.
    let path = hashed(
        std::path::Path::new("peaks"),
        std::path::Path::new(r"C:\Sound\TONE.wav"),
    );
    assert_eq!(
        path,
        std::path::Path::new(r"peaks\34\34fb6e6d13daeeb9683458cb596661e730b14a52.reapeaks")
    );
}
