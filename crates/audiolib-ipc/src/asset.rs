// crates/audiolib-ipc/src/asset.rs
//! Cross-process references bind a record to its source, without embedding a path.
use audiolib_core::{AudioFile, Error, Result, config::AppConfig};
use sha2::{Digest, Sha256};

/// The client profile and actual library both participate in the identity.
pub fn source_key(config: &AppConfig, remote_id: Option<&str>) -> Result<String> {
    let identity = if let Some(id) = remote_id {
        serde_json::json!([
            "server",
            config.data_source.active,
            config.data_source.server_url,
            id
        ])
    } else {
        serde_json::json!(["local", config.paths.database.canonicalize()?])
    };
    Ok(format!("{:x}", Sha256::digest(identity.to_string())))
}
/// Build a portable guard against ID reuse, not an authorization credential.
pub fn asset_ref(source: &str, file: &AudioFile) -> String {
    let fields = serde_json::json!([
        source,
        file.id,
        file.file_path,
        file.file_size,
        file.source_mtime_ns,
        file.sample_rate,
        file.channels,
        file.bit_depth,
        file.duration
    ]);
    format!("al1.{}.{:x}", file.id, Sha256::digest(fields.to_string()))
}
/// Extract the lookup key only. Always compare the complete regenerated reference after lookup.
pub fn asset_id(reference: &str) -> Result<i64> {
    reference
        .strip_prefix("al1.")
        .and_then(|s| s.split_once('.'))
        .and_then(|(id, digest)| {
            (digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()))
                .then(|| id.parse().ok())
                .flatten()
        })
        .ok_or_else(|| Error::Validation("Invalid asset_ref".into()))
}
