// app/audiolib-cli/src/agent/skill.rs
//! Export the exact built-in skill without requiring the source checkout.
use super::*;
use std::{fs, io::Write, path::Path};

macro_rules! files{
    ($($name:literal),+)=>{&[$(($name,include_str!(concat!("../../../../.agents/skills/audiolib-explorer/",$name)))),+]};
}
const FILES: &[(&str, &str)] = files!(
    "agents/openai.yaml",
    "references/semantic-search.md",
    "references/waveform.md",
    "references/sound-design.md",
    "references/dsp.md",
    "references/envelopes.md",
    "references/cli-api.md",
    "references/asset-export.md",
    "references/desktop-control.md",
    "audio-process/references/constructive-dsp.md",
    "audio-process/references/corrective-dsp.md",
    "audio-process/references/creative-dsp.md",
    "audio-process/references/effect-chain-recipes.md",
    "audio-process/references/mix-dsp.md",
    "audio-process/scripts/prepare_premix.py",
    "audio-process/scripts/transfer_gesture.py",
    "references/ai-audio-generation.md",
    "references/art-direction.md",
    "references/critical-listening.md",
    "references/design-guides/ambience.md",
    "references/design-guides/creature.md",
    "references/design-guides/destruction.md",
    "references/design-guides/explosion.md",
    "references/design-guides/foley.md",
    "references/design-guides/impact.md",
    "references/design-guides/loop.md",
    "references/design-guides/magic-energy.md",
    "references/design-guides/magic-experiments.md",
    "references/design-guides/mechanical.md",
    "references/design-guides/organic-gore.md",
    "references/design-guides/tonal.md",
    "references/design-guides/ui.md",
    "references/design-guides/whoosh.md",
    "references/event-classification.md",
    "references/in-game-review.md",
    "references/layer-design.md",
    "references/premix.md",
    "references/source-selection.md",
    "references/temporal-spectral-spatial.md",
    "references/variation-design.md",
    "audio-process/SKILL.md",
    "SKILL.md"
);

pub(super) fn export(root: &str, bind_cli: bool) -> Result<Value> {
    // The portable bundle must not reveal the installation path. A local binding
    // records only the actual executable, never its arguments or profile.
    let binding = if bind_cli {
        let cli = std::env::current_exe()?;
        ensure!(cli.is_absolute(), "Expected an absolute CLI location");
        let path = cli.to_str().context("CLI location is not valid UTF-8")?;
        Some(serde_json::to_vec_pretty(&json!({"cli_path":path}))?)
    } else {
        None
    };
    let dest = Path::new(root).join("audiolib-explorer");
    fs::create_dir_all(root)?;
    fs::create_dir(&dest)
        .context("Choose a fresh skill directory. Existing skills are preserved")?;
    fs::create_dir(dest.join("agents"))?;
    fs::create_dir(dest.join("references"))?;
    fs::create_dir(dest.join("audio-process"))?;
    fs::create_dir(dest.join("audio-process/references"))?;
    fs::create_dir(dest.join("audio-process/scripts"))?;
    fs::create_dir(dest.join("references/design-guides"))?;
    if let Some(bytes) = binding {
        fs::File::create_new(dest.join("local-cli.json"))?.write_all(&bytes)?;
    }
    // Write SKILL.md last so discovery never exposes an incomplete bundle.
    for &(name, body) in FILES {
        fs::File::create_new(dest.join(name))?.write_all(body.as_bytes())?;
    }
    Ok(
        json!({"directory":dest.canonicalize()?,"files":FILES.len()+usize::from(bind_cli),"bound":bind_cli}),
    )
}
