// app/audiolib-cli/src/audio_wait.rs
//! Best-effort progress on stderr. Only the original audio request decides success.
use audiolib_remote::{RemoteClient, RootState, root_for_path};
use std::{
    io::Write,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Observe a slow read without replaying it or extending its deadline.
pub(crate) struct AudioWait {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AudioWait {
    /// Match the requested file only. A slow check on another drive is unrelated.
    pub(crate) fn start(client: &RemoteClient, path: &str) -> Self {
        let client = client.clone();
        let path = path.to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let worker = thread::Builder::new()
            .name("audio-wait".into())
            .spawn(move || {
                let started = Instant::now();
                // The server marks a slow open as waking after five seconds.
                thread::park_timeout(Duration::from_millis(5500));
                while !cancelled.load(Ordering::Acquire) {
                    let Ok(roots) = client.roots_cancellable(&cancelled) else {
                        break;
                    };
                    let status = match root_for_path(&path, &roots).map(|root| root.state()) {
                        Some(RootState::Waking) => "waking",
                        Some(RootState::Checking) => "checking",
                        _ => break,
                    };
                    if cancelled.load(Ordering::Acquire) {
                        break;
                    }
                    report(status, started.elapsed());
                    thread::park_timeout(Duration::from_secs(5));
                }
            })
            .ok();
        Self { stop, worker }
    }
}

impl Drop for AudioWait {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}

/// Progress is advisory. Never write paths, credentials or server-provided text.
pub(crate) fn report(status: &str, elapsed: Duration) {
    let _ = writeln!(
        std::io::stderr(),
        "audio_wait status={status} elapsed_secs={} (NAS spin-up may take 15-30 s; waiting automatically)",
        elapsed.as_secs()
    );
}
