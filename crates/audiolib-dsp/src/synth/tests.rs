// crates/audiolib-dsp/src/synth/tests.rs
use super::*;

fn run(doc: Value) -> Result<Render> {
    render(doc, 4, &mut |_| bail!("unexpected media"), &|| Ok(()))
}
fn level(a: &[Frame], hz: f64) -> f64 {
    let mut v = [0., 0.];
    for (i, s) in a.iter().enumerate() {
        let (sin, cos) = (TAU * hz * i as f64 / 48000.).sin_cos();
        v[0] += s[0] * sin;
        v[1] += s[0] * cos;
    }
    v[0].hypot(v[1]) * 2. / a.len() as f64
}
#[test]
fn pitch_phase_pwm_and_alias_rejection() {
    let out=run(json!({"duration":0.3,"fade_ms":0,"generators":[{"id":"osc","type":"saw","frequency_hz":7100}]})).unwrap();
    let a = &out.samples[2400..12000];
    assert!(level(a, 7100.) > 0.1);
    assert!(level(a, 12500.) < 1e-5);
    let y=run(json!({"duration":0.3,"generators":[{"id":"p","type":"pulse","frequency_hz":200,"pulse_width":0.25}]})).unwrap();
    assert!(level(&y.samples[2400..12000], 400.) > 0.08);
    assert!(level(&y.samples[2400..12000], 800.) < 1e-5);
}

#[test]
fn routing_is_topological_and_seeded() {
    let mut p = json!({"duration":0.04,"generators":[{"id":"a","type":"sine","unison":{"voices":3,"spread":1,"phase_random":1}},{"id":"b","type":"noise","output":false,"color":"pink"}],
        "modulations":[{"source":"b","target":"a.phase","depth":0.1}]});
    let a = run(p.clone()).unwrap().samples;
    p["generators"].as_array_mut().unwrap().reverse();
    assert_eq!(a, run(p.clone()).unwrap().samples);
    p["seed"] = json!(33);
    assert_ne!(a, run(p).unwrap().samples);
    assert!(a.iter().any(|x| x[0] != x[1]));
}

#[test]
fn spectral_fade_and_table_roundtrip() {
    let table=run(json!({"table_frames":3,"generators":[{"id":"t","type":"wavetable","morph":"spectral","frames":[{"harmonics":[1.]},{"harmonics":[1.],"phases":[0.5]}]}]})).unwrap();
    assert_eq!(table.samples.len(), 6144);
    assert!(table.samples[2048][0].abs() > 0.99);
    let r=render(json!({"duration":0.3,"generators":[{"id":"t","type":"wavetable","input":{},"frequency_hz":330,"position":0.5}]}),4,
        &mut |_|Ok(Recording{samples:table.samples.iter().map(|x|x[0]).collect(),sample_rate:48000}),&||Ok(())).unwrap();
    assert!(level(&r.samples, 330.) > 0.24);
}

#[test]
fn am_fm_pm_and_lfo_control_generate_expected_sidebands() {
    for (param, depth) in [
        ("level", 0.6),
        ("frequency_hz", 50.),
        ("phase", 0.08),
        ("pitch", 1.5),
    ] {
        let out = run(json!({"duration":0.16,"generators":[
            {"id":"carrier","type":"sine","frequency_hz":500},
            {"id":"mod","type":"lfo","frequency_hz":100}],
            "modulations":[{"source":"mod","target":format!("carrier.{param}"),"depth":depth}]
        }))
        .unwrap();
        let x = &out.samples[960..5760];
        assert!(level(x, 400.) > 0.02 && level(x, 600.) > 0.02, "{param}");
    }
}

#[test]
fn modulation_envelopes_and_noise_are_reproducible() {
    for color in ["white", "pink", "brown", "blue"] {
        let job = json!({"duration":0.1,"channels":1,"seed":33,"generators":[
            {"id":"hiss","type":"noise","color":color},
            {"id":"jitter","type":"random","frequency_hz":40,"smooth":true}],
            "envelopes":[{"target":"hiss.level","points":[{"frame":0,"value":0,"shape":"step"},{"ms":50,"value":1}]}],
            "modulations":[{"source":"jitter","target":"hiss.gain_db","depth":4}]});
        let a = run(job.clone()).unwrap().samples;
        assert_eq!(a, run(job).unwrap().samples);
        assert!(a[..2000].iter().all(|f| f[0] == 0.));
        assert!(a[2500..].iter().any(|f| f[0].abs() > 0.001));
        assert!(a.iter().all(|f| f[0] == f[1]));
    }
}

#[test]
fn extraction_carries_dynamics_and_rejects_silence() {
    let mut p = json!({"duration":0.1234,"generators":[{"id":"a","type":"resynthesis","input":{},"frequency_hz":550}]});
    let load = |_: &Value| {
        Ok(Recording {
            samples: (0..48000)
                .map(|i| {
                    let t = i as f64 / 48000.;
                    t * (TAU * 200. * t).sin()
                })
                .collect(),
            sample_rate: 48000,
        })
    };
    let out = render(p.clone(), 8, &mut { load }, &|| Ok(())).unwrap();
    assert_eq!(out.samples.len(), 5923);
    assert!((out.report["generators"][0]["root_hz"].as_f64().unwrap() - 200.).abs() < 1.);
    assert!(level(&out.samples[3600..5400], 550.) > 2. * level(&out.samples[100..1900], 550.));
    p["generators"][0]["root_hz"] = json!(440);
    assert!(
        render(
            p,
            4,
            &mut |_| Ok(Recording {
                samples: vec![0.; 8000],
                sample_rate: 8000
            }),
            &|| Ok(())
        )
        .is_err()
    );
}

#[test]
fn position_modulation_replaces_automatic_resynthesis_scan() {
    let mut patch = json!({"duration":0.03,"generators":[
        {"id":"t","type":"resynthesis","input":{},"root_hz":400,"frame_count":2},
        {"id":"m","type":"lfo","frequency_hz":10}],
        "modulations":[{"source":"m","target":"t.position","depth":0.25}]});
    let play = |p| {
        render(
            p,
            4,
            &mut |_| {
                Ok(Recording {
                    sample_rate: 48000,
                    samples: (0..4800)
                        .map(|i| {
                            let t = i as f64 / 48000.;
                            (TAU * 400. * t).sin() * t
                        })
                        .collect(),
                })
            },
            &|| Ok(()),
        )
        .unwrap()
        .samples
    };
    let implicit = play(patch.clone());
    patch["generators"][0]["position"] = json!(0);
    assert_eq!(implicit, play(patch));
}

#[test]
fn rejects_invalid_graph_and_cancels() {
    let mut patch =
        json!({"duration":0.01,"generators":[{"id":"a","type":"formula","expr":"sin(phase)"}]});
    assert!(run(patch.clone()).is_ok());
    assert!(render(patch.clone(), 4, &mut |_| unreachable!(), &|| bail!("stop")).is_err());
    patch["modulations"] = json!([{"source":"a","target":"a.pitch","depth":1}]);
    assert!(run(patch).is_err());
    for g in [
        json!({"id":"a","type":"formula","expr":"1/0"}),
        json!({"id":"a","type":"sine","typo":true}),
        json!({"id":"a","type":"sine","unison":{"voices":0}}),
        json!({"id":"a","type":"pulse","pulse_width":2}),
    ] {
        assert!(
            run(json!({"duration":0.01,"generators":[g]})).is_err(),
            "{g}"
        );
    }
}

#[test]
fn quality_clock_is_independent_of_effects_and_noise_colour() {
    for color in ["white", "pink", "brown", "blue"] {
        let mut p = json!({"duration":0.032,"seed":448,"generators":[{"id":"n","type":"noise","color":color}]});
        let out = run(p.clone()).unwrap();
        assert_eq!(out.report["oversampling"], 16);
        assert_eq!(
            out.samples,
            render(p.clone(), 8, &mut |_| unreachable!(), &|| Ok(()))
                .unwrap()
                .samples
        );
        p["quality"] = json!("preview");
        let other = run(p.clone()).unwrap();
        assert_eq!(other.report["oversampling"], 4);
        for (a, b) in out.samples[256..1280].iter().zip(&other.samples[256..1280]) {
            assert!((a[0] - b[0]).abs() < 1e-7, "{color}");
        }
        p["oversampling"] = json!(12);
        assert!(run(p).is_err());
    }
}

#[test]
fn dense_spectral_intervals_preserve_phase_rotation_and_linear_cancellation() {
    // Dense keys also exercise the handoff to the cached rotations.
    let mut keys = vec![json!({"harmonics":[1]}); 64];
    let partials = vec![0.05; 16];
    keys[31] = json!({"harmonics":partials});
    keys[32] = json!({"harmonics":partials,"phases":vec![0.5;16]});
    let mut p = json!({"duration":0.04,"gain_db":0,"generators":[{"id":"w","type":"wavetable","frequency_hz":500,"morph":"spectral","frames":keys,"position":0.5}]});
    let r = run(p.clone()).unwrap();
    let x = &r.samples[480..1440];
    assert!((level(x, 500.) - 0.05).abs() < 1e-7);
    assert!((level(x, 8000.) - 0.05).abs() < 1e-7);
    p["generators"][0]["morph"] = json!("linear");
    let r = run(p.clone()).unwrap();
    assert!(level(&r.samples[480..1440], 500.) < 1e-10);
    p["generators"][0]["alignment"] = json!("all");
    let r = run(p).unwrap();
    assert!((level(&r.samples[480..1440], 8000.) - 0.05).abs() < 1e-7);
}

#[test]
fn high_partials_and_formula_reject_foldover() {
    let mut h = vec![0.; 1000];
    h[999] = 1.;
    let out=run(json!({"duration":0.07,"gain_db":0,"generators":[{"id":"h","type":"harmonic","frequency_hz":20,"harmonics":h}]})).unwrap();
    let x = &out.samples[480..2880];
    assert!((level(x, 20000.) - 1.).abs() < 1e-4);
    assert!(level(x, 20960.) < 1e-6);
    for expr in ["sin(2049*phase)", "sin(65537*phase)"] {
        assert!(
            run(json!({"duration":0.01,"generators":[{"id":"f","type":"formula","expr":expr}]}))
                .is_err()
        );
    }
}

#[test]
fn moving_pulse_matches_continuous_fourier_components() {
    let out = run(json!({"duration":0.03,"gain_db":0,"generators":[
        {"id":"pulse","type":"pulse","frequency_hz":400,"phase":0.173},
        {"id":"mod","type":"sine","frequency_hz":2500,"phase":0.19,"output":false}],
        "modulations":[{"source":"mod","target":"pulse.pulse_width","depth":0.4}]}))
    .unwrap();
    assert_eq!(out.report["oversampling"], 64);
    // Analytic amplitudes over 10 ms from the Fourier transform of the
    // derivative: sum signed impulses at the exact crossings, subtract
    // twice the derivative of the duty cycle and divide by i*2*pi*f.
    let x = &out.samples[480..960];
    let ratio = level(x, 400.) / 0.603964746866;
    assert!(ratio > 0.8);
    for (f, amplitude) in [
        (2100., 0.317222391848),
        (2900., 0.316912249802),
        (12500., 0.002951760754),
        (17500., 0.002662234517),
    ] {
        assert!((level(x, f) / ratio - amplitude).abs() < 1e-6, "{f}");
    }
}

#[test]
fn resynthesis_preserves_top_octave_after_transposition() {
    let r=render(json!({"duration":0.04,"gain_db":0,"generators":[{"id":"t","type":"resynthesis","input":{},"root_hz":400,"frequency_hz":100,"frame_count":1}]}),4,
      &mut |_|Ok(Recording{sample_rate:48000,samples:(0..4800).map(|i|{
          let phase=TAU*i as f64/48000.;
          0.35*((400.*phase).sin()+(18000.*phase).sin())
      }).collect()}),&||Ok(())).unwrap();
    let x = &r.samples[480..1440];
    assert!((level(x, 4500.) / level(x, 100.) - 1.).abs() < 1e-4);
    assert!(level(x, 7500.) < 1e-6);
}

#[test]
fn automatic_pitch_handles_weak_roots_high_notes_and_out_of_range_tones() {
    for (rate, f, second) in [
        (48000, 200., 10.),
        (48000, 1600., 0.),
        (8000, 1750., 0.),
        (96000, 4300., 0.),
    ] {
        let r = render(
            json!({"table_frames":1,"generators":[{"id":"a","type":"resynthesis","input":{},"frame_count":1}]}),
            4,
            &mut |_| {
                Ok(Recording {
                    sample_rate: rate,
                    samples: (0..rate / 4)
                        .map(|i| {
                            let phase = TAU * f * i as f64 / rate as f64;
                            0.08 * (phase.sin() + second * (2. * phase).sin())
                        })
                        .collect(),
                })
            },
            &|| Ok(()),
        );
        if f > 1800. {
            assert!(r.is_err());
            continue;
        }
        let root = r.unwrap().report["root_hz"].as_f64().unwrap();
        assert!(
            (root - f).abs() < 0.2,
            "{rate} Hz recording, expected {f}, got {root}"
        );
    }
}
