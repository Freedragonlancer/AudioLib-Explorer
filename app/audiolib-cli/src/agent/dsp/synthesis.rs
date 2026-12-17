// app/audiolib-cli/src/agent/dsp/synthesis.rs
//! Compact Agent templates for the generated source of a regular DSP job.
use super::*;

pub(super) const IDS: [&str; 5] = [
    "synth",
    "oscillator",
    "wavetable",
    "modulation",
    "resynthesis",
];

pub(super) fn describe(id: &str, full: bool) -> Value {
    let mut result = json!({"id":id,"status":"available","action":"render","role":"generator","insertable":false,"clap":false,"offline":true,"writes_files":true,"placement":["synth","take.synth"]});
    if !full {
        return result;
    }
    let patch = match id {
        "oscillator" => {
            json!({"duration":0.4,"generators":[{"id":"tone","type":"formula","expr":"sin(phase)+0.3*sin(3*phase)","frequency_hz":330}]})
        }
        "wavetable" => {
            json!({"duration":1,"generators":[{"id":"glass","type":"wavetable","morph":"spectral","frames":[{"harmonics":[1]},{"harmonics":[1,0.15,0.5],"phases":[0,0.2,0.4]}]}],"envelopes":[{"target":"glass.position","points":[[0,0],[1,1]]}]})
        }
        "modulation" => {
            json!({"duration":0.6,"generators":[{"id":"body","type":"pulse","frequency_hz":165},{"id":"motion","type":"lfo","frequency_hz":4},{"id":"mod","type":"sine","ratio":2.73,"output":false}],"modulations":[{"source":"motion","target":"body.pulse_width","depth":0.3},{"source":"mod","target":"body.phase","depth":0.12}],"envelopes":[{"target":"mod.level","points":[[0,1],[0.25,0]]}]})
        }
        "resynthesis" => {
            json!({"duration":0.8,"generators":[{"id":"sample","type":"resynthesis","input":{"path":"source.wav"},"root_hz":200,"frame_count":8,"frequency_hz":260,"follow_level":false}]})
        }
        _ => {
            json!({"duration":0.7,"sample_rate":48000,"seed":42,"generators":[{"id":"a","type":"triangle","frequency_hz":220,"unison":{"voices":3,"detune_cents":6,"spread":0.8}}],"envelopes":[{"target":"a.pitch","points":[[0,12],[0.18,0]]},{"target":"a.level","points":[[0,0],[0.006,1],[0.7,0]]}]})
        }
    };
    result["call"] = json!({"args":["agent","dsp","--input","-"],"stdin":{"action":"render","synth":patch,"quality":{"oversampling":4},"output":{"destination":"Renders","filename":format!("{id}.wav"),"format":"float32"}}});
    result["example"] = patch;
    result["parameters"] = json!({
        "duration":"seconds, 1..8388608 frames. Or table_frames for raw table export",
        "sample_rate":[8000,384000],"channels":[1,2],"seed":"u64","gain_db":"-160..24, default -12","fade_ms":"0..1000, default 1 at both ends",
        "frequency_hz":"base for ratios. Defaults to first oscillator frequency or 220",
        "quality":"synth.quality: ultra (default), high or preview. Controls the oscillator clock, table precision, formula grid and resynthesis filter",
        "oversampling":"Optional synth.oversampling: 4, 8, 16, 32 or 64 overrides the automatic clock for playback. Outer quality.oversampling controls FX only",
        "generators":{"count":[1,32],"required":["id","type"],"type":["sine","saw","pulse","triangle","noise","harmonic","formula","wavetable","resynthesis","lfo","random"],
            "alignment":"For wavetable or resynthesis: original, fundamental or all (reset partials to sine phase). Legacy align is also supported. Choose one field",
            "tuning":"frequency_hz or ratio, pitch in semitones. phase in cycles.",
            "controls":"level, gain_db, pan, pulse_width, position. output=false keeps only modulation; lfo and random default to false",
            "unison":{"voices":[1,16],"detune_cents":[0,2400],"phase_random":[0,1],"spread":[0,1]},
            "noise":"color white, pink, brown or blue","lfo":"shape sine, triangle, pulse or saw","random":"sample and hold, optional smooth=true",
            "harmonic":"harmonics from fundamental, optional phases in cycles","formula":"expr of phase (0..tau radians), bounded waveshaper grammar, optional vars a..d",
            "wavetable":"1..256 frames, each {harmonics,phases?}, {expr,vars?} or {samples}. Or input with packed 2048-sample cycles. morph linear/spectral, alignment defaults to original",
            "resynthesis":"input {path or asset_ref, start_frame?, end_frame?}. Optional root_hz (auto if omitted), frame_count 1..256, follow_level, align, morph; automatic position sweep unless explicitly controlled"
        },
        "envelopes":"[{target:id.parameter,points:[[seconds,value],...] or [{ms|seconds|frame,value,shape?}]}]. linear/smooth/step",
        "modulations":"[{source:id,target:id.parameter,depth:number}]. Signed addition at audio rate, no cycles. frequency_hz=linear FM, pitch=exponential FM, phase=PM, level=AM/ring",
        "targets":["frequency_hz","pitch","phase","level","gain_db","pan","position","pulse_width","detune_cents","spread"],
        "table_frames":"1..256 raw mono float cycles of 2048 samples, one periodic definition without playback controls, omit duration and FX"
    });
    result["guidance"] = json!(
        "Substitute synth for input. Choose your own sources, routing and envelopes. validate checks the patch, analyze inspects dry audio, render and export-rpp can apply ordinary effects. For similarity use the optional returned search request against an existing index."
    );
    result
}

/// Offer a read-only follow-up. Rendering never creates or queries an index.
pub(super) fn add_search(result: &mut Value, source: Option<Value>) {
    let Some(path) = result["path"].as_str() else {
        return;
    };
    if !result["synthesis"].is_array() || result["synthesis"][0].get("table_frames").is_some() {
        return;
    }
    let mut audio = PathBuf::from(path);
    if let Some(master) = result["master"].as_str() {
        audio.push(master);
    }
    let mut input = json!({"paths":[audio],"channel":"dsp384"});
    if let Some(s) = source {
        input["source"] = s
    }
    result["search"] = json!({"operation":"audio_find_similar","stdin":input});
}
