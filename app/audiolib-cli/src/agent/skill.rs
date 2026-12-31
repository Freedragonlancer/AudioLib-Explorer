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
    "references/keyword-prompt.md",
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

// Hash the embedded, distributable text only. CRLF checkout policy and private
// local-cli.json bindings must not change the identity of the public guide.
fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(text.replace("\r\n", "\n").as_bytes())
    )
}

pub(super) fn identity() -> Value {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for &(name, text) in FILES {
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(digest(text));
    }
    json!({"version":env!("CARGO_PKG_VERSION"),"api_version":1,"files":FILES.len(),
        "sha256":format!("{:x}",hash.finalize()),"catalog_revision":super::dsp::summary()["catalog_revision"]})
}

// Never read through a linked package or a linked managed text file. Ignore
// extra files, including personal notes, credentials and executable bindings.
fn present(path: &Path, directory: bool) -> Result<bool> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            meta.file_attributes() & 0x400 == 0,
            "INVALID_INPUT: linked skill entry"
        );
    }
    ensure!(
        if directory {
            meta.is_dir()
        } else {
            meta.is_file()
        },
        "INVALID_INPUT: unexpected skill entry"
    );
    Ok(true)
}

pub(super) fn status(root: &str) -> Result<Value> {
    use std::io::Read;
    let dir = Path::new(root).join("audiolib-explorer");
    let installed = present(&dir, true)?;
    let mut missing = Vec::new();
    let mut different = Vec::new();
    for &(name, expected) in FILES {
        let mut path = dir.clone();
        let mut exists = installed;
        let mut components = Path::new(name).components().peekable();
        while let Some(part) = components.next() {
            path.push(part);
            if !exists || !present(&path, components.peek().is_some())? {
                exists = false;
                break;
            }
        }
        if !exists {
            missing.push(name);
            continue;
        }
        let mut actual = Vec::new();
        fs::File::open(path)?
            .take((2 * expected.len() + 1) as u64)
            .read_to_end(&mut actual)?;
        if !std::str::from_utf8(&actual).is_ok_and(|s| digest(s) == digest(expected)) {
            different.push(name);
        }
    }
    Ok(
        json!({"installed":installed,"matches":missing.is_empty()&&different.is_empty(),
        "missing":missing,"different":different,"embedded":identity()}),
    )
}
