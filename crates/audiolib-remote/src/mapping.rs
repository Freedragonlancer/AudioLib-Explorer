// crates/audiolib-remote/src/mapping.rs
//! Associate server asset paths with scan roots and their availability.
use crate::client::RemoteRoot;

fn normalized(path: &str) -> String {
    let path = path.replace('\\', "/");
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() && path.starts_with('/') {
        "/".into()
    } else {
        trimmed.to_owned()
    }
}

fn contains_path(path: &str, root: &str, ignore_case: bool) -> bool {
    let Some((prefix, rest)) = path.split_at_checked(root.len()) else {
        return false;
    };
    !root.is_empty()
        && (prefix == root || (ignore_case && prefix.eq_ignore_ascii_case(root)))
        && (root == "/" || rest.is_empty() || rest.starts_with('/'))
}

/// Availability of a server scan root (`GET /roots` §6.4): a NAS share goes offline or
/// spins up as a whole, never file by file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootState {
    /// First check after server start not finished yet (treated as online).
    Checking,
    Online,
    /// The latest check has been slow for over 5 s (disk spinning up); slow is not offline.
    Waking,
    /// Definitely unreachable, or no answer for `root_offline_secs` (default 120 s).
    Offline,
}

impl RemoteRoot {
    /// The root's §6.4 status: `status` when the server sends a known value, otherwise
    /// `online: false` means offline; absent fields (older servers) mean online.
    pub fn state(&self) -> RootState {
        match self.status.as_deref().map(str::trim) {
            Some(status) if status.eq_ignore_ascii_case("offline") => RootState::Offline,
            Some(status) if status.eq_ignore_ascii_case("waking") => RootState::Waking,
            Some(status) if status.eq_ignore_ascii_case("checking") => RootState::Checking,
            Some(status) if status.eq_ignore_ascii_case("online") => RootState::Online,
            _ if self.online == Some(false) => RootState::Offline,
            _ => RootState::Online,
        }
    }
}

/// Short status of a root for lists and reports, e.g. `离线：Root directory not found`.
pub fn root_status_text(root: &RemoteRoot, chinese: bool) -> String {
    let reason = root
        .status_message
        .as_deref()
        .map(str::trim)
        .filter(|message| !message.is_empty());
    match (root.state(), chinese) {
        (RootState::Online, true) => "在线".into(),
        (RootState::Online, false) => "online".into(),
        (RootState::Checking, true) => "检查中".into(),
        (RootState::Checking, false) => "checking".into(),
        (RootState::Waking, true) => "磁盘唤醒中".into(),
        (RootState::Waking, false) => "waking (disk spinning up)".into(),
        (RootState::Offline, true) => match reason {
            Some(reason) => format!("离线：{reason}"),
            None => "离线".into(),
        },
        (RootState::Offline, false) => match reason {
            Some(reason) => format!("offline: {reason}"),
            None => "offline".into(),
        },
    }
}

/// Prefer exact case, then ASCII case-insensitive matches. The longest matching
/// root on a component boundary supplies the availability reported to the user.
pub fn root_for_path<'r>(path: &str, roots: &'r [RemoteRoot]) -> Option<&'r RemoteRoot> {
    let path = normalized(path);
    [false, true].into_iter().find_map(|ignore_case| {
        roots
            .iter()
            .filter_map(|root| {
                let prefix = normalized(&root.server_path);
                contains_path(&path, &prefix, ignore_case).then_some((prefix.len(), root))
            })
            .max_by_key(|(len, _)| *len)
            .map(|(_, root)| root)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_for_path_picks_the_longest_containing_root() {
        let roots = vec![
            RemoteRoot {
                name: "ExampleLibrary".into(),
                server_path: "/volume1/ExampleLibrary".into(),
                ..Default::default()
            },
            RemoteRoot {
                name: "SFX".into(),
                server_path: "/volume1/ExampleLibrary/SFX/".into(),
                ..Default::default()
            },
        ];
        let found = |path| root_for_path(path, &roots).map(|root| root.name.as_str());
        assert_eq!(found("/volume1/ExampleLibrary/SFX/爆炸/a.wav"), Some("SFX"));
        assert_eq!(
            found("/volume1/examplelibrary/other/b.wav"),
            Some("ExampleLibrary")
        );
        assert_eq!(found("/volume1/ExampleLibrary_2/c.wav"), None);
        // §6.4 status; absent fields (older servers) mean online.
        let status = |online: Option<bool>, status: Option<&str>| {
            RemoteRoot {
                online,
                status: status.map(str::to_owned),
                ..Default::default()
            }
            .state()
        };
        assert_eq!(roots[1].state(), RootState::Online);
        assert_eq!(status(Some(true), Some("waking")), RootState::Waking);
        assert_eq!(status(Some(true), Some("checking")), RootState::Checking);
        assert_eq!(status(Some(false), Some("offline")), RootState::Offline);
        assert_eq!(status(Some(false), None), RootState::Offline);
        assert_eq!(status(Some(false), Some("future")), RootState::Offline);
        assert_eq!(status(None, Some("future")), RootState::Online);
    }
}
