// crates/audiolib-dsp/src/tests.rs
//! Reference-independent regressions for gain, delay, alias rejection and edits.
use super::*;
use serde_json::json;
use std::f64::consts::TAU;

fn tone(hz: f64, n: usize) -> Vec<Frame> {
    (0..n)
        .map(|i| [(TAU * hz * i as f64 / 48000.).sin() * 0.4; 2])
        .collect()
}
fn run(v: Value, a: &mut [Frame], os: usize) {
    let mut proc = Processor::new(Settings::parse(&v, 48000, os).unwrap(), 48000).unwrap();
    proc.apply(a, None, &|| Ok(())).unwrap();
}
#[test]
fn fir_rejection_and_unity() {
    for os in [4, 8] {
        let mut impulse = vec![[0.; 2]; 1024];
        impulse[512] = [1.; 2];
        oversampled(&mut impulse, os, |_| Ok(())).unwrap();
        let mut ripple = 0f64;
        for i in 0..=450 {
            let power = impulse
                .iter()
                .enumerate()
                .map(|(j, x)| x[0] * (TAU * (j as f64 - 512.) * i as f64 / 1000.).cos())
                .sum::<f64>();
            ripple = ripple.max((20. * power.log10()).abs());
        }
        let mut worst = 0f64;
        for f in [0.55, 0.61, 0.8, 1.01, 1.43, 1.9] {
            let mut signal = vec![[0.; 2]; 2048];
            oversampled(&mut signal, os, |x| {
                for (i, y) in x.iter_mut().enumerate() {
                    y[0] = (TAU * i as f64 * f / os as f64).sin();
                }
                Ok(())
            })
            .unwrap();
            worst = worst.max(
                signal[256..1792]
                    .iter()
                    .map(|x| x[0].abs())
                    .fold(0., f64::max),
            );
        }
        println!(
            "{os}x ripple={ripple:.9} dB, stop={:.2} dB",
            20. * worst.log10()
        );
        assert!(ripple < 0.01 && worst < 1e-6);
    }
}
#[test]
fn complementary_bands_and_identity_spectrum() {
    let a = tone(3000., 16384);
    let mut b = a.clone();
    let mut c = a.clone();
    run(
        json!({"type":"multiband_compressor","bands":[{"ratio":1},{"ratio":1},{"ratio":1}]}),
        &mut b,
        4,
    );
    run(json!({"type":"compressor","ratio":1}), &mut c, 4);
    let residual = b
        .iter()
        .zip(c)
        .map(|(x, y)| (x[0] - y[0]).abs())
        .fold(0., f64::max);
    println!("split residual {residual:e}");
    assert!(residual < 1e-6);
    let mut copy = a.clone();
    edit::apply(
        &mut copy,
        48000,
        4,
        &json!({"type":"spectral_edit","mode":"gain","gain_db":0,"fft_size":1024}),
        &|| Ok(()),
    )
    .unwrap();
    assert!(a == copy);
    edit::apply(&mut copy,48000,4,&json!({"type":"spectral_edit","mode":"erase","fft_size":1024,"low_hz":2700,"high_hz":3300}),&||Ok(())).unwrap();
    assert!(copy[2048..12000].iter().all(|v| v[0].abs() < 1e-5));
}
#[test]
fn sample_exact_and_rate() {
    let mut a = tone(440., 1024);
    let b = a.clone();
    edit::apply(&mut a,48000,4,&json!({"type":"sample_edit","mode":"write","channel":0,"start_frame":100,"end_frame":101,"values":[0.125]}),&||Ok(())).unwrap();
    assert_eq!(a[100], [0.125, b[100][1]]);
    assert_eq!(a[..100], b[..100]);
    assert_eq!(a[101..], b[101..]);
    let out = convert(&a, (48000, 48000), 2., &[], 4, 4096, &|| Ok(())).unwrap();
    assert_eq!(out.len(), 512);
}
#[test]
fn all_effects_have_stable_ids_and_recall_at_high_rates() {
    for k in TYPES {
        let v = json!({"type":k,"input_db":-2.5});
        let mut s = Settings::parse(&v, 384000, 8).unwrap();
        let ids: std::collections::HashSet<_> = s.specs.iter().map(|p| p.id).collect();
        assert_eq!(ids.len(), s.specs.len());
        let state = s.state();
        s.values[1] = 0.;
        s.load_state(&state).unwrap();
        assert_eq!(s.values[1], -2.5);
        let mut p = Processor::new(s, 384000).unwrap();
        for _ in 0..100 {
            assert!(p.tick([0.1, -0.1], [0.; 2]).iter().all(|v| v.is_finite()));
        }
    }
}
#[test]
fn pitch_frequency_and_exact_duration() {
    let mut a = tone(440., 48000);
    run(
        json!({"type":"pitch_shift","semitones":7,"preserve_formants":true}),
        &mut a,
        4,
    );
    let mut edges = vec![];
    for i in 10000..40000 {
        let x = a[i][0];
        let y = a[i + 1][0];
        if x <= 0. && y > 0. {
            edges.push(i as f64 - x / (y - x));
        }
    }
    let hz = 48000. * (edges.len() - 1) as f64 / (edges.last().unwrap() - edges[0]);
    let cents = 1200. * (hz / 440.).log2() - 700.;
    println!("pitch {hz:.6} Hz, {cents:.4} cents");
    assert!(cents.abs() <= 2.);
}
#[test]
fn invalid_automation_and_sidechain() {
    assert!(Settings::parse(&json!({"type":"filter","frequency_hz":25000}), 48000, 4).is_err());
    assert!(Settings::parse(&json!({"type":"filter","automation":{"frequency_hz":[{"frame":90,"value":300},{"frame":3,"value":400}]}}),48000,4).is_err());
    let mut a = vec![[0.05; 2]; 8192];
    let s = Settings::parse(
        &json!({"type":"compressor","sidechain":"external","attack_ms":0.1,"lookahead_ms":3}),
        48000,
        4,
    )
    .unwrap();
    let key = vec![[1.; 2]; a.len()];
    Processor::new(s, 48000)
        .unwrap()
        .apply(&mut a, Some(&key), &|| Ok(()))
        .unwrap();
    assert!(a[4000][0] < 0.02);
}

/// Compare against a base-rate tanh reference at an isolated alias bin.
#[test]
fn saturation_suppresses_folded_third_harmonic() {
    let a = tone(11000., 12288);
    let magnitude = |v: &[Frame]| {
        let mut re = 0.;
        let mut im = 0.;
        for (i, x) in v[2400..12000].iter().enumerate() {
            let (s, c) = (TAU * 15000. * i as f64 / 48000.).sin_cos();
            re += c * x[0];
            im += s * x[0];
        }
        (re.hypot(im) * 2. / 9600.).max(1e-14)
    };
    let base = a
        .iter()
        .map(|x| [(x[0] * gain(12.)).tanh(); 2])
        .collect::<Vec<_>>();
    for os in [4, 8] {
        let mut result = a.clone();
        run(
            json!({"type":"saturator","drive_db":12,"match":0}),
            &mut result,
            os,
        );
        let rejection = 20. * (magnitude(&base) / magnitude(&result)).log10();
        println!("{os}x folded third alias improvement {rejection:.2} dB");
        assert!(rejection > 60.);
    }
}

#[test]
fn spectral_copy_and_repair_preserve_channel_and_neighbours() {
    let original = tone(3000., 16384);
    for mode in ["repair", "copy"] {
        let mut a = original.clone();
        for x in &mut a[6400..9600] {
            x[0] = 0.;
        }
        let op = json!({"type":"spectral_edit","mode":mode,"channel":0,"start_frame":6400,"end_frame":9600,
        "from_frame":1280,"from_hz":2530,"low_hz":2530,"high_hz":3470,"fft_size":512,
        "feather_frames":200,"feather_hz":60,"polygon":[[6400,2530],[9600,2530],[9600,3470],[6400,3470]]});
        edit::apply(&mut a, 48000, 4, &op, &|| Ok(())).unwrap();
        let err = (7400..8200)
            .map(|i| (a[i][0] - original[i][0]).abs())
            .fold(0., f64::max);
        println!("{mode} center max error {err:e}");
        assert!(err < 1e-4);
        assert!(a.iter().zip(&original).all(|(x, y)| x[1] == y[1]));
        assert_eq!(a[..5100], original[..5100]);
        assert_eq!(a[11000..], original[11000..]);
    }
}

#[test]
fn curve_duration_and_effect_automation() {
    let input = tone(1000., 9600);
    let points: Vec<Point> = serde_json::from_value(
        json!([{"frame":0,"value":2,"shape":"step"},{"frame":2400,"value":1}]),
    )
    .unwrap();
    let speed = convert(&input, (48000, 48000), 1., &points, 4, 10000, &|| Ok(())).unwrap();
    assert_eq!(speed.len(), 7200);
    let mut changed = input.clone();
    run(
        json!({"type":"compressor","ratio":1,"automation":{"output_db":[{"frame":0,"value":0,"shape":"smooth"},{"frame":4800,"value":-12}]}}),
        &mut changed,
        4,
    );
    assert!((changed[7212][0] / input[7212][0] - gain(-12.)).abs() < 1e-5);
    for k in TYPES {
        for (name, _) in presets(k).as_object().unwrap() {
            Settings::parse(&json!({"type":k,"preset":name}), 48000, 4).unwrap();
        }
    }
}

// Group delay from a finite difference of the *rendered* complex transfer
// function. The reference impulse's host position is removed in the DFT.
fn response(x: &[Frame], at: usize, hz: f64) -> (f64, f64) {
    use rustfft::num_complex::Complex64 as C;
    let dt = 0.02;
    let transfer = |f: f64| {
        x.iter().enumerate().fold(C::default(), |sum, (n, y)| {
            sum + C::from_polar(y[0], -TAU * (n as f64 - at as f64) * f / 48000.)
        })
    };
    let lo = transfer(hz - dt);
    let hi = transfer(hz + dt);
    (
        20. * lo.norm().log10(),
        -1000. * (hi * lo.conj()).arg() / (2. * dt * TAU),
    )
}

#[test]
fn drop_linear_delay_slope_magnitude_and_direction() {
    for (os, direction) in [(4, "down"), (8, "up")] {
        let mut x = vec![[0.; 2]; 25920];
        x[7200] = [1., 0.];
        run(
            json!({"type":"bass_drop_shaper","preset":"sub_drop","direction":direction}),
            &mut x,
            os,
        );
        let mut ripple = 0f64;
        let mut error = 0f64;
        for hz in [
            20., 40., 100., 140., 240., 340., 440., 540., 640., 740., 780., 840., 1200., 8000.,
            18000.,
        ] {
            let (db, delay) = response(&x, 7200, hz);
            let fall = ((840. - hz) / 800.).clamp(0., 1.) * 200.;
            let target = if direction == "down" {
                fall
            } else {
                200. - fall
            };
            if (100.0..=780.).contains(&hz) {
                error = error.max((delay - target).abs());
            }
            ripple = ripple.max(db.abs());
            if [40., 140., 440., 740., 840., 1200.].contains(&hz) {
                println!("{os}x {direction} {hz} Hz {delay:.5} ms {db:.6} dB");
            }
            assert!((delay - target).abs() < 2.);
        }
        println!("{os}x {direction} max delay error {error:.5} ms, magnitude {ripple:.6} dB");
        assert!(ripple < 0.01 && error < 0.1);
        assert!(x.iter().all(|v| v[1].abs() < 1e-12));
    }
}

#[test]
fn drop_allpass_iterations_sum_group_delay_without_gain() {
    let mut reference = vec![[0.; 2]; 14400];
    reference[480] = [1., -0.5];
    let mut one = reference.clone();
    let mut cascade = reference.clone();
    run(
        json!({"type":"filter","mode":"allpass","frequency_hz":155,"q":0.5}),
        &mut one,
        4,
    );
    run(
        json!({"type":"bass_drop_shaper","preset":"phase_thump"}),
        &mut cascade,
        4,
    );
    for hz in [40., 155., 440., 3000., 15000.] {
        let (_, single) = response(&one, 480, hz);
        let (db, delay) = response(&cascade, 480, hz);
        println!("allpass x32 {hz} Hz {delay:.6} ms {db:.8} dB");
        assert!(db.abs() < 0.005 && (delay - 32. * single).abs() < 0.001);
    }
    assert!(cascade.iter().all(|s| (s[0] + 2. * s[1]).abs() < 1e-12));
}

fn relative_rms_db(processed: &[Frame], original: &[Frame], window: std::ops::Range<usize>) -> f64 {
    let energy = |v: &[Frame]| v[window.clone()].iter().map(|s| s[0] * s[0]).sum::<f64>();
    10. * (energy(processed) / energy(original)).log10()
}

#[test]
fn transient_attack_tail_level_tracking_and_reset() {
    let mut src = tone(1000., 14400);
    for (i, v) in src.iter_mut().enumerate() {
        let amplitude = if i < 1200 {
            0.
        } else {
            (-((i - 1200) as f64) / 3300.).exp()
        };
        v[0] *= amplitude;
        v[1] = -0.4 * v[0];
    }
    for os in [4, 8] {
        let job = json!({"type":"multiband_transient_shaper","crossovers_hz":[240,4800],
            "bands":[{"bypass":true},{"attack_db":6,"sustain_db":-6,"attack_ms":12,"sustain_ms":180},{"bypass":true}]});
        let mut p = Processor::new(Settings::parse(&job, 48000, os).unwrap(), 48000).unwrap();
        let mut out = src.clone();
        p.apply(&mut out, None, &|| Ok(())).unwrap();
        let attack = relative_rms_db(&out, &src, 1200..1392);
        let tail = relative_rms_db(&out, &src, 7200..9120);
        let mut quiet = src.iter().map(|v| v.map(|s| s * 0.01)).collect::<Vec<_>>();
        p.reset();
        p.apply(&mut quiet, None, &|| Ok(())).unwrap();
        let quiet_attack = relative_rms_db(&quiet, &src, 1200..1392) + 40.;
        println!(
            "{os}x transient attack {attack:.4} dB tail {tail:.4} dB quiet attack {quiet_attack:.4} dB"
        );
        assert!((5.0..=6.1).contains(&attack) && (-6.1..-4.0).contains(&tail));
        assert!((quiet_attack - attack).abs() < 0.15);
        assert!(out.iter().all(|v| (v[1] + 0.4 * v[0]).abs() < 1e-11));
        p.reset();
        let mut again = src.clone();
        p.apply(&mut again, None, &|| Ok(())).unwrap();
        assert_eq!(out, again);
    }
}

#[test]
fn transient_steady_bass_and_solo_reconstruction() {
    let mut original = tone(40., 19200);
    for (x, y) in original.iter_mut().zip(tone(3000., 19200)) {
        x[0] += 0.5 * y[0];
        x[1] = x[0];
    }
    let mut out = original.clone();
    run(
        json!({"type":"multiband_transient_shaper","crossovers_hz":[250],
        "bands":[{"attack_db":12,"sustain_db":-12,"sensitivity":1.},{"bypass":true}]}),
        &mut out,
        4,
    );
    let steady = &out[9600..16800];
    let line = spectral_line(steady, 40.);
    let harmonic = 20. * (spectral_line(steady, 120.) / line).log10();
    let high = spectral_line(steady, 3000.);
    println!("transient steady sub {line:.8}, third {harmonic:.2} dBc, upper {high:.8}");
    assert!((line - 0.4).abs() < 1e-5 && harmonic < -85. && (high - 0.2).abs() < 1e-6);
    let mut sum = vec![[0.; 2]; original.len()];
    for low in [false, true] {
        let mut part = original.clone();
        run(
            json!({"type":"multiband_transient_shaper","crossovers_hz":[250],
            "bands":[{"solo":low},{"solo":!low}]}),
            &mut part,
            4,
        );
        let rejected = spectral_line(&part[9600..16800], if low { 3000. } else { 40. });
        assert!(rejected < 1e-5);
        for (s, x) in sum.iter_mut().zip(part) {
            s[0] += x[0]
        }
    }
    // Use the streaming unity path so both renders include identical FIR guards.
    run(json!({"type":"compressor","ratio":1}), &mut original, 4);
    let error = original
        .iter()
        .zip(&sum)
        .map(|(x, y)| (x[0] - y[0]).abs())
        .fold(0., f64::max);
    println!("transient sum of solos maximum error {error:e}");
    assert!(error < 1e-12);
}

#[test]
fn transient_lookahead_key_and_presets() {
    let preset = Settings::parse(
        &json!({"type":"multiband_transient_shaper","preset":"drum_punch","band2.attack_db":3}),
        48000,
        4,
    )
    .unwrap();
    assert_eq!(preset.get("band2.attack_db"), 3.);
    let dry = tone(2000., 9600);
    let mut key = vec![[0.; 2]; dry.len()];
    key[4800..7200].copy_from_slice(&dry[4800..7200]);
    let mut shaped = dry.clone();
    let s=Settings::parse(&json!({"type":"multiband_transient_shaper","phase":"minimum","sidechain":"external","lookahead_ms":2,
        "bands":[{"bypass":true},{"attack_db":-10,"sustain_db":6}],"crossovers_hz":[200]}),48000,4).unwrap();
    let mut p = Processor::new(s, 48000).unwrap();
    p.apply(&mut shaped, Some(&key), &|| Ok(())).unwrap();
    let before = relative_rms_db(&shaped, &dry, 2400..3600);
    let lead = relative_rms_db(&shaped, &dry, 4752..4800);
    println!("transient external key before {before:.4} dB, final ms before key {lead:.4} dB");
    assert!(before.abs() < 0.01 && lead < -8.);
}

fn spectral_line(signal: &[Frame], hz: f64) -> f64 {
    let mut v = [0.; 2];
    for (i, x) in signal.iter().enumerate() {
        let (s, c) = (TAU * hz * (i as f64) / 48000.).sin_cos();
        v[0] += s * x[0];
        v[1] += c * x[0];
    }
    2. * v[0].hypot(v[1]) / signal.len() as f64
}

#[test]
fn soft_clip_transfer_odd_symmetry_and_alias_rejection() {
    use loudness::{Clipper, Curve};
    for knee in [0., 0.5, 6., 24.] {
        let curve = Curve::new(0., 0., knee);
        let mut c = Clipper::default();
        let mut prior = 0.;
        for n in 0..=4000 {
            let x = n as f64 / 1000.;
            let _ = c.tick([x, -x], &curve, 1.);
            let [y, r] = c.tick([x, -x], &curve, 1.);
            assert!((y + r).abs() < 1e-14 && y >= prior && y <= 1.);
            if x < gain(-knee) {
                assert_eq!(x, y);
            }
            prior = y;
        }
        assert_eq!(prior, 1.);
    }
    let mut source = tone(11000., 12000);
    for s in &mut source {
        s[1] = -s[0];
    }
    for os in [4, 8] {
        let mut signal = source.clone();
        run(
            json!({"type":"soft_clipper","drive_db":12,"ceiling_db":-1,"knee_db":5}),
            &mut signal,
            os,
        );
        let alias = spectral_line(&signal[1200..10800], 15000.);
        let fundamental = spectral_line(&signal[1200..10800], 11000.);
        println!(
            "{os}x soft clipping folded third {:.2} dBFS, fundamental {fundamental:.6}",
            20. * alias.log10()
        );
        assert!(alias < 0.0005 && fundamental > 0.7);
        assert!(signal.iter().all(|v| (v[0] + v[1]).abs() < 1e-12));
    }
}
#[test]
fn linked_limiter_handles_lookahead_edges_reset_and_bypass() {
    for os in [4, 8] {
        let mut src = tone(997., 12000);
        for i in [0, 53, 54, 100, 4800, 4801, 11999] {
            src[i][0] = if i % 2 == 0 { 2.5 } else { -2.8 };
        }
        for x in &mut src {
            x[1] = x[0] * -0.35;
        }
        let settings = Settings::parse(
            &json!({"type":"maximizer","lookahead_ms":1.1,"drive_db":12,"ceiling_db":-3}),
            48000,
            os,
        )
        .unwrap();
        let mut p = Processor::new(settings, 48000).unwrap();
        let mut a = src.clone();
        p.apply(&mut a, None, &|| Ok(())).unwrap();
        let peak = a.iter().map(|v| v[0].abs()).fold(0., f64::max);
        let reduction = p.reduction_db().unwrap();
        println!(
            "{os}x limiter max {} dBFS, reduction {:?}",
            20. * peak.log10(),
            reduction
        );
        assert!(peak > 0.4 && peak <= gain(-3.) && reduction[0] > 18.);
        assert!(a.iter().all(|v| (v[1] + 0.35 * v[0]).abs() < 1e-11));
        p.reset();
        let mut b = src.clone();
        p.apply(&mut b, None, &|| Ok(())).unwrap();
        assert_eq!(a, b);
        run(
            json!({"type":"maximizer","bypass":true,"drive_db":24}),
            &mut b,
            os,
        );
        assert_eq!(a, b);
    }
}
#[test]
fn bass_protection_reduces_low_frequency_modulation() {
    let measure = |protect: f64| {
        let mut x = tone(40., 24000);
        run(
            json!({"type":"maximizer","drive_db":14,"lookahead_ms":1.,"release_ms":8,"bass_protect":protect}),
            &mut x,
            4,
        );
        let x = &x[12000..24000];
        20. * (spectral_line(x, 120.) / spectral_line(x, 40.)).log10()
    };
    let (off, on) = (measure(0.), measure(1.));
    println!("40 Hz third harmonic with bass protection off {off:.2} dBc, on {on:.2} dBc");
    assert!(on < off - 10.);
}
#[test]
fn multiband_clip_preserves_other_bands_and_legacy_chunks() {
    let mut s = Settings::parse(
        &json!({"type":"multiband_compressor","band2.threshold_db":-28}),
        48000,
        4,
    )
    .unwrap();
    let at = s.index("band1.mode").unwrap();
    let old = s.state()[..5 + at * 12].to_vec();
    s.values[at] = 1.;
    s.load_state(&old).unwrap();
    assert_eq!(s.get("band1.mode"), 0.);
    assert_eq!(s.get("band2.threshold_db"), -28.);
    let mut source = tone(80., 28800);
    for (v, t) in source.iter_mut().zip(tone(3000., 28800)) {
        v[0] += t[0] * 0.5;
        v[1] = v[0];
    }
    let measure = |mode: &str| {
        let mut x = source.clone();
        run(
            json!({"type":"multiband_compressor","crossovers_hz":[300],"bands":[
            {"mode":mode,"clip_drive_db":9,"clip_ceiling_db":-6,"clip_knee_db":6,"threshold_db":-20,"ratio":3,"attack_ms":2},
            {"bypass":true}]}),
            &mut x,
            4,
        );
        let part = &x[12000..24000];
        [80., 240., 3000.].map(|hz| spectral_line(part, hz))
    };
    let clip = measure("soft_clip");
    let combo = measure("compress_clip");
    println!("multiband clip 80/240/3000 Hz: {clip:?}, serial {combo:?}");
    assert!(clip[0] > 0.5 && clip[1] > 0.03 && (clip[2] - 0.2).abs() < 1e-4);
    assert!(combo[0] < clip[0] && (combo[2] - 0.2).abs() < 1e-4);
}
