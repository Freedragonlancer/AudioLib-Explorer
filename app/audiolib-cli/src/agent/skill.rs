// app/audiolib-cli/src/agent/skill.rs
//! Export the exact built-in skill without requiring the source checkout.
use super::*;
use std::{fs, io::Write, path::Path};

macro_rules! files{
    ($($name:literal),+)=>{&[$(($name,include_str!(concat!("../../../../.agents/skills/audiolib-explorer/",$name)))),+]};
}
const FILES: &[(&str, &str)] = files!(
    "SKILL.md",
    "agents/openai.yaml",
    "references/semantic-search.md",
    "references/cli-api.md",
    "references/asset-export.md",
    "references/desktop-control.md"
);

pub(super) fn export(root: &str) -> Result<Value> {
    let dest = Path::new(root).join("audiolib-explorer");
    fs::create_dir_all(root)?;
    fs::create_dir(&dest)
        .context("Choose a fresh skill directory. Existing skills are preserved")?;
    fs::create_dir(dest.join("agents"))?;
    fs::create_dir(dest.join("references"))?;
    for &(name, body) in FILES {
        fs::File::create_new(dest.join(name))?.write_all(body.as_bytes())?;
    }
    Ok(json!({"directory":dest.canonicalize()?,"files":FILES.len()}))
}
