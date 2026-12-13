// crates/audiolib-clap/src/lib.rs
//! AudioLib DSP CLAP factory. Only atomics cross the host/audio boundary.
use audiolib_dsp::{Param, Processor, Settings, TYPES, glide::Glide, params};
use clack_extensions::{audio_ports::*, latency::*, params::*, state::*, tail::*};
use clack_plugin::{
    entry::prelude::*,
    events::event_types::{ParamValueEvent, TransportFlags},
    prelude::*,
    stream::{InputStream, OutputStream},
    utils::Cookie,
};
use std::{
    cell::RefCell,
    ffi::CStr,
    fmt::Write as _,
    io::{Read, Write},
    sync::atomic::{
        AtomicBool, AtomicPtr, AtomicU32, AtomicU64,
        Ordering::{AcqRel, Acquire, Relaxed, Release},
    },
};
// Some hosts activate the default instance, restore the project state and
// immediately start bouncing. Waiting for an asynchronous restart can lose the
// first blocks. Prepare the recalled processor off the audio thread and hand
// ownership across once, before the first process call of this activation.
#[derive(Default)]
struct InitialState(AtomicPtr<Prepared>);
impl InitialState {
    fn replace(&self, state: Option<Box<Prepared>>) -> Option<Box<Prepared>> {
        let new = state.map_or(std::ptr::null_mut(), Box::into_raw);
        let old = self.0.swap(new, AcqRel);
        if old.is_null() {
            None
        } else {
            // SAFETY: Only Box::into_raw pointers are published in this private
            // slot. Swap uniquely removes the old pointer. Neither producer nor
            // consumer dereferences a published pointer before removing it.
            Some(unsafe { Box::from_raw(old) })
        }
    }
}
impl Drop for InitialState {
    fn drop(&mut self) {
        drop(self.replace(None));
    }
}
struct Prepared {
    processor: Processor,
    padding: Vec<[f64; 2]>,
    pos: usize,
    glide: Option<Glide>,
    rate: u32,
    frame: i64,
    started: bool,
}
impl Prepared {
    fn new(processor: Processor, latency: usize, rate: u32, glide: Option<Glide>) -> Box<Self> {
        let padding = vec![[0.; 2]; latency - processor.latency];
        let mut prepared = Box::new(Self {
            processor,
            padding,
            pos: 0,
            rate,
            glide,
            frame: 0,
            started: false,
        });
        if prepared.uses_recipe() {
            prepared.reset();
        }
        prepared
    }
    fn uses_recipe(&self) -> bool {
        self.glide.is_some() && self.processor.settings.values.last() == Some(&0.)
    }
    fn reset(&mut self) {
        if self.uses_recipe()
            && let Some(g) = &self.glide
        {
            g.seed(&mut self.processor.settings);
        }
        self.processor.reset();
        self.padding.fill([0.; 2]);
        self.pos = 0;
        self.frame = 0;
        self.started = false;
    }
    fn transport(&mut self, process: Process<'_>) {
        if let Some(t) = process.transport
            && t.flags.contains(TransportFlags::HAS_SECONDS_TIMELINE)
        {
            self.frame = (t.song_pos_seconds.to_float() * self.rate as f64).round() as i64;
        }
    }
    fn tick(&mut self, x: [f64; 2], side: [f64; 2]) -> [f64; 2] {
        // REAPER already timestamps downstream inserts on their input
        // timeline. A silent negative PDC prefix must not advance analysis
        // windows or transient peak subwindows before project frame zero.
        let frame = self.frame;
        self.frame = self.frame.saturating_add(1);
        if !self.started {
            if frame < 0 && x == [0.; 2] && side == [0.; 2] {
                return [0.; 2];
            }
            self.started = true;
        }
        if self.uses_recipe()
            && let Some(g) = &self.glide
        {
            self.processor
                .follow_project(g, frame.max(0) as u64, self.rate);
        }
        let y = self.processor.tick(x, side);
        if self.padding.is_empty() {
            return y;
        }
        let out = std::mem::replace(&mut self.padding[self.pos], y);
        self.pos = (self.pos + 1) % self.padding.len();
        out
    }
}
struct Factory(Vec<PluginDescriptor>);
struct Library(PluginFactoryWrapper<Factory>);
struct Fx;
struct Shared<'a> {
    host: HostSharedHandle<'a>,
    kind: &'static str,
    spec: Vec<Param>,
    values: Vec<AtomicU64>,
    latency: AtomicU32,
    restart_armed: AtomicBool,
    awaiting_audio: AtomicU32,
    initial: InitialState,
}
// Host-only selector, always last to preserve every existing DSP index.
// Recipe playback uses the saved project clock. Host mode keeps the native
// REAPER envelope editable, including for all older, curve-less projects.
const SEMITONES: usize = 5;
const GLIDE_SOURCE: usize = 8;
fn host_params(kind: &str) -> Vec<Param> {
    let mut spec = params(kind);
    if kind == "pitch_shift" {
        debug_assert_eq!(spec.len(), GLIDE_SOURCE);
        debug_assert_eq!(spec[SEMITONES].name, "semitones");
    }
    spec.push(Param {
        id: 0x474c4944,
        name: if kind == "pitch_shift" {
            "glide_source"
        } else {
            "automation_source"
        }
        .into(),
        min: 0.,
        max: 1.,
        default: 0.,
        unit: "",
        choices: &["project if present", "host"],
        structural: false,
    });
    spec
}
// CLAP state changes and activation are main-thread operations. The audio
// thread only sees a prepared private copy, never the RefCell.
struct Main<'a>(
    &'a Shared<'a>,
    HostMainThreadHandle<'a>,
    RefCell<Option<Glide>>,
    RefCell<audiolib_dsp::WaveBank>,
);
struct AudioFx<'a> {
    shared: &'a Shared<'a>,
    active: Box<Prepared>,
    // Drop the replaced instance only on main-thread deactivation.
    retired: Option<Box<Prepared>>,
    first_block: bool,
    buf: Vec<[[f64; 2]; 2]>,
}
impl Entry for Library {
    fn new(_: Option<&CStr>) -> Result<Self, EntryLoadError> {
        Ok(Self(PluginFactoryWrapper::new(Factory(
            TYPES
                .iter()
                .map(|k| {
                    PluginDescriptor::new(
                        &format!("org.audiolib.dsp.{k}"),
                        &format!("AudioLib {k}"),
                    )
                    .with_vendor("AudioLib")
                    .with_version(env!("CARGO_PKG_VERSION"))
                    .with_features([c"audio-effect", c"stereo"])
                })
                .collect(),
        ))))
    }
    fn declare_factories<'a>(&'a self, b: &mut EntryFactories<'a>) {
        b.register_factory(&self.0);
    }
}
impl PluginFactoryImpl for Factory {
    fn plugin_count(&self) -> u32 {
        self.0.len() as u32
    }
    fn plugin_descriptor(&self, i: u32) -> Option<&PluginDescriptor> {
        self.0.get(i as usize)
    }
    fn create_plugin<'a>(&'a self, host: HostInfo<'a>, id: &CStr) -> Option<PluginInstance<'a>> {
        let i = self.0.iter().position(|p| p.id() == Some(id))?;
        let kind = TYPES[i];
        Some(PluginInstance::new::<Fx>(
            host,
            &self.0[i],
            move |host| {
                let spec = host_params(kind);
                let values = spec
                    .iter()
                    .map(|p| AtomicU64::new(p.default.to_bits()))
                    .collect();
                Ok(Shared {
                    host,
                    kind,
                    spec,
                    values,
                    latency: AtomicU32::new(0),
                    restart_armed: AtomicBool::new(false),
                    awaiting_audio: AtomicU32::new(0),
                    initial: InitialState::default(),
                })
            },
            |host, s| Ok(Main(s, host, RefCell::default(), RefCell::default())),
        ))
    }
}
impl Plugin for Fx {
    type Shared<'a> = Shared<'a>;
    type MainThread<'a> = Main<'a>;
    type AudioProcessor<'a> = AudioFx<'a>;
    fn declare_extensions(b: &mut PluginExtensions<Self>, _: Option<&Shared>) {
        b.register::<PluginAudioPorts>()
            .register::<PluginParams>()
            .register::<PluginLatency>()
            .register::<PluginTail>()
            .register::<PluginState>();
    }
}
impl<'a> PluginShared<'a> for Shared<'a> {}
impl<'a> PluginMainThread<'a, Shared<'a>> for Main<'a> {}
impl Shared<'_> {
    fn index(&self, id: ClapId) -> Option<usize> {
        self.spec.iter().position(|p| p.id == id.get())
    }
    fn value(&self, i: usize) -> f64 {
        f64::from_bits(self.values[i].load(Relaxed))
    }
    fn set(&self, i: usize, mut x: f64) {
        let p = &self.spec[i];
        if p.name == "oversampling" {
            x = if x < 6. { 4. } else { 8. };
        }
        if p.name.ends_with("slope_db_oct") {
            x = (x / 6.).round() * 6.;
        }
        if !p.valid(x, 384000) {
            return;
        }
        let linear_eq = matches!(self.kind, "filter" | "eq")
            && i > 5
            && self
                .spec
                .iter()
                .position(|p| p.name == "phase")
                .is_some_and(|j| self.value(j) == 1. && i > j);
        // State restoration normally precedes activation. A queued restart at
        // that point can reset already-running delay lines mid-bounce. Request
        // at most one restart per active instance, even for a full state load.
        if self.values[i].swap(x.to_bits(), Relaxed) != x.to_bits()
            && (p.structural || linear_eq)
            && self.restart_armed.swap(false, Relaxed)
        {
            self.host.request_restart();
        }
    }
    fn event(&self, event: &UnknownEvent) -> Option<usize> {
        let e = event.as_event::<ParamValueEvent>()?;
        let i = self.index(e.param_id()?)?;
        self.set(i, e.value());
        Some(i)
    }
    fn settings(&self) -> Settings {
        Settings {
            kind: self.kind.into(),
            specs: self.spec.clone(),
            values: (0..self.spec.len()).map(|i| self.value(i)).collect(),
            automation: vec![],
            xy: Default::default(),
        }
    }
}
impl PluginStateImpl for Main<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        let mut settings = self.0.settings();
        settings.xy = self.3.borrow().clone();
        let state = match self.2.borrow().as_ref() {
            Some(g) => g
                .encode(&settings)
                .map_err(|_| PluginError::Message("project state too large"))?,
            None => settings.state(),
        };
        output.write_all(&state)?;
        Ok(())
    }
    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        let mut bytes = Vec::new();
        input.take(65537).read_to_end(&mut bytes)?;
        let mut s = self.0.settings();
        let glide = Glide::restore(&mut s, &bytes)
            .map_err(|_| PluginError::Message("invalid DSP state"))?;
        let rate = self.0.awaiting_audio.load(Acquire);
        if rate != 0 {
            let latency = self.0.latency.load(Relaxed) as usize;
            let engine = Processor::new(s.clone(), rate)
                .map_err(|_| PluginError::Message("invalid saved configuration for host rate"))?;
            if engine.latency <= latency {
                drop(self.0.initial.replace(Some(Prepared::new(
                    engine,
                    latency,
                    rate,
                    glide.clone(),
                ))));
                // If a simultaneous first callback already took this processor
                // it owns it. Otherwise withdraw a late offer and use the normal
                // host restart path for structural changes.
                if self.0.awaiting_audio.load(Acquire) != 0
                    || self.0.initial.replace(None).is_none()
                {
                    self.2.replace(glide);
                    self.3.replace(s.xy);
                    for (dst, x) in self.0.values.iter().zip(s.values) {
                        dst.store(x.to_bits(), Release);
                    }
                    return Ok(());
                }
            }
        }
        let changed = glide.is_some() || self.2.borrow().is_some() || *self.3.borrow() != s.xy;
        self.3.replace(s.xy);
        self.2.replace(glide);
        for (i, x) in s.values.into_iter().enumerate() {
            self.0.set(i, x);
        }
        if changed && self.0.restart_armed.swap(false, Relaxed) {
            self.0.host.request_restart();
        }
        Ok(())
    }
}
impl PluginAudioPortsImpl for Main<'_> {
    fn count(&self, input: bool) -> u32 {
        1 + u32::from(input && self.0.spec.iter().any(|p| p.name == "sidechain"))
    }
    fn get(&self, i: u32, input: bool, w: &mut AudioPortInfoWriter) {
        if i >= PluginAudioPortsImpl::count(self, input) {
            return;
        }
        w.set(&AudioPortInfo {
            id: ClapId::new(i),
            name: if i == 0 { b"Main" } else { b"Sidechain" },
            channel_count: 2,
            port_type: Some(AudioPortType::STEREO),
            flags: AudioPortFlags::SUPPORTS_64BITS
                | AudioPortFlags::PREFERS_64BITS
                | AudioPortFlags::REQUIRES_COMMON_SAMPLE_SIZE
                | if i == 0 {
                    AudioPortFlags::IS_MAIN
                } else {
                    AudioPortFlags::empty()
                },
            in_place_pair: None,
        })
    }
}
impl PluginLatencyImpl for Main<'_> {
    fn get(&self) -> u32 {
        self.0.latency.load(Relaxed)
    }
}
impl PluginTailImpl for AudioFx<'_> {
    fn get(&self) -> TailLength {
        TailLength::Finite(
            self.shared.latency.load(Relaxed) + self.active.processor.tail_frames() as u32,
        )
    }
}
impl PluginMainThreadParams for Main<'_> {
    fn count(&self) -> u32 {
        self.0.spec.len() as u32
    }
    fn get_info(&self, i: u32, w: &mut ParamInfoWriter) {
        let Some(p) = self.0.spec.get(i as usize) else {
            return;
        };
        let mut flags = if p.structural {
            ParamInfoFlags::empty()
        } else {
            ParamInfoFlags::IS_AUTOMATABLE
        };
        if !p.choices.is_empty() || matches!(p.name.as_str(), "bands" | "oversampling" | "stages") {
            flags |= ParamInfoFlags::IS_STEPPED;
        }
        if i == 0 {
            flags |= ParamInfoFlags::IS_BYPASS;
        }
        w.set(&ParamInfo {
            id: ClapId::new(p.id),
            name: p.name.as_bytes(),
            module: b"",
            cookie: Cookie::empty(),
            flags,
            min_value: p.min,
            max_value: p.max,
            default_value: p.default,
        });
    }
    fn get_value(&self, id: ClapId) -> Option<f64> {
        Some(self.0.value(self.0.index(id)?))
    }
    fn value_to_text(&self, id: ClapId, x: f64, w: &mut ParamDisplayWriter) -> std::fmt::Result {
        let p = &self.0.spec[self.0.index(id).ok_or(std::fmt::Error)?];
        if let Some(name) = p.choices.get(x as usize) {
            write!(w, "{name}")
        } else {
            write!(w, "{x:.3} {}", p.unit)
        }
    }
    fn text_to_value(&self, id: ClapId, t: &CStr) -> Option<f64> {
        let t = t.to_str().ok()?;
        let p = &self.0.spec[self.0.index(id)?];
        p.choices
            .iter()
            .position(|v| *v == t)
            .map(|i| i as f64)
            .or_else(|| t.split_whitespace().next()?.parse().ok())
    }
    fn flush(&self, events: &InputEvents, _: &mut OutputEvents) {
        for e in events {
            self.0.event(e);
        }
    }
}
impl PluginAudioProcessorParams for AudioFx<'_> {
    fn flush(&mut self, events: &InputEvents, _: &mut OutputEvents) {
        for e in events {
            self.shared.event(e);
        }
    }
}
impl<'a> PluginAudioProcessor<'a, Shared<'a>, Main<'a>> for AudioFx<'a> {
    fn activate(
        _: HostAudioProcessorHandle<'a>,
        main: &Main<'a>,
        s: &'a Shared<'a>,
        config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        let mut settings = s.settings();
        settings.xy = main.3.borrow().clone();
        let processor = Processor::new(settings, config.sample_rate.round() as u32)
            .map_err(|_| PluginError::Message("invalid effect configuration"))?;
        let latency = processor.host_latency() as u32;
        if s.latency.swap(latency, Relaxed) != latency
            && let Some(ext) = s.host.get_extension::<HostLatency>()
        {
            ext.changed(&main.1);
        }
        s.restart_armed.store(true, Relaxed);
        s.awaiting_audio
            .store(config.sample_rate.round() as u32, Release);
        Ok(Self {
            shared: s,
            active: Prepared::new(
                processor,
                latency as usize,
                config.sample_rate.round() as u32,
                main.2.borrow().clone(),
            ),
            retired: None,
            first_block: true,
            buf: vec![[[0.; 2]; 2]; config.max_frames_count as usize],
        })
    }
    fn deactivate(self, _: &Main<'a>) {
        self.shared.restart_armed.store(false, Relaxed);
        self.shared.awaiting_audio.store(0, Release);
        drop(self.shared.initial.replace(None));
    }
    fn reset(&mut self) {
        self.active.reset();
    }
    fn process(
        &mut self,
        process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        let n = audio.frames_count() as usize;
        if self.first_block && n > 0 {
            self.first_block = false;
            self.shared.awaiting_audio.store(0, Release);
            if let Some(recalled) = self.shared.initial.replace(None) {
                self.retired = Some(std::mem::replace(&mut self.active, recalled));
            }
        }
        self.active.transport(process);
        let Some(b) = self.buf.get_mut(..n) else {
            return Err(PluginError::Message("unexpected block size"));
        };
        b.fill([[0.; 2]; 2]);
        for port in 0..2 {
            if let Some(a) = audio.input_port(port) {
                macro_rules! read {
                    ($channels:expr) => {
                        for c in 0..2 {
                            if let Some(ch) = $channels.channel(c) {
                                for (x, v) in b.iter_mut().zip(ch) {
                                    x[port][c as usize] = f64::from(*v);
                                }
                            }
                        }
                    };
                }
                match a.channels()? {
                    SampleType::F32(ch) => read!(ch),
                    SampleType::F64(ch) => read!(ch),
                    _ => return Err(PluginError::Message("ambiguous audio format")),
                }
            }
        }
        for i in 0..self.shared.values.len() {
            let x = self.shared.value(i);
            if x != self.active.processor.settings.values[i] {
                self.active.processor.set(i, x);
            }
        }
        let mut events = events.input.iter().peekable();
        for (j, x) in b.iter_mut().enumerate() {
            while events.peek().is_some_and(|e| e.header().time() <= j as u32) {
                if let Some(i) = self.shared.event(events.next().unwrap()) {
                    self.active.processor.set(i, self.shared.value(i));
                }
            }
            x[0] = self.active.tick(x[0], x[1]);
        }
        if let Some(mut a) = audio.output_port(0) {
            macro_rules! write_audio {
                ($channels:expr,$t:ty) => {
                    for c in 0..2 {
                        if let Some(ch) = $channels.channel_mut(c) {
                            for (x, v) in b.iter().zip(ch) {
                                *v = x[0][c as usize] as $t;
                            }
                        }
                    }
                };
            }
            match a.channels()? {
                SampleType::F32(mut ch) => write_audio!(ch, f32),
                SampleType::F64(mut ch) => write_audio!(ch, f64),
                _ => return Err(PluginError::Message("ambiguous audio format")),
            }
        }
        Ok(ProcessStatus::Continue)
    }
}
clack_export_entry!(Library);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn project_pitch_survives_pdc_block_events_and_state_recall() {
        let rate = 8000;
        let job = json!({"type":"pitch_shift","semitones":4,"automation":{"semitones":[
            {"frame":303,"value":4,"shape":"smooth"},{"frame":3001,"value":-9},
            {"frame":4673,"value":-4,"shape":"step"},{"frame":5900,"value":1}
        ]}});
        let recipe = Settings::parse(&job, rate, 4).unwrap();
        let curve = Glide::from_settings(&recipe, rate).unwrap();
        let state = curve.encode(&recipe).unwrap();
        let mut settings = Settings::parse(&json!({"type":"pitch_shift"}), rate, 4).unwrap();
        settings.specs = host_params("pitch_shift");
        settings.values.push(0.);
        let restored = Glide::restore(&mut settings, &state).unwrap().unwrap();
        assert_eq!(restored.value(6002, 16000), -9.);
        // A resaved project may hold the last envelope event, not the
        // initial semitone value. The smoothing seed must survive this.
        settings.values[SEMITONES] = -9.;
        let saved = restored.encode(&settings).unwrap();
        let restored = Glide::restore(&mut settings, &saved).unwrap();
        let p = Processor::new(settings.clone(), rate).unwrap();
        let latency = p.host_latency();
        let mut host = Prepared::new(p, latency, rate, restored);
        let audio: Vec<_> = (0..6400)
            .map(|i| {
                let v = (i as f64 * 0.045).sin() * 0.25;
                [v, -v * 0.7]
            })
            .collect();
        let mut expected = audio.clone();
        Processor::new(recipe.clone(), rate)
            .unwrap()
            .apply(&mut expected, None, &|| Ok(()))
            .unwrap();
        assert!(expected.iter().any(|x| x[0].abs() > 0.01));
        for block in [127, 1024] {
            host.reset();
            host.frame = -224;
            for _ in 0..224 {
                assert_eq!(host.tick([0.; 2], [0.; 2]), [0.; 2]);
            }
            for i in 0..audio.len() + latency {
                if i % block == 0 || i % block == block - 1 {
                    host.processor.set(SEMITONES, -2.);
                }
                let x = host.tick(audio.get(i).copied().unwrap_or_default(), [0.; 2]);
                if i >= latency {
                    assert_eq!(x, expected[i - latency], "block {block} frame {i}");
                }
            }
        }
        host.processor.set(GLIDE_SOURCE, 1.);
        host.processor.set(SEMITONES, 7.);
        host.tick([0.; 2], [0.; 2]);
        assert_eq!(host.processor.settings.values[SEMITONES], 7.);
        assert!(
            Glide::restore(&mut settings, &recipe.state())
                .unwrap()
                .is_none()
        );
        for cut in [0, 4, 20, state.len() - 1] {
            assert!(Glide::restore(&mut settings, &state[..cut]).is_err());
        }
        let mut invalid = state;
        *invalid.last_mut().unwrap() = 9;
        assert!(Glide::restore(&mut settings, &invalid).is_err());
    }

    #[test]
    fn track_morph_and_gain_survive_block_events_and_resave() {
        let rate = 16000;
        for job in [
            json!({"type":"multiband_saturator","preset":"prism_fold","sidechain":"external",
              "automation":{"band2.tone_db":[{"frame":0,"value":-2},{"frame":1400,"value":4}],
              "band2.curve_mix":[{"frame":0,"value":0.15,"shape":"smooth"},{"frame":2100,"value":0.92}]}}),
            json!({"type":"envelope","automation":{"pan":[{"frame":0,"value":-0.5},{"frame":1550,"value":0.7}],
                "volume_db":[{"frame":0,"value":-15},{"frame":1800,"value":-1}]}}),
        ] {
            let recipe = Settings::parse(&job, rate, 8).unwrap();
            let project = Glide::from_settings(&recipe, rate).unwrap();
            let mut s = Settings::parse(&json!({"type":recipe.kind}), rate, 4).unwrap();
            s.specs = host_params(&recipe.kind);
            s.values.push(0.);
            let state = project.encode(&recipe).unwrap();
            let loaded = Glide::restore(&mut s, &state).unwrap().unwrap();
            let lane = recipe.automation[0].0;
            s.values[lane] = 0.9;
            let saved = loaded.encode(&s).unwrap();
            let loaded = Glide::restore(&mut s, &saved).unwrap();
            let p = Processor::new(s, rate).unwrap();
            let latency = p.host_latency();
            let mut host = Prepared::new(p, latency, rate, loaded);
            let input: Vec<_> = (0..3500)
                .map(|i| [(i as f64 * 0.42).sin() * 0.3; 2])
                .collect();
            let mut expected = input.clone();
            let key = vec![[0.3, -0.1]; input.len()];
            Processor::new(recipe, rate)
                .unwrap()
                .apply(&mut expected, Some(&key), &|| Ok(()))
                .unwrap();
            host.frame = -123;
            for _ in 0..123 {
                host.tick([0.; 2], [0.; 2]);
            }
            for i in 0..input.len() + latency {
                if i % 509 == 0 {
                    host.processor.set(lane, 0.5);
                }
                let y = host.tick(
                    input.get(i).copied().unwrap_or_default(),
                    key.get(i).copied().unwrap_or_default(),
                );
                if i >= latency {
                    assert_eq!(y, expected[i - latency], "frame {i}");
                }
            }
        }
    }

    #[test]
    fn every_host_parameter_bank_matches_the_offline_insert() {
        // Use the real host-only selector. Testing the smaller CLI parameter
        // bank on both sides masks positional reads past an effect's controls.
        let rate = 48000;
        for kind in TYPES {
            let mut job = json!({"type":kind});
            match kind {
                "eq" => job["band1.gain_db"] = json!(6),
                "saturator" => job["drive_db"] = json!(17),
                "pitch_shift" => job["semitones"] = json!(3),
                "multiband_transient_shaper" => job["preset"] = json!("drum_punch"),
                "envelope" => job["volume_db"] = json!(-3),
                _ => {}
            }
            let s = Settings::parse(&job, rate, 4).unwrap();
            let mut restored = Settings::parse(&json!({"type":kind}), rate, 4).unwrap();
            restored.specs = host_params(kind);
            restored.values.push(0.);
            restored.load_state(&s.state()).unwrap();
            let p = Processor::new(restored, rate).unwrap();
            let latency = p.host_latency();
            let mut host = Prepared::new(p, latency, rate, None);
            let mut reference: Vec<_> = (0..4096)
                .map(|i| {
                    let x = 0.8 * (i as f64 * 0.21).sin();
                    [x, -0.68 * x]
                })
                .collect();
            let input = reference.clone();
            Processor::new(s, rate)
                .unwrap()
                .apply(&mut reference, None, &|| Ok(()))
                .unwrap();
            let mut diff = 0f64;
            for i in 0..latency + input.len() {
                let y = host.tick(input.get(i).copied().unwrap_or_default(), [0.; 2]);
                if i >= latency {
                    for (a, b) in y.iter().zip(reference[i - latency]) {
                        diff = diff.max((a - b).abs());
                    }
                }
            }
            assert!(diff < 1e-12, "{kind} peak difference {diff}");
        }
    }

    #[test]
    fn activation_before_state_recall_matches_offline_from_frame_zero() {
        for (rate, job) in [
            (44100, json!({"type":"soft_clipper","preset":"drum_bus"})),
            (48000, json!({"type":"envelope","pan":0.25,"volume_db":-4})),
            (
                48000,
                json!({"type":"multiband_saturator","preset":"prism_fold"}),
            ),
            (
                48000,
                json!({"type":"multiband_saturator","preset":"valve_xy"}),
            ),
            (
                48000,
                json!({"type":"multiband_compressor","preset":"premix_bass","lookahead_ms":30}),
            ),
            (
                48000,
                json!({"type":"multiband_transient_shaper","preset":"drum_punch","lookahead_ms":10}),
            ),
            (
                48000,
                json!({"type":"bass_drop_shaper","preset":"phase_thump"}),
            ),
            (48000, json!({"type":"maximizer","preset":"premix"})),
            (384000, json!({"type":"maximizer","lookahead_ms":20})),
        ] {
            let defaults = Settings::parse(&json!({"type":job["type"]}), rate, 4).unwrap();
            let latency = Processor::new(defaults.clone(), rate)
                .unwrap()
                .host_latency();
            let saved = Settings::parse(&job, rate, 8).unwrap();
            let mut restored = defaults;
            restored.load_state(&saved.state()).unwrap();
            let p = Processor::new(restored, rate).unwrap();
            assert!(latency >= p.latency);
            let mailbox = InitialState::default();
            assert!(
                mailbox
                    .replace(Some(Prepared::new(p, latency, rate, None)))
                    .is_none()
            );
            let mut active = mailbox.replace(None).unwrap();
            assert!(mailbox.replace(None).is_none());
            let mut src = vec![[0.; 2]; 1024];
            src[0] = [1.8, -1.];
            src[1023] = [-0.25, 0.2];
            let mut expected = src.clone();
            Processor::new(saved, rate)
                .unwrap()
                .apply(&mut expected, None, &|| Ok(()))
                .unwrap();
            assert!(expected[0][0].abs() > 0.05);
            let actual: Vec<_> = (0..latency + src.len())
                .map(|i| active.tick(src.get(i).copied().unwrap_or_default(), [0.; 2]))
                .skip(latency)
                .collect();
            assert_eq!(actual, expected);
        }
    }
}
