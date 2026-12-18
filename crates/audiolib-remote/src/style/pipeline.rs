// crates/audiolib-remote/src/style/pipeline.rs
//! One speculative lease at most. The encoder and progress callbacks stay on the caller.
use super::*;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::Duration;

// Only an explicit negative response is retryable. A transport failure may hide a
// successful write and must never cause a second claim or submit.
pub(super) fn remote<T>(request: impl FnMut() -> crate::Result<T>) -> Result<T> {
    retry_busy(request).map_err(Error::from)
}

pub(crate) fn retry_busy<T>(mut request: impl FnMut() -> crate::Result<T>) -> crate::Result<T> {
    for backoff in [100u64, 250, 500] {
        match request() {
            Err(crate::RemoteError::Busy { retry_after, .. }) if retry_after.unwrap_or(0) <= 1 => {
                std::thread::sleep(Duration::from_millis(if retry_after == Some(1) {
                    1000
                } else {
                    backoff
                }));
            }
            other => return other,
        }
    }
    request()
}

pub(super) struct Ticket<'a> {
    target: Target<'a>,
    pub batch: Batch,
    pub submitted: bool,
}

impl Drop for Ticket<'_> {
    fn drop(&mut self) {
        if !self.submitted && !self.batch.spectra.is_empty() {
            let _ = self.target.submit(&Submit {
                model: active_model().into(),
                token: std::mem::take(&mut self.batch.token),
                vectors: Vec::new(),
            });
        }
    }
}

pub(super) struct Queue<'a> {
    send: SyncSender<i64>,
    recv: Receiver<Result<Ticket<'a>>>,
    pending: bool,
}

impl<'a> Queue<'a> {
    pub fn has_pending(&self) -> bool {
        self.pending
    }
    pub fn request(&mut self, after: i64) -> Result<()> {
        debug_assert!(!self.pending);
        self.send
            .send(after)
            .map_err(|_| fail("Style producer stopped"))?;
        self.pending = true;
        Ok(())
    }
    pub fn next(&mut self, after: i64) -> Result<Ticket<'a>> {
        if !self.pending {
            self.request(after)?;
        }
        self.pending = false;
        self.recv
            .recv()
            .map_err(|_| fail("Style producer stopped"))?
    }
    pub fn discard(&mut self) -> Result<()> {
        if self.pending {
            drop(self.next(0)?);
        }
        Ok(())
    }
}

pub(super) fn run<'a, T>(
    target: Target<'a>,
    job: Option<&str>,
    cancel: &AtomicBool,
    consume: impl FnOnce(&mut Queue<'a>) -> Result<T>,
) -> Result<T> {
    std::thread::scope(|scope| {
        let (send, requests) = mpsc::sync_channel(1);
        let (output, recv) = mpsc::sync_channel(1);
        let producer = std::thread::Builder::new()
            .name("style-prefetch".into())
            .spawn_scoped(scope, move || {
                for after in requests {
                    let ticket = alive(cancel)
                        .and_then(|()| match target {
                            Target::Local(db, roots) => db.existing_timbre(None)?.style_claim_in(
                                db,
                                after,
                                job,
                                |s| local_file(s, roots),
                                cancel,
                            ),
                            Target::Server(client) => remote(|| client.style_claim_in(after, job)),
                        })
                        .map(|batch| Ticket {
                            target,
                            batch,
                            submitted: false,
                        });
                    // A disconnected consumer drops the reply here and releases its lease.
                    if output.send(ticket).is_err() {
                        break;
                    }
                }
            })?;
        let result = consume(&mut Queue {
            send,
            recv,
            pending: false,
        });
        producer.join().map_err(|_| fail("Style producer failed"))?;
        result
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_prefetch_permission_keeps_older_servers_serial() {
        let old: Batch = serde_json::from_str(
            r#"{"token":"legacy","next":3,"done":false,"skipped":0,"spectra":["data"]}"#,
        )
        .unwrap();
        assert!(!old.prefetch);
    }
    #[test]
    fn only_retry_explicit_busy_replies() {
        let rejected: Result<()> = remote(|| {
            Err(crate::RemoteError::Busy {
                message: "queued".into(),
                retry_after: Some(3),
            })
        });
        assert!(matches!(rejected, Err(Error::Busy(_))));
        let mut attempts = 0;
        let ok = remote(|| {
            attempts += 1;
            if attempts == 1 {
                Err(crate::RemoteError::Busy {
                    message: "busy".into(),
                    retry_after: None,
                })
            } else {
                Ok(8)
            }
        })
        .unwrap();
        assert_eq!((attempts, ok), (2, 8));
        let failed: Result<()> = remote(|| {
            attempts += 1;
            Err(crate::RemoteError::Protocol("bad source".into()))
        });
        assert!(failed.is_err());
        assert_eq!(attempts, 3);
    }
}
