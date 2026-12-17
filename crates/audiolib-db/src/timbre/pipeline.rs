// crates/audiolib-db/src/timbre/pipeline.rs
//! A bounded page of work, one SQLite publisher, and an optional in-memory DSP → Style handoff.
use super::*;
use audiolib_audio::timbre::BufferedWav;
use std::{
    collections::HashMap,
    sync::{atomic::AtomicUsize, mpsc},
    time::Instant,
};

/// Workers take the next file immediately. The caller alone publishes results, in completion
/// order, and can recover ticket order using the slot. The response queue bounds decoded data.
pub(super) fn parallel<T: Sync, R: Send>(
    name: &str,
    input: &[T],
    work: impl Fn(&T) -> Result<R> + Sync,
    mut consume: impl FnMut(usize, R) -> Result<()>,
) -> Result<()> {
    let width = concurrency().min(input.len());
    if width <= 1 {
        for (i, item) in input.iter().enumerate() {
            consume(i, work(item)?)?;
        }
        return Ok(());
    }
    let cursor = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let (send, recv) = mpsc::sync_channel(width);
        let mut threads = Vec::with_capacity(width);
        for _ in 0..width {
            let (jobs, task, out) = (&cursor, &work, send.clone());
            threads.push(std::thread::Builder::new().name(name.into()).spawn_scoped(
                scope,
                move || {
                    loop {
                        let i = jobs.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = input.get(i) else { break };
                        let result = task(item);
                        let failed = result.is_err();
                        if out.send((i, result)).is_err() || failed {
                            break;
                        }
                    }
                },
            )?);
        }
        drop(send);
        let result = recv.into_iter().try_for_each(|(i, r)| consume(i, r?));
        for worker in threads {
            worker
                .join()
                .map_err(|_| Error::Database("Audio analysis worker failed".into()))?;
        }
        result
    })
}

const LIMIT: u64 = 32 * 1024 * 1024;
const WINDOW: Duration = Duration::from_secs(30);
struct Entry {
    wav: BufferedWav,
    key: String,
    mtime: i64,
    size: u64,
}

/// Only a claim from a verified job enables capture. No disk staging and no extra read
/// on a DSP-only scan. Admission stops when a slow/absent consumer falls behind.
#[derive(Default)]
pub(super) struct Handoff {
    follower: Option<(String, Instant)>,
    entries: HashMap<i64, Entry>,
    bytes: u64,
}
impl Handoff {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
    pub(super) fn follow(&mut self, job: &str) {
        if self
            .follower
            .as_ref()
            .is_none_or(|(id, t)| id != job || t.elapsed() > WINDOW)
        {
            *self = Self::default();
        }
        self.follower = Some((job.into(), Instant::now()));
    }
    fn accepts(&self, size: u64) -> bool {
        self.follower
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() <= WINDOW)
            && self.bytes.saturating_add(size) <= LIMIT
            && self.entries.len() < 128
    }
    fn insert(&mut self, source: &Source, key: String, mtime: i64, wav: BufferedWav) {
        if !self.accepts(source.size) {
            return;
        }
        if let Some(prev) = self.entries.insert(
            source.id,
            Entry {
                wav,
                key,
                mtime,
                size: source.size,
            },
        ) {
            self.bytes -= prev.size;
        }
        self.bytes += source.size;
    }
    pub(super) fn take(
        &mut self,
        job: &str,
        id: i64,
        key: &str,
        mtime: i64,
    ) -> Option<BufferedWav> {
        if self.follower.as_ref()?.0 != job {
            return None;
        }
        let item = self.entries.remove(&id)?;
        self.bytes -= item.size;
        (item.key == key && item.mtime == mtime).then_some(item.wav)
    }
}

impl Index {
    pub(super) fn handoff(&self) -> std::sync::MutexGuard<'_, Handoff> {
        self.handoff.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn analyze_source(
        &self,
        source: &Source,
        saved: Option<&(String, i64)>,
        open: &(impl Fn(&Source) -> Result<File> + Sync),
        external: &AtomicBool,
    ) -> Result<Option<store::Update>> {
        self.checkpoint(external)?;
        let key = stamp(source);
        let known = saved.filter(|(k, _)| *k == key).map(|(_, t)| *t);
        if known.is_some() && known == source.mtime {
            return Ok(None);
        }
        let process = || -> Result<_> {
            let mut file = open(source)?;
            let mtime = version(&file, source)?;
            if known == Some(mtime) {
                return Ok(None);
            }
            self.checkpoint(external)?;
            let buffered = if self.handoff().accepts(source.size) {
                BufferedWav::read(&mut file)?
            } else {
                None
            };
            let check = || self.checkpoint(external);
            let analysis = match &buffered {
                Some(wav) => wav.analyze(500, &self.cancel, check)?,
                None => audiolib_audio::timbre::analyze_with_checkpoint(
                    file.try_clone()?,
                    Range::default(),
                    500,
                    &self.cancel,
                    check,
                )?,
            };
            if analysis.rate != source.rate || version(&file, source)? != mtime {
                return Err(Error::Validation("Audio changed during analysis".into()));
            }
            let packed = codec::encode(&analysis.events, &self.cancel)?;
            if !packed.heads.is_empty()
                && let Some(wav) = buffered
            {
                self.handoff().insert(source, key.clone(), mtime, wav);
            }
            Ok(Some((mtime, analysis.frames, packed)))
        };
        let result = match process() {
            Ok(None) => return Ok(None),
            Ok(v) => v,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(_) => None,
        };
        Ok(Some((source.id, key, source.rate, result)))
    }
    pub(super) fn process_page(
        &self,
        conn: &mut Connection,
        sources: &[Source],
        known: &HashMap<i64, (String, i64)>,
        open: &(impl Fn(&Source) -> Result<File> + Sync),
        external: &AtomicBool,
    ) -> Result<()> {
        // Keep the existing 16-file durability boundary without waiting for the slowest file.
        let mut updates = Vec::with_capacity(16);
        let (mut failed, mut bytes, mut seen) = (0, 0, 0);
        parallel(
            "timbre-dsp",
            sources,
            |s| self.analyze_source(s, known.get(&s.id), open, external),
            |slot, update| {
                if let Some(row) = update {
                    if row.3.is_some() {
                        bytes += sources[slot].size;
                    } else {
                        failed += 1;
                    }
                    updates.push(row);
                }
                seen += 1;
                if seen % 16 == 0 || seen == sources.len() {
                    self.checkpoint(external)?;
                    self.publish(conn, &mut updates)?;
                    let mut p = self.progress.lock().unwrap_or_else(|e| e.into_inner());
                    p.checked += ((seen - 1) % 16 + 1) as u64;
                    p.failed += failed;
                    p.input_bytes += bytes;
                    (failed, bytes) = (0, 0);
                }
                Ok(())
            },
        )
    }
}
