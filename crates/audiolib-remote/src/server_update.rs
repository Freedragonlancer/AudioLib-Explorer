// crates/audiolib-remote/src/server_update.rs
//! LAN server rollout. The host chooses and verifies both binaries. The desktop
//! confirms a tag, never sends executable content, and never replays an install.
use crate::{RemoteClient, RemoteError, Result};
use audiolib_core::{
    server_release::{ReleasePlan, UpdateState, UpdateStatus},
    server_upgrade::{MigrationState, MigrationStatus},
};
use std::time::{Duration, Instant};

/// Observable stages of an explicitly requested update. Progress belongs to the
/// current migration phase, not to the download or the entire deployment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Preflight,
    Downloading,
    Restarting,
    Reconnecting,
    Starting,
    Verifying,
    Migrating { done: u64, total: u64 },
}

/// Complete only after verifying the running version and the original library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub version: String,
    pub schema: i64,
    pub revision: u64,
}

/// Conditions which need an explicit decision rather than an automatic retry.
#[derive(Debug)]
pub enum UpgradeError {
    Remote(RemoteError),
    ChangedOffer,
    InUse,
    InstallFailed,
    StartupFailed,
    MigrationStopped(MigrationState),
    UnexpectedVersion,
    UnverifiedLibrary,
    TimedOut,
    Detached,
}

impl From<RemoteError> for UpgradeError {
    fn from(err: RemoteError) -> Self {
        Self::Remote(err)
    }
}

type Outcome<T> = std::result::Result<T, UpgradeError>;

fn transient(error: &RemoteError) -> bool {
    matches!(
        error,
        RemoteError::Unreachable(_)
            | RemoteError::Timeout(_)
            | RemoteError::Starting { .. }
            | RemoteError::Busy { .. }
            | RemoteError::Server {
                status: 502..=504,
                ..
            }
    )
}

impl RemoteClient {
    fn update_permission(&self) -> Result<()> {
        if self.expected_library_id.is_none() {
            return Err(RemoteError::Validation(
                "Open a synchronized server library first".into(),
            ));
        }
        let cap = self.capabilities()?;
        if cap.external != Some(false) || !cap.may_manage() {
            return Err(RemoteError::Forbidden(
                "Server updates require direct LAN management".into(),
            ));
        }
        Ok(())
    }

    fn update_status(&self) -> Result<UpdateStatus> {
        let path = "/admin/api/update";
        let url = format!("{}{path}", self.origin());
        let response = crate::abort::call_fresh(|| self.agent.get(&url))
            .map_err(|error| RemoteError::from_transport(error, path))?;
        self.read_admin_json(response, path)
    }

    // The LAN admin endpoints must not receive a library bearer token. No URL or
    // executable path from a server response is ever used as a request destination.
    fn update_post(&self, install: Option<&ReleasePlan>, library: &str) -> Result<UpdateStatus> {
        let (path, body) = match install {
            Some(plan) => (
                "/admin/api/update/install",
                serde_json::json!({"tag":plan.tag}),
            ),
            None => ("/admin/api/update/check", serde_json::json!({})),
        };
        let url = format!("{}{path}", self.origin());
        let response = self
            .writes
            .post(&url)
            .header("x-audiolib-admin", "1")
            .header(crate::client::LIBRARY_ID_HEADER, library)
            .header("Content-Type", "application/json")
            .send(body.to_string())
            .map_err(|error| RemoteError::from_transport(error, path))?;
        self.read_admin_json(response, path)
    }

    /// Inspect the server's own channel. Refresh asks that host to check its
    /// configured release source and does not install anything.
    pub fn server_update(&self, refresh: bool) -> Result<UpdateStatus> {
        self.update_permission()?;
        if refresh {
            let library = self.write_library_id()?;
            self.update_post(None, &library)
        } else {
            self.update_status()
        }
    }

    /// Re-check identity, permission, active work and the exact release immediately
    /// before sending a single install request. The observer can be detached without
    /// attempting to terminate or undo work already accepted by the server.
    pub fn upgrade_server(
        &self,
        plan: &ReleasePlan,
        active: impl Fn() -> bool,
        mut report: impl FnMut(Stage),
    ) -> Outcome<Installed> {
        self.follow_release(plan, active, &mut report, || {
            std::thread::sleep(Duration::from_secs(2))
        })
    }

    fn follow_release(
        &self,
        plan: &ReleasePlan,
        active: impl Fn() -> bool,
        report: &mut impl FnMut(Stage),
        mut wait: impl FnMut(),
    ) -> Outcome<Installed> {
        let alive = || {
            if active() {
                Ok(())
            } else {
                Err(UpgradeError::Detached)
            }
        };
        alive()?;
        report(Stage::Preflight);
        self.update_permission()?;
        if self.current_scan()?.is_some() {
            return Err(UpgradeError::InUse);
        }
        // Older native servers may predate the optional timbre routes.
        match self.timbre_control(audiolib_core::timbre::Action::Status) {
            Ok(p) if p.running => return Err(UpgradeError::InUse),
            Err(RemoteError::NotFound(_)) | Ok(_) => {}
            Err(e) => return Err(e.into()),
        }
        match self.style_status() {
            Ok(c) if c.leased > 0 => return Err(UpgradeError::InUse),
            Err(RemoteError::NotFound(_)) | Ok(_) => {}
            Err(e) => return Err(e.into()),
        }
        let migration = self.migration_status()?;
        if migration.kind().in_progress()
            || migration.kind().failed()
            || migration.state.is_empty()
            || migration.error_code.is_some()
        {
            return Err(UpgradeError::MigrationStopped(migration.kind()));
        }
        let library = self.write_library_id()?;
        if self.update_status()?.plan().as_ref() != Some(plan) {
            return Err(UpgradeError::ChangedOffer);
        }
        alive()?;
        let mut flow = Follow::default();
        let start = Instant::now();
        match self.update_post(Some(plan), &library) {
            Ok(status) => report(flow.pending(plan, &status)?),
            // An acknowledged write can lose its HTTP reply during shutdown.
            // Only observe the server from here, never send another install.
            Err(RemoteError::Unreachable(_) | RemoteError::Timeout(_)) => {
                report(Stage::Reconnecting)
            }
            Err(e) => return Err(e.into()),
        }
        loop {
            alive()?;
            wait();
            alive()?;
            if start.elapsed() >= Duration::from_secs(3600) {
                return Err(UpgradeError::TimedOut);
            }
            match flow.observe(self, plan, &alive) {
                Ok(Observation::Complete(receipt)) => return Ok(receipt),
                Ok(Observation::Waiting(stage)) => report(stage),
                Err(UpgradeError::Remote(error)) if transient(&error) => {
                    report(Stage::Reconnecting)
                }
                Err(error) => return Err(error),
            }
        }
    }
}

#[derive(Default)]
struct Follow {
    target_seen: bool,
    migration_sent: bool,
    idle_polls: u8,
}

enum Observation {
    Waiting(Stage),
    Complete(Installed),
}

impl Follow {
    fn pending(&self, plan: &ReleasePlan, status: &UpdateStatus) -> Outcome<Stage> {
        if self.target_seen
            || status.current_version != plan.from
            || status.channel.as_deref() != Some(&plan.channel)
        {
            return Err(UpgradeError::UnexpectedVersion);
        }
        if status.state == UpdateState::Error {
            return Err(UpgradeError::InstallFailed);
        }
        if status.tag.as_deref() != Some(&plan.tag) {
            return Err(UpgradeError::ChangedOffer);
        }
        match status.state {
            UpdateState::Downloading => Ok(Stage::Downloading),
            UpdateState::Ready => Ok(Stage::Restarting),
            _ => Err(UpgradeError::InstallFailed),
        }
    }

    fn observe(
        &mut self,
        client: &RemoteClient,
        plan: &ReleasePlan,
        alive: &impl Fn() -> Outcome<()>,
    ) -> Outcome<Observation> {
        let status = client.update_status()?;
        if status.current_version != plan.tag.trim_start_matches('v') {
            return self.pending(plan, &status).map(Observation::Waiting);
        }
        if status.channel.as_deref() != Some(&plan.channel) {
            return Err(UpgradeError::UnexpectedVersion);
        }
        self.target_seen = true;
        let health = client.health()?;
        if health.version != plan.binary_version {
            return Err(UpgradeError::UnexpectedVersion);
        }
        match health.status.as_str() {
            "starting" | "ok" if health.upgrade.is_some() => {
                let p = health.upgrade.as_ref();
                return Ok(Observation::Waiting(Stage::Migrating {
                    done: p.and_then(|v| v.completed).unwrap_or_default(),
                    total: p.and_then(|v| v.total).unwrap_or_default(),
                }));
            }
            "starting" => return Ok(Observation::Waiting(Stage::Starting)),
            "ok" => {}
            _ => return Err(UpgradeError::StartupFailed),
        }
        client.update_permission()?;
        let status = client.migration_status()?;
        let kind = status.kind();
        if status.error_code.is_some() {
            return Err(UpgradeError::MigrationStopped(kind));
        }
        match kind {
            MigrationState::Done => {
                let db = client.library()?;
                if Some(&db.library_id) != client.expected_library_id.as_ref()
                    || db.schema_version != 9
                {
                    return Err(UpgradeError::UnverifiedLibrary);
                }
                crate::compatibility::live_library(client, &db, None)?;
                Ok(Observation::Complete(Installed {
                    version: plan.tag.clone(),
                    schema: db.schema_version,
                    revision: db.revision,
                }))
            }
            MigrationState::Idle | MigrationState::Deferred if !status.state.is_empty() => {
                if self.migration_sent {
                    self.idle_polls += 1;
                    if self.idle_polls > 15 {
                        return Err(UpgradeError::MigrationStopped(kind));
                    }
                    return Ok(Observation::Waiting(Stage::Verifying));
                }
                // Startup normally completes the migration. Only start a still
                // pending 8 -> 9 conversion, never resume an operator's pause.
                let db = client.library()?;
                if db.schema_version != 8
                    || Some(&db.library_id) != client.expected_library_id.as_ref()
                {
                    return Err(UpgradeError::UnverifiedLibrary);
                }
                alive()?;
                self.migration_sent = true;
                let started = client.migration_action_if("start", true, || alive().is_ok())?;
                Ok(Observation::Waiting(progress(&started)))
            }
            MigrationState::Preflight
            | MigrationState::BackingUp
            | MigrationState::Running
            | MigrationState::Switching => Ok(Observation::Waiting(progress(&status))),
            _ => Err(UpgradeError::MigrationStopped(kind)),
        }
    }
}

fn progress(status: &MigrationStatus) -> Stage {
    let p = status.progress.as_ref();
    Stage::Migrating {
        done: p.map_or(0, |v| v.done),
        total: p.map_or(0, |v| v.total),
    }
}

#[cfg(test)]
#[path = "server_update_tests.rs"]
mod tests;
