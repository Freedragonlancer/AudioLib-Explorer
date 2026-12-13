// crates/audiolib-render/src/project.rs
//! Resolve and compile a cycle-free timeline with a single output per routing edge.
use super::*;
use std::collections::{HashMap, HashSet, VecDeque};
#[derive(Clone)]
pub(crate) struct Edge {
    pub from: usize,
    pub to: usize,
    pub tap: Tap,
    pub level: f64,
    pub key: bool,
    pub parent: bool,
}
pub(crate) struct Graph {
    pub switches: bool,
    pub order: Vec<usize>,
    pub edges: Vec<Edge>,
    pub enabled: Vec<bool>,
}
fn level(db: f64, pan: f64) -> Result<()> {
    ensure!(
        (-160.0..=36.).contains(&db) && (-1.0..=1.).contains(&pan),
        "invalid gain or pan"
    );
    Ok(())
}
// Resolve anchors before calculating the common extent. Varispeed points
// are on the output clock; integrate the same source increments as convert().
pub fn anchors(p: &mut Project, provider: &mut dyn Provider, check: &Check) -> Result<()> {
    for track in &mut p.tracks {
        for item in &mut track.items {
            let Some(a) = item.anchor.take() else {
                continue;
            };
            let take = item
                .takes
                .get(item.active_take)
                .context("INVALID_INPUT: missing active take")?;
            let s = Source::open(&take.input, provider)?;
            ensure!(
                a.source_frame >= s.start && a.source_frame - s.start < s.frames as u64,
                "INVALID_INPUT: anchor outside source"
            );
            let mut at = (a.source_frame - s.start) as f64;
            for fx in take.effects.iter().filter(|v| v["type"] == "varispeed") {
                let (rate, pts) = speed(fx)?;
                if pts.is_empty() {
                    at /= rate;
                } else {
                    let mut pos = 0.;
                    let mut n = 0;
                    while pos < at {
                        if n % 4096 == 0 {
                            check()?;
                        }
                        ensure!(n < MAX, "anchor beyond budget");
                        let inc = audiolib_dsp::curve(&pts, n as u64, rate, true);
                        if pos + inc >= at {
                            at = n as f64 + (at - pos) / inc;
                            break;
                        }
                        pos += inc;
                        n += 1;
                    }
                }
            }
            let mapped = (at * p.sample_rate as f64 / s.rate as f64).round() as usize;
            item.snap_offset = mapped
                .checked_sub(take.offset_frames)
                .context("INVALID_INPUT: anchor before slip offset")?;
            item.position = a
                .project_frame
                .checked_sub(item.snap_offset)
                .context("INVALID_INPUT: anchor would create a negative position")?;
        }
    }
    Ok(())
}
fn envelope(points: &[[f64; 2]], frame: usize, init: f64) -> f64 {
    let f = frame as f64;
    let i = points.partition_point(|a| a[0] <= f);
    if i == 0 {
        return init;
    }
    let [t, a] = points[i - 1];
    let Some(&[u, b]) = points.get(i) else {
        return a;
    };
    a + (b - a) * (f - t) / (u - t)
}
fn graph(p: &Project, os: usize) -> Result<Graph> {
    ensure!(
        p.version == 1
            && (8000..=384000).contains(&p.sample_rate)
            && matches!(p.channels, 1 | 2)
            && (1..=128).contains(&p.tracks.len()),
        "invalid project version, format or track count"
    );
    let mut switches = false;
    let mut ids = HashMap::new();
    for (i, t) in p.tracks.iter().enumerate() {
        ensure!(
            !t.id.is_empty() && ids.insert(&t.id, i).is_none(),
            "missing or duplicate track id"
        );
        level(t.gain_db, t.pan)?;
        for (points, min, max) in [(&t.volume_envelope, -160., 12.), (&t.pan_envelope, -1., 1.)] {
            ensure!(
                points.windows(2).all(|p| p[0][0] < p[1][0])
                    && points.iter().all(|[t, x]| *t >= 0.
                        && *t <= MAX as f64
                        && t.fract() == 0.
                        && (min..=max).contains(x)),
                "invalid track envelope"
            );
        }
        switches |= compile(&t.effects, p.sample_rate, os, false)?;
        for it in &t.items {
            ensure!(
                it.active_take < it.takes.len()
                    && it.position < MAX
                    && it.length.is_none_or(|n| n > 0 && n <= MAX),
                "invalid Item bounds or Take"
            );
            level(it.gain_db, 0.)?;
            for take in &it.takes {
                level(take.gain_db, take.pan)?;
                take.input.validate()?;
                switches |= compile(&take.effects, p.sample_rate, os, true)?;
            }
        }
    }
    switches |= compile(&p.master, p.sample_rate, os, false)?;
    ensure!(
        p.master
            .iter()
            .all(|e| Settings::parse(e, p.sample_rate, os).is_ok_and(|s| !s.needs_key())),
        "route master sidechain processing through a group"
    );
    for m in &p.markers {
        ensure!(
            m.end_frame.is_none_or(|end| end > m.frame),
            "invalid region"
        );
    }
    let mut edges = vec![];
    let n = ids.len();
    let mut deps = vec![0; n];
    let mut enabled = vec![!p.tracks.iter().any(|t| t.solo); n];
    for (i, t) in p.tracks.iter().enumerate() {
        let to = t
            .parent
            .as_ref()
            .map(|id| ids.get(id).copied().context("missing parent"))
            .transpose()?
            .unwrap_or(n);
        edges.push(Edge {
            from: i,
            to,
            tap: Tap::PostFader,
            level: 1.,
            key: false,
            parent: true,
        });
        for send in &t.sends {
            level(send.gain_db, 0.)?;
            edges.push(Edge {
                from: i,
                to: *ids.get(&send.to).context("unknown send destination")?,
                tap: send.tap.clone(),
                level: gain(send.gain_db),
                key: send.sidechain,
                parent: false,
            });
        }
        enabled[i] |= t.solo;
    }
    for e in &edges {
        if e.to < n {
            deps[e.to] += 1;
        }
    }
    for (i, t) in p.tracks.iter().enumerate() {
        ensure!(
            t.effects
                .iter()
                .all(|e| Settings::parse(e, p.sample_rate, os).is_ok_and(|s| !s.needs_key()))
                || edges.iter().any(|e| e.to == i && e.key),
            "missing sidechain route"
        );
    }
    let mut ready: VecDeque<_> = (0..n).filter(|&i| deps[i] == 0).collect();
    let mut order = vec![];
    while let Some(i) = ready.pop_front() {
        order.push(i);
        for e in edges.iter().filter(|e| e.from == i && e.to < n) {
            deps[e.to] -= 1;
            if deps[e.to] == 0 {
                ready.push_back(e.to);
            }
        }
    }
    ensure!(
        order.len() == n,
        "routing cycle (including sends/sidechains)"
    );
    for &i in order.iter().rev() {
        for e in edges.iter().filter(|e| e.to == i) {
            enabled[e.from] |= enabled[i];
        }
    }
    for &i in &order {
        for e in edges.iter().filter(|e| e.from == i && e.to < n) {
            enabled[e.to] |= enabled[i];
        }
    }
    Ok(Graph {
        switches,
        order,
        edges,
        enabled,
    })
}
fn pan(x: &mut Frame, db: f64, p: f64) {
    balance(x, gain(db), p)
}
fn balance(x: &mut Frame, g: f64, p: f64) {
    x[0] *= g * (1. - p.max(0.));
    x[1] *= g * (1. + p.min(0.));
}
fn take_data(t: &Take, src: &mut Source, os: usize, check: &Check) -> Result<(Vec<Frame>, usize)> {
    let mut a = src.read(check)?;
    let count = t.effects.iter().take_while(|e| offline(e)).count();
    for e in &t.effects[..count] {
        apply(&mut a, e, src.rate, src.channels, os, check)?;
    }
    ensure!(!a.is_empty(), "empty take");
    Ok((a, count))
}
pub fn validate(
    p: &Project,
    provider: &mut dyn Provider,
    os: usize,
    check: &Check,
) -> Result<Value> {
    let g = graph(p, os)?;
    let mut frames = 0;
    for t in &p.tracks {
        for it in &t.items {
            for (i, take) in it.takes.iter().enumerate() {
                check()?;
                let mut src = Source::open(&take.input, provider)?;
                ensure!(src.frames <= MAX, "selection exceeds in-memory edit limit");
                let len = if take.effects.first().is_some_and(offline) {
                    take_data(take, &mut src, os, check)?.0.len()
                } else {
                    src.frames
                };
                let length = (len as f64 * p.sample_rate as f64 / src.rate as f64).round() as usize;
                ensure!(
                    length <= MAX && length > take.offset_frames,
                    "take length or offset out of bounds"
                );
                if it.active_take == i {
                    let n = it.length.unwrap_or(length - take.offset_frames);
                    ensure!(
                        it.fade_in <= n && it.fade_out <= n && it.snap_offset <= n,
                        "invalid item fade or snap offset"
                    );
                    frames = frames.max(
                        it.position
                            .saturating_add(it.length.unwrap_or(length - take.offset_frames)),
                    );
                }
            }
        }
    }
    ensure!(
        p.frames.is_none_or(|n| n >= frames),
        "project.frames would truncate an Item"
    );
    let frames = p.frames.unwrap_or(frames);
    ensure!(
        frames > 0 && frames <= MAX && frames.saturating_mul(p.tracks.len() + 1) <= 67_108_864,
        "project exceeds frame budget"
    );
    provider.verify()?;
    Ok(
        json!({"valid":true,"frames":frames,"working_rate":p.sample_rate as usize*os,"offline_switches":g.switches,"routing_order":g.order,"estimated_mix_bytes":frames*(p.tracks.len()+1)*16}),
    )
}
pub struct Clip {
    pub path: String,
    pub active: bool,
    pub take: Take,
}
pub type Clips = Vec<Vec<Vec<Clip>>>;
fn identity(s: &mut String, ids: &mut HashSet<uuid::Uuid>) -> Result<()> {
    let id = if s.is_empty() {
        uuid::Uuid::new_v4()
    } else {
        uuid::Uuid::parse_str(s)?
    };
    ensure!(ids.insert(id), "duplicate GUID");
    *s = id.braced().to_string();
    Ok(())
}
pub fn assign_guids(p: &mut Project) -> Result<()> {
    let mut ids = HashSet::new();
    for track in &mut p.tracks {
        identity(&mut track.guid, &mut ids)?;
        for item in &mut track.items {
            identity(&mut item.guid, &mut ids)?;
            for take in &mut item.takes {
                identity(&mut take.guid, &mut ids)?;
            }
        }
    }
    Ok(())
}
pub fn render(
    mut p: Project,
    provider: &mut dyn Provider,
    dir: &Path,
    os: usize,
    out: &Output,
    rpp: bool,
    check: &Check,
) -> Result<Value> {
    p.oversampling = Some(os);
    p.attenuation_db = out.attenuation_db;
    let report = validate(&p, provider, os, check)?;
    let frames = report["frames"].as_u64().unwrap() as usize;
    let fs = p.sample_rate;
    let g = graph(&p, os)?;
    let print = rpp && g.switches;
    for d in ["Media/Source", "Media/Processed", "Reports", "Renders"] {
        fs::create_dir_all(dir.join(d))?;
    }
    if out.stems || print {
        fs::create_dir(dir.join("Renders/Stems"))?;
    }
    let mut clips: Clips = vec![];
    let mut origin = vec![];
    let mut tracks = Vec::new();
    for t in &mut p.tracks {
        if t.name.is_empty() {
            t.name = t.id.clone();
        }
        let mut track = vec![[0.; 2]; frames];
        let mut items = vec![];
        for it in &mut t.items {
            let mut choices = vec![];
            for (i, take) in it.takes.iter_mut().enumerate() {
                let mut source = Source::open(&take.input, provider)?;
                let mut a = source.read(check)?;
                let rawpath = format!(
                    "Media/Source/{}",
                    io::media(
                        &dir.join("Media/Source"),
                        &a,
                        source.rate,
                        source.channels,
                        check
                    )?
                );
                origin.push(json!({"take":take.guid,"source":take.input.asset_ref,"source_start":source.start,"frames":source.frames,"media":rawpath}));
                take.input = Media {
                    path: Some(rawpath.clone().into()),
                    ..Default::default()
                };
                let edits = take.effects.iter().take_while(|e| offline(e)).count();
                let mut live = take.clone();
                live.effects = take.effects[edits..].to_vec();
                let active = i == it.active_take;
                // Bounce and host must feed the same samples to live FX. In
                // particular, a second SRC can change pitch analysis phases.
                for e in &take.effects[..edits] {
                    apply(&mut a, e, source.rate, source.channels, os, check)?;
                }
                let convert = source.rate != fs && (active || rpp);
                if convert {
                    a = audiolib_dsp::convert(&a, (source.rate, fs), 1., &[], os, MAX, check)?;
                }
                let path = if edits > 0 || (convert && rpp) {
                    let mut dry = take.clone();
                    dry.effects.clear();
                    dry.name = format!("{} [Source]", dry.name);
                    dry.offset_frames = 0;
                    dry.guid = uuid::Uuid::new_v4().braced().to_string();
                    choices.push(Clip {
                        path: rawpath,
                        active: false,
                        take: dry,
                    });
                    format!(
                        "Media/Processed/{}",
                        io::media(
                            &dir.join("Media/Processed"),
                            &a,
                            if convert { fs } else { source.rate },
                            source.channels,
                            check
                        )?
                    )
                } else {
                    rawpath
                };
                if active {
                    let start = take.offset_frames;
                    ensure!(start < a.len(), "take offset beyond media");
                    let n = it.length.unwrap_or(a.len() - start);
                    it.length = Some(n);
                    ensure!(
                        it.fade_in <= n && it.fade_out <= n && it.snap_offset <= n,
                        "invalid item fade or snap offset"
                    );
                    let mut block = vec![[0.; 2]; n];
                    let m = n.min(a.len() - start);
                    block[..m].copy_from_slice(&a[start..start + m]);
                    chain(&mut block, None, &live.effects, fs, os, check)?;
                    if !it.mute {
                        for (j, (x, y)) in block
                            .iter_mut()
                            .zip(track.iter_mut().skip(it.position))
                            .enumerate()
                        {
                            let fade = |i: usize, len: usize| {
                                if len == 0 {
                                    1.
                                } else {
                                    (i as f64 / len as f64).min(1.)
                                }
                            };
                            pan(x, take.gain_db + it.gain_db, take.pan);
                            let f = fade(j, it.fade_in) * fade(n - j, it.fade_out);
                            for c in 0..2 {
                                y[c] += x[c] * f;
                            }
                        }
                    }
                }
                choices.push(Clip {
                    path,
                    active,
                    take: live,
                });
                source.input.verify()?;
            }
            items.push(choices);
        }
        clips.push(items);
        tracks.push(Some(track));
    }
    let mut key: HashMap<usize, Vec<Frame>> = HashMap::new();
    let mut master = vec![[0.; 2]; frames];
    let mut stems = vec![];
    let fmt = out.format.as_deref().unwrap_or("float32");
    for &i in &g.order {
        check()?;
        let t = &p.tracks[i];
        let mut a = tracks[i].take().unwrap();
        let initial_gain = gain(t.gain_db);
        // REAPER VOLENV2 points use linear gain between the stored amplitudes.
        let levels: Vec<_> = t
            .volume_envelope
            .iter()
            .map(|&[f, db]| [f, gain(db)])
            .collect();
        if !g.enabled[i] || t.mute {
            a.fill([0.; 2]);
        }
        for tap in 0..3 {
            if tap == 1 {
                let ext = key.remove(&i);
                chain(&mut a, ext.as_deref(), &t.effects, fs, os, check)?;
            }
            if tap == 2 {
                for (frame, x) in a.iter_mut().enumerate() {
                    balance(
                        x,
                        envelope(&levels, frame, initial_gain),
                        envelope(&t.pan_envelope, frame, t.pan),
                    );
                }
            }
            for e in g.edges.iter().filter(|e| {
                e.from == i
                    && match e.tap {
                        Tap::PreFx => tap == 0,
                        Tap::PreFader => tap == 1,
                        Tap::PostFader => tap == 2,
                    }
            }) {
                let y = if e.key {
                    key.entry(e.to).or_insert_with(|| vec![[0.; 2]; frames])
                } else if e.to == tracks.len() {
                    &mut master
                } else {
                    tracks[e.to].as_mut().unwrap()
                };
                for (src, dst) in a.iter().zip(y) {
                    for c in 0..2 {
                        dst[c] += src[c] * e.level;
                    }
                }
            }
        }
        if out.stems || print {
            let path = format!("Renders/Stems/{:03}.wav", i + 1);
            let meter = io::write(&dir.join(&path), &a, fs, p.channels, "float32", check)?;
            stems.push(json!({"track":t.id,"path":path,"meter":meter,"tap":"post_fader"}));
        }
    }
    let levels = chain(&mut master, None, &p.master, fs, os, check)?;
    let last = p
        .master
        .last()
        .map(|v| Settings::parse(v, fs, os))
        .transpose()?;
    if out.attenuation_db != 0. {
        for x in &mut master {
            pan(x, out.attenuation_db, 0.);
        }
    }
    let meter = io::final_output(
        &dir.join("Renders/Master.wav"),
        fmt,
        last.as_ref(),
        check,
        |file, format| {
            Ok((
                io::write(file, &master, fs, p.channels, format, check)?,
                levels,
            ))
        },
    )?;
    fs::write(dir.join("project.json"), serde_json::to_vec_pretty(&p)?)?;
    if rpp {
        if print {
            p.frames = Some(frames);
        }
        super::rpp::write(dir, &p, &g, &clips, os, out.attenuation_db)?;
    }
    fs::write(
        dir.join("README.md"),
        if print {
            "Structural automation: SoundProject.rpp plays the rendered master. Post-fader stems are muted references. Use project.json and Media/Source to edit the DSP and render again."
        } else {
            "Media paths are relative to this directory. Master.wav is the rendered reference. Stems are post-fader and can contain routed signals. Do not sum groups twice. Install AudioLibDSP.clap for live effects. Original and offline processed Takes share one Item. Re-render from project.json using agent dsp render --project-file project.json.\n"
        },
    )?;
    Ok(
        json!({"project":"project.json","printed_automation":print,"rpp":rpp.then_some("SoundProject.rpp"),"master":"Renders/Master.wav","measurements":meter,"stems":stems,"origins":origin,"oversampling":os,"plan":report}),
    )
}
