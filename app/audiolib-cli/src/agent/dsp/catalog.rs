// app/audiolib-cli/src/agent/dsp/catalog.rs
//! Agent-facing invocation details. Always provide a complete request as well
//! as the composable effect object. The two have different JSON shapes.
use super::*;

pub(super) fn invocation(k: &str, live: bool) -> Value {
    let editor = matches!(k, "varispeed" | "sample_edit" | "spectral_edit");
    let (action, role) = match k {
        "analyze" | "align" => (k, "analysis"),
        "envelope" | "waveshaper" => (k, "design"),
        "mix" => ("render", "project"),
        "export_rpp" => ("export-rpp", "project"),
        "render" => ("render", "render"),
        _ if editor => ("render", "edit"),
        _ => ("render", "insert"),
    };
    let mut info = json!({
        "id":k,"status":"available","role":role,"action":action,
        "clap":live,"offline":true,"writes_files":matches!(action,"render"|"export-rpp"),
        "insertable":live||editor,
        "quality_verification":"doc/dsp/Validation.md"
    });
    if live {
        info["clap_id"] = json!(format!("org.audiolib.dsp.{k}"));
    }
    info
}

pub(super) fn complete(info: &mut Value, k: &str) {
    let example = &info["example"];
    let media = json!({"path":"source.wav"});
    let effect = match k {
        "filter" => json!({"type":k,"mode":"highpass","frequency_hz":35,"slope_db_oct":24}),
        "eq" => {
            json!({"type":k,"bands":[{"mode":"bell","frequency_hz":1200,"gain_db":-3,"q":1.2}]})
        }
        "compressor" => json!({"type":k,"preset":"dialogue"}),
        "multiband_compressor" => json!({"type":k,"preset":"premix_bass"}),
        "expander" => json!({"type":k,"preset":"gentle"}),
        "multiband_expander" => json!({"type":k,"preset":"quiet_highs"}),
        "saturator" => json!({"type":k,"preset":"warm"}),
        "ott" => json!({"type":k,"preset":"subtle"}),
        "pitch_shift" => json!({"type":k,"semitones":-3.0,"transient_protect":0.4}),
        "soft_clipper" => json!({"type":k,"preset":"round"}),
        "maximizer" => json!({"type":k,"preset":"premix"}),
        "envelope" => {
            json!({"type":k,"automation":{"volume_db":[{"frame":0,"value":-40},{"frame":240,"value":-3}]}})
        }
        _ => example.clone(),
    };
    let mut request = match k {
        "render" => {
            json!({"action":"render","input":media,"effects":[{"type":"filter","preset":"rumble"}]})
        }
        "mix" | "export_rpp" => {
            json!({"action":info["action"],"project":{"sample_rate":48000,"channels":2,
            "tracks":[{"id":"front","gain_db":-6,"items":[{"takes":[{"input":media}]}]},
            {"id":"body","gain_db":-9,"items":[{"position":960,"takes":[{"input":{"path":"target.wav"}}]}]}]}})
        }
        _ if info["writes_files"] == true => {
            json!({"action":"render","input":media,"effects":[effect]})
        }
        _ => example.clone(),
    };
    if info["writes_files"] == true {
        request["output"] = json!({"destination":"Renders","format":"float32"});
        request["quality"] = json!({"oversampling":4});
        if k == "bass_drop_shaper" {
            request["output"]["tail_ms"] = json!(350);
        }
        if k == "mix" || k == "export_rpp" {
            request["output"]["stems"] = json!(true);
        }
    }
    if info["insertable"] == true {
        info["effect"] = effect;
        info["placement"] = if info["clap"] == true {
            json!(["input", "take", "track", "master"])
        } else {
            json!(["input_prefix", "take_prefix"])
        };
    }
    info["call"] = json!({"args":["agent","dsp","--input","-"],"stdin":request});
    info["guidance"] = json!(match k {
        "filter" | "eq" =>
            "Below Nyquist. Slope affects low/high pass only. For steep slopes Q follows the Butterworth design. Use minimum phase for all-pass rotation.",
        "compressor" | "multiband_compressor" =>
            "Start at 2:1. External detection needs a project track with a sidechain send. Check transients and release before adding makeup gain.",
        "expander" | "multiband_expander" =>
            "Downward attenuates below threshold, upward adds gain above it, gate uses hysteresis and range. Release controls closing.",
        "saturator" | "multiband_saturator" =>
            "Drive feeds the nonlinear stage. Match is partial gain compensation. Compare at equal loudness. Use only one xy or function per custom band.",
        "soft_clipper" =>
            "The knee is applied before reconstruction and mixing. Measure encoded true peak separately.",
        "maximizer" =>
            "Put last. A fixed enabled ceiling requests a final encoded-file true-peak check. Automated ceiling or bypass disables that guarantee.",
        "ott" =>
            "Three fixed bands. Adjust depth and time, then check the noise floor and mono fold.",
        "multiband_transient_shaper" =>
            "Shape onset and tail separately. Clear band solos before final rendering.",
        "bass_drop_shaper" =>
            "Broadband dispersion only. Use pitch_shift for tonal glides. Budget enough tail or project frames.",
        "pitch_shift" =>
            "Semitones preserve duration. Use track automation for precise playback of glides.",
        "varispeed" =>
            "Rate changes duration and pitch. Points follow the output clock. Place before live inserts.",
        "sample_edit" =>
            "Zero-based source selection frames, exclusive end. Write one value per frame. Use float64 for exact edits.",
        "spectral_edit" =>
            "Select on the source grid. Use smaller FFT sizes for shorter events. Window overlap affects neighboring samples.",
        "analyze" =>
            "Read-only original measurement. Request spectrum for bins, audio_preview for an authorized short audio excerpt.",
        "align" =>
            "Positive offset delays input in reference frames. Check polarity and confidence. No changes are applied.",
        "envelope" =>
            "Preview targets without media. Use effects from the result or the original envelopes, never both.",
        "waveshaper" =>
            "Static transfer preview only. Put xy or function on a multiband_saturator band for audio.",
        "mix" =>
            "Render a project. Simultaneous layers require tracks. Takes are alternate choices, not a layer stack.",
        "render" =>
            "Render one selected input or a project. Inspect the returned path, clipping and true peak.",
        "export_rpp" =>
            "Write a portable REAPER project without launching the host. Check printed_automation and keep relative media.",
        _ => unreachable!(),
    });
}
