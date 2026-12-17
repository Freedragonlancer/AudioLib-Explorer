// crates/audiolib-core/src/server_release.rs
//! Confirm an exact native server release, independently of the desktop's own channel.
use semver::Version;
use serde::Deserialize;

/// States returned by the server's existing LAN administration API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    Disabled,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Error,
}

/// Do not relay network-provided links, release text or host paths into the desktop.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UpdateStatus {
    pub state: UpdateState,
    pub current_version: String,
    pub channel: Option<String>,
    pub tag: Option<String>,
}

/// The tag, installed marker and channel are all part of the user's confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePlan {
    pub from: String,
    pub tag: String,
    pub channel: String,
    /// An untagged Beta may already contain changes newer than a same-base release.
    pub development_snapshot: bool,
    /// The health API reports the Cargo version, without the release suffix.
    pub binary_version: String,
}

impl UpdateStatus {
    /// Only allow the fixed server updater's native release naming scheme.
    pub fn plan(&self) -> Option<ReleasePlan> {
        if self.state != UpdateState::Available {
            return None;
        }
        let tag = self.tag.as_deref()?;
        let channel = self.channel.as_deref()?;
        if tag.len() > 96
            || self.current_version.len() > 128
            || !matches!(channel, "stable" | "beta")
        {
            return None;
        }
        let current = Version::parse(&self.current_version).ok()?;
        let target = Version::parse(tag.strip_prefix('v')?).ok()?;
        if !target.build.is_empty() || !target.cmp_precedence(&current).is_gt() {
            return None;
        }
        if !target.pre.is_empty() {
            let (kind, number) = target.pre.as_str().split_once('.')?;
            if channel != "beta"
                || !matches!(kind, "beta" | "rc")
                || !number.bytes().all(|v| v.is_ascii_digit())
            {
                return None;
            }
        }
        let base = |v: &Version| format!("{}.{}.{}", v.major, v.minor, v.patch);
        Some(ReleasePlan {
            from: self.current_version.clone(),
            tag: tag.to_owned(),
            channel: channel.to_owned(),
            development_snapshot: current.pre.as_str() == "0" && base(&current) == base(&target),
            binary_version: base(&target),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_release_confirms_channel_order_and_development_risk() {
        let mut offer = UpdateStatus {
            state: UpdateState::Available,
            current_version: "1.6.1-0".into(),
            channel: Some("beta".into()),
            tag: Some("v1.6.1".into()),
        };
        assert!(offer.plan().unwrap().development_snapshot);
        offer.tag = Some("v1.6.2-beta.10".into());
        let next = offer.plan().unwrap();
        assert_eq!(next.binary_version, "1.6.2");
        assert!(!next.development_snapshot);
        offer.channel = Some("stable".into());
        assert!(offer.plan().is_none());
        offer.channel = Some("beta".into());
        for tag in [
            "v1.6.1-0",
            "v1.5.0",
            "v1.7.0-rc.x",
            "v1.7.0+dev",
            "1.7.0",
            "https://invalid.test/tag",
        ] {
            offer.tag = Some(tag.into());
            assert!(offer.plan().is_none(), "{tag}");
        }
        offer.tag = Some("v1.7.0".into());
        offer.state = UpdateState::Ready;
        assert!(offer.plan().is_none());
    }
}
