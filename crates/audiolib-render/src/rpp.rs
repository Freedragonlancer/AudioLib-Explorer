// crates/audiolib-render/src/rpp.rs
//! REAPER 7 project writer. No execution, host or global state needed to export.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use project::{Clips, Graph};
use std::fmt::Write;
fn quote(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace(|c: char| c.is_control() || c == '"', " ")
    )
}
fn id() -> uuid::fmt::Braced {
    uuid::Uuid::new_v4().braced()
}
fn effects(text: &mut String, tag: &str, fx: &[Value], rate: u32, os: usize) -> Result<()> {
    if fx.is_empty() {
        return Ok(());
    }
    writeln!(text, "<{tag}\nSHOW 0\nLASTSEL 0\nDOCKED 0")?;
    for v in fx {
        let s = Settings::parse(v, rate, os)?;
        // Track FX use the project clock. A Take envelope has an item-relative
        // origin and must continue to follow the host when its item moves.
        let state = if tag == "FXCHAIN"
            && let Some(glide) = audiolib_dsp::glide::Glide::from_settings(&s, rate)
        {
            glide.encode(&s)?
        } else {
            s.state()
        };
        let k = &s.kind;
        writeln!(
            text,
            "BYPASS 0 0 0\n<CLAP \"CLAP: AudioLib {k} (AudioLib)\" org.audiolib.dsp.{k} \"\"\nCFG 4 0 0 \"\"\n<IN_PINS\n>\n<STATE"
        )?;
        for chunk in STANDARD.encode(state).as_bytes().chunks(128) {
            writeln!(text, "{}", std::str::from_utf8(chunk)?)?;
        }
        writeln!(text, ">\n>\nFXID {}", id())?;
        for (i, points) in &s.automation {
            let param = &s.specs[*i];
            writeln!(
                text,
                "<PARMENV {i}:{} {} {} {} \"{} / AudioLib {k}\"\nEGUID {}\nACT 1 -1\nVIS 1 1 1\nARM 1\nDEFSHAPE 0 -1 -1",
                param.id,
                param.min,
                param.max,
                (param.min + param.max) * 0.5,
                param.name,
                id()
            )?;
            if points[0].frame > 0 {
                writeln!(text, "PT 0 {} 1", s.values[*i])?;
            }
            for point in points {
                writeln!(
                    text,
                    "PT {:.15} {} {}",
                    point.frame as f64 / rate as f64,
                    point.value,
                    match point.shape {
                        audiolib_dsp::Shape::Linear => 0,
                        audiolib_dsp::Shape::Step => 1,
                        audiolib_dsp::Shape::Smooth => 2,
                    }
                )?;
            }
            text.push_str(">\n");
        }
        text.push_str("WAK 0 0\n");
    }
    text.push_str(">\n");
    Ok(())
}
pub fn write(
    dir: &Path,
    p: &Project,
    g: &Graph,
    clips: &Clips,
    os: usize,
    attenuation: f64,
) -> Result<()> {
    let rate = p.sample_rate;
    let sec = |n: usize| n as f64 / rate as f64;
    let mut r = format!(
        "<REAPER_PROJECT 0.1 \"7.82/x64\" 0\nSAMPLERATE {rate} 1 0\nPANLAW 1\nTIMELOCKMODE 0\nITEMMIX 1\nMASTER_VOLUME {} 0 -1 -1 1\nMASTER_FX 1\n",
        if g.switches { 1. } else { gain(attenuation) }
    );
    for (i, m) in p.markers.iter().enumerate() {
        writeln!(
            r,
            "MARKER {} {:.15} {} {} 0 1 B",
            i + 1,
            sec(m.frame),
            quote(&m.name),
            u8::from(m.end_frame.is_some())
        )?;
        if let Some(end) = m.end_frame {
            writeln!(r, "MARKER {} {:.15} \"\" 1", i + 1, sec(end))?;
        }
    }
    if g.switches {
        // Rebuilding a crossover or changing latency inside a callback is
        // unsafe. Print the actual routing result and muted, aligned stems.
        let length = sec(p.frames.context("missing print length")?);
        for i in 0..=p.tracks.len() {
            let (name, path, mute) = if i == 0 {
                ("Master [offline switches]", "Renders/Master.wav".into(), 0)
            } else {
                (
                    p.tracks[i - 1].name.as_str(),
                    format!("Renders/Stems/{i:03}.wav"),
                    1,
                )
            };
            let guid = id();
            writeln!(
                r,
                "<TRACK {guid}\nNAME {}\nTRACKID {guid}\nVOLPAN 1 0 -1 -1 1\nMUTESOLO {mute} 0 0\nNCHAN 2\nMAINSEND 1 0\n<ITEM\nPOSITION 0\nLENGTH {length:.15}\nLOOP 0\nFADEIN 0 0 0 1 0 0 0\nFADEOUT 0 0 0 1 0 0 0\nIGUID {}\nNAME {}\nVOLPAN 1 0 1 -1\nGUID {}\n<SOURCE WAVE\nFILE {}\n>\n>\n>",
                quote(name),
                id(),
                quote(name),
                id(),
                quote(&path)
            )?;
        }
        r.push_str(">\n");
        fs::write(dir.join("SoundProject.rpp"), r)?;
        return Ok(());
    }
    effects(&mut r, "MASTERFXLIST", &p.master, rate, os)?;
    // REAPER folders use depth deltas rather than parent GUIDs. Preserve
    // sibling order while remapping receive indices into depth-first order.
    fn visit(p: &Project, parent: Option<&str>, level: i32, order: &mut Vec<(usize, i32)>) {
        for (i, t) in p
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.parent.as_deref() == parent)
        {
            order.push((i, level));
            visit(p, Some(&t.id), level + 1, order);
        }
    }
    let mut order = vec![];
    visit(p, None, 0, &mut order);
    let mut index = vec![0; order.len()];
    for (j, (i, _)) in order.iter().enumerate() {
        index[*i] = j;
    }
    for (j, &(i, depth)) in order.iter().enumerate() {
        let t = &p.tracks[i];
        let change = order.get(j + 1).map_or(0, |x| x.1) - depth;
        let ports = if g.edges.iter().any(|e| e.to == i && e.key) {
            4
        } else {
            2
        };
        writeln!(
            r,
            "<TRACK {}\nNAME {}\nTRACKID {}\nPEAKCOL {}\nVOLPAN {} {} -1 -1 1\nMUTESOLO {} {} 0\nNCHAN {ports}\nFX 1\nMAINSEND {} 0",
            t.guid,
            quote(&t.name),
            t.guid,
            t.color.map_or(0, |c| c & 0xffffff | 0x1000000),
            if t.volume_envelope.is_empty() {
                gain(t.gain_db)
            } else {
                1.
            },
            if t.pan_envelope.is_empty() { t.pan } else { 0. },
            u8::from(t.mute),
            u8::from(t.solo),
            1
        )?;
        writeln!(
            r,
            "ISBUS {} {change}",
            if change > 0 {
                1
            } else if change < 0 {
                2
            } else {
                0
            }
        )?;
        for e in g.edges.iter().filter(|e| e.to == i && !e.parent) {
            writeln!(
                r,
                "AUXRECV {} {} {} 0 0 0 0 0 {} -1 0 -1 \"\"",
                index[e.from],
                match e.tap {
                    Tap::PreFx => 1,
                    Tap::PreFader => 3,
                    Tap::PostFader => 0,
                },
                e.level,
                if e.key { 2 } else { 0 }
            )?;
        }
        for (tag, points, init) in [
            ("VOLENV2", &t.volume_envelope, t.gain_db),
            ("PANENV2", &t.pan_envelope, t.pan),
        ] {
            if points.is_empty() {
                continue;
            }
            let value = |x: f64| if tag == "VOLENV2" { gain(x) } else { -x };
            writeln!(
                r,
                "<{tag}\nEGUID {}\nACT 1 -1\nVIS 1 1 1\nARM 1\nDEFSHAPE 0 -1 -1",
                id()
            )?;
            if points[0][0] > 0. {
                writeln!(r, "PT 0 {} 1", value(init))?;
            }
            for [frame, x] in points {
                writeln!(r, "PT {:.15} {} 0", *frame / rate as f64, value(*x))?;
            }
            r.push_str(">\n");
        }
        effects(&mut r, "FXCHAIN", &t.effects, rate, os)?;
        for (it, choices) in t.items.iter().zip(&clips[i]) {
            writeln!(
                r,
                "<ITEM\nPOSITION {:.15}\nLENGTH {:.15}\nSNAPOFFS {:.15}\nLOOP 0\nALLTAKES 0\nFADEIN 0 {:.15} 0 1 0 0 0\nFADEOUT 0 {:.15} 0 1 0 0 0\nMUTE {} 0\nIGUID {}",
                sec(it.position),
                sec(it.length.unwrap()),
                sec(it.snap_offset),
                sec(it.fade_in),
                sec(it.fade_out),
                u8::from(it.mute),
                it.guid
            )?;
            for (j, clip) in choices.iter().enumerate() {
                let a = &clip.take;
                if j != 0 {
                    writeln!(r, "TAKE{}", if clip.active { " SEL" } else { "" })?;
                }
                writeln!(
                    r,
                    "NAME {}",
                    quote(if a.name.is_empty() { &t.name } else { &a.name })
                )?;
                if j == 0 {
                    writeln!(
                        r,
                        "VOLPAN {} {} {} -1",
                        gain(it.gain_db),
                        a.pan,
                        gain(a.gain_db)
                    )?;
                } else {
                    writeln!(r, "TAKEVOLPAN {} {} -1", a.pan, gain(a.gain_db))?;
                }
                writeln!(
                    r,
                    "SOFFS {:.15}\nPLAYRATE 1 1 0 -1 0 0.0025\nCHANMODE 0\nGUID {}\n<SOURCE WAVE\nFILE {}\n>",
                    sec(a.offset_frames),
                    a.guid,
                    quote(&clip.path)
                )?;
                effects(&mut r, "TAKEFX", &a.effects, rate, os)?;
            }
            r.push_str(">\n");
        }
        r.push_str(">\n");
    }
    r.push_str(">\n");
    fs::write(dir.join("SoundProject.rpp"), r)?;
    Ok(())
}
