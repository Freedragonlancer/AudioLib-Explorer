// crates/audiolib-render/src/synthesis.rs
//! Expand synthesized inputs into job-private, immutable PCM. The project
//! exporter materializes them as ordinary relative media, never host plugins.
use super::*;
use audiolib_dsp::synth::{self, Recording};
use std::{collections::HashMap, sync::Arc};

pub(super) struct Generated {
    pub data: Arc<[Frame]>,
    pub rate: u32,
    pub channels: u16,
}

pub(super) struct Session<'a> {
    pub files: &'a mut dyn Provider,
    pub generated: HashMap<PathBuf, Generated>,
    pub reports: Vec<Value>,
    source_budget: usize,
    frame_budget: usize,
}

impl<'a> Session<'a> {
    pub fn new(files: &'a mut dyn Provider) -> Self {
        Self {
            files,
            generated: HashMap::new(),
            reports: vec![],
            source_budget: MAX,
            frame_budget: MAX,
        }
    }
    pub fn verify(&self) -> Result<()> {
        self.files.verify()
    }
    fn recording(&mut self, input: &Value, check: &Check) -> Result<Recording> {
        let media: Media = serde_json::from_value(input.clone())
            .context("expected path or asset_ref and optional source frames")?;
        let mut src = Source::open(&media, self)?;
        self.source_budget = self
            .source_budget
            .checked_sub(src.frames)
            .context("synth recording budget exceeded")?;
        ensure!(
            src.frames <= 8_388_608,
            "select a shorter recording interval"
        );
        let frames = src.read(check)?;
        src.input.verify()?;
        // A stereo field recording may be almost entirely side signal.
        // Preserve the stronger channel when folding to mono would null it.
        let [left, right, mid] = frames.iter().fold([0.; 3], |[l, r, m], f| {
            [
                l + f[0] * f[0],
                r + f[1] * f[1],
                m + (f[0] + f[1]).powi(2) * 0.25,
            ]
        });
        let samples = if mid * 16. < left.max(right) {
            frames
                .iter()
                .map(|f| f[usize::from(right > left)])
                .collect()
        } else {
            frames.iter().map(|f| 0.5 * (f[0] + f[1])).collect()
        };
        Ok(Recording {
            samples,
            sample_rate: src.rate,
        })
    }
    fn expand(
        &mut self,
        item: &mut Value,
        rate: Option<u64>,
        os: usize,
        check: &Check,
    ) -> Result<()> {
        let Some(synth) = item.get_mut("synth") else {
            return Ok(());
        };
        let mut patch = synth.take();
        let obj = patch.as_object_mut().context("expected synth object")?;
        ensure!(
            self.generated.len() < 64,
            "at most 64 synth sources per job"
        );
        if let Some(rate) = rate {
            ensure!(
                !obj.contains_key("table_frames"),
                "export a raw table as a standalone job"
            );
            obj.entry("sample_rate").or_insert(json!(rate));
        }
        let out = synth::render(patch, os, &mut |input| self.recording(input, check), check)?;
        self.frame_budget = self
            .frame_budget
            .checked_sub(out.samples.len())
            .context("combined synth frame budget exceeded")?;
        let key = PathBuf::from(format!("synth-{}.wav", uuid::Uuid::new_v4()));
        let item = item.as_object_mut().unwrap();
        item.remove("synth");
        item.insert("input".into(), json!({"path":key}));
        self.generated.insert(
            key,
            Generated {
                data: out.samples.into(),
                rate: out.rate,
                channels: out.channels,
            },
        );
        self.reports.push(out.report);
        Ok(())
    }
    pub fn prepare(&mut self, v: &mut Value, check: &Check) -> Result<()> {
        let os = v["quality"]
            .get("oversampling")
            .or_else(|| v["project"].get("oversampling"))
            .and_then(Value::as_u64)
            .unwrap_or(4) as usize;
        if v.get("synth").is_some() {
            ensure!(
                v.get("input").is_none() && v.get("project").is_none(),
                "choose synth, input or project"
            );
            if v["synth"].get("table_frames").is_some() {
                ensure!(
                    matches!(v["action"].as_str(), Some("validate" | "render"))
                        && !v["output"]["stems"].as_bool().unwrap_or(false)
                        && v["output"]["tail_ms"].as_f64().unwrap_or(0.) == 0.
                        && v["output"]["attenuation_db"].as_f64().unwrap_or(0.) == 0.
                        && matches!(
                            v["output"]["format"].as_str(),
                            None | Some("float32" | "float64")
                        )
                        && v.get("effects").is_none()
                        && v.get("envelopes").is_none(),
                    "raw tables require float WAV without effects, tail, stems or attenuation"
                );
            }
            self.expand(v, None, os, check)?;
        } else if let Some(project) = v.get_mut("project").filter(|p| p.is_object()) {
            let rate = project["sample_rate"].as_u64().unwrap_or(48000);
            for track in project
                .get_mut("tracks")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                for item in track
                    .get_mut("items")
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    for take in item
                        .get_mut("takes")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                    {
                        if take.get("synth").is_some() {
                            ensure!(
                                take.get("input").is_none(),
                                "choose take.input or take.synth"
                            );
                            self.expand(take, Some(rate), os, check)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
