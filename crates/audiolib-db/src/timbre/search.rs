// crates/audiolib-db/src/timbre/search.rs
//! Scan only representative vectors. Fetch and reconstruct residuals only for the shortlist.
use super::*;
#[cfg(test)]
use audiolib_core::timbre::Options;
use audiolib_core::timbre::{DIMS, Feature, Hit, MAX_HITS, MAX_REFERENCES, Match, Mode, Query};
use std::collections::BinaryHeap;

/// Apply file exclusions before the per-channel cutoff and before choosing exploration seeds.
#[derive(Clone, Default)]
pub(super) struct Candidates<'a> {
    pub allowed: Option<&'a [i64]>,
    pub omit: Vec<i64>,
    pub seen: Vec<i64>,
}
impl Candidates<'_> {
    pub fn includes(&self, id: i64) -> bool {
        self.allowed
            .is_none_or(|ids| ids.binary_search(&id).is_ok())
            && !self.omit.contains(&id)
    }
}

pub(super) struct Row {
    id: i64,
    values: [u8; DIMS],
    scale: f32,
}
struct Prompt<'a> {
    f: &'a Feature,
    shift: i8,
    scale: f32,
}
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(Error::Cancelled);
    }
    Ok(())
}

impl Index {
    fn bank(&self, conn: &Connection, cancel: &AtomicBool) -> Result<Arc<Vec<Row>>> {
        let rev = conn
            .query_row("SELECT epoch FROM timbre_meta", [], |r| r.get::<_, i64>(0))
            .map_err(db_error)?;
        let mut cache = self.bank.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((epoch, rows)) = cache.as_ref()
            && *epoch == rev
        {
            return Ok(rows.clone());
        }
        *cache = None;
        let mut out = Vec::new();
        let count = conn
            .query_row("SELECT head_bytes FROM timbre_meta", [], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(db_error)?;
        if count < 0 || count % codec::FULL as i64 != 0 {
            return Err(Error::Database("Invalid representative count".into()));
        }
        let expected = count as usize / codec::FULL;
        out.try_reserve_exact(expected.min(5_000_000))
            .map_err(|_| Error::Database("Not enough memory for audio index".into()))?;
        let mut stmt = conn
            .prepare("SELECT id,heads FROM sounds ORDER BY id")
            .map_err(db_error)?;
        let mut rows = stmt.query([]).map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            check(cancel)?;
            let id = row.get(0).map_err(db_error)?;
            let data = row
                .get_ref(1)
                .map_err(db_error)?
                .as_blob()
                .map_err(|_| Error::Database("Invalid representative data".into()))?;
            if !data.len().is_multiple_of(codec::FULL)
                || data.len() / codec::FULL > codec::MAX_EVENTS
            {
                return Err(Error::Database("Invalid representative size".into()));
            }
            for block in data.chunks_exact(codec::FULL) {
                let values = codec::head_values(block);
                out.push(Row {
                    id,
                    values: values.try_into().unwrap(),
                    scale: codec::inv(values, Mode::Overall),
                });
            }
        }
        if out.len() != expected {
            return Err(Error::Database("Inconsistent audio index".into()));
        }
        let bank = Arc::new(out);
        *cache = Some((rev, bank.clone()));
        Ok(bank)
    }
    /// Compare audio descriptors or guarded references. The opener enforces source ACLs
    /// for both reference extraction and every returned candidate.
    pub fn search(
        &self,
        db: &dyn DataProvider,
        query: &Query,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
    ) -> Result<Vec<Hit>> {
        self.search_within(db, query, open, cancel, Candidates::default(), false)
    }
    pub(super) fn search_within(
        &self,
        db: &dyn DataProvider,
        query: &Query,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
        mut candidates: Candidates<'_>,
        cached: bool,
    ) -> Result<Vec<Hit>> {
        query.validate()?;
        check(cancel)?;
        candidates.omit.extend(query.refs.iter().map(|r| r.id));
        if query.options.explore {
            // One bounded extra hop. The seed is the best actual region from each of up
            // to three files, never the whole reel. No recursive expansion.
            let mut first = query.clone();
            first.options.explore = false;
            first.options.group_files = true;
            first.options.limit = query.options.limit.max(3);
            let direct = self.search_one(db, &first, &open, cancel, &candidates, cached)?;
            if direct.is_empty() {
                return Ok(vec![]);
            }
            let mut second = Query::new(query.options.clone());
            second.options.explore = false;
            second.options.limit = MAX_HITS;
            second.refs = direct
                .iter()
                // Keep at least one different file available in very small libraries.
                .take(direct.len().saturating_sub(1).clamp(1, 3))
                .map(|h| timbre::Reference {
                    id: h.id,
                    stamp: h.stamp.clone(),
                    range: h.matches[0].range,
                })
                .collect();
            candidates.omit.extend(second.refs.iter().map(|r| r.id));
            candidates.seen = direct.iter().map(|h| h.id).collect();
            let mut next = self.search_one(db, &second, &open, cancel, &candidates, cached)?;
            next.truncate(query.options.limit);
            return Ok(next);
        }
        self.search_one(db, query, &open, cancel, &candidates, cached)
    }
    fn search_one(
        &self,
        db: &dyn DataProvider,
        query: &Query,
        open: &impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
        candidates: &Candidates<'_>,
        cached: bool,
    ) -> Result<Vec<Hit>> {
        let mut features = query.features.clone();
        for (i, item) in query.refs.iter().enumerate() {
            let budget = (MAX_REFERENCES - features.len()) / (query.refs.len() - i);
            if cached {
                features.extend(assist::feedback(
                    &self.read_connection()?,
                    db,
                    std::slice::from_ref(item),
                    budget,
                    open,
                    cancel,
                )?);
                continue;
            }
            let file = db.get_audio(item.id)?;
            let source = Source::from(&file);
            if file.missing || stamp(&source) != item.stamp {
                return Err(Error::Validation("Stale audio reference".into()));
            }
            let fd = open(&source)?;
            version(&fd, &source)?;
            let analysis = audiolib_audio::timbre::analyze(fd, item.range, 500, cancel)?;
            features.extend(audiolib_audio::timbre::examples(&analysis, budget));
        }
        if features.is_empty() {
            return Err(Error::Validation("No active audio in reference".into()));
        }
        let opt = &query.options;
        let variants = ranking::projections(&features, opt.transpose);
        let prompts: Vec<_> = variants
            .iter()
            .map(|(shift, f)| Prompt {
                f,
                shift: *shift,
                scale: codec::inv(&f.values, opt.mode),
            })
            .collect();
        let mut conn = self.read_connection()?;
        let tx = conn.transaction().map_err(db_error)?;
        let bank = self.bank(&tx, cancel)?;
        let shortlist = shortlist(&bank, &prompts, query, cancel, candidates)?;
        let mut hits = vec![];
        for std::cmp::Reverse((_, id)) in shortlist {
            check(cancel)?;
            let (key, mtime, rate, frames, h, t): (String, i64, u32, u64, Vec<u8>, Vec<u8>) = tx
                .query_row(
                    "SELECT stamp,mtime,rate,frames,heads,tails FROM sounds WHERE id=?1",
                    [id],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get::<_, i64>(3)?.max(0) as u64,
                            row.get(4)?,
                            row.get(5)?,
                        ))
                    },
                )
                .map_err(db_error)?;
            let events = codec::decode(&h, &t, frames)?;
            let mut matches = Vec::new();
            for c in &events {
                check(cancel)?;
                let Some((score, semitones)) = prompts
                    .iter()
                    .filter_map(|p| {
                        ranking::score(p.f, &c.event.feature, p.shift, opt).map(|v| (v, p.shift))
                    })
                    .max_by(|(a, x), (b, y)| a.total_cmp(b).then_with(|| y.abs().cmp(&x.abs())))
                else {
                    continue;
                };
                matches.push(Match {
                    ordinal: c.ordinal,
                    representative: c.representative,
                    range: c.event.range,
                    score,
                    semitones,
                    tone: c.event.feature.tone,
                });
            }
            if matches.is_empty() {
                continue;
            }
            matches.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.ordinal.cmp(&b.ordinal)));
            matches.truncate(MAX_HITS);
            let hit = Hit {
                id,
                stamp: key,
                rate,
                events: events.len() as u32,
                representatives: (h.len() / codec::FULL) as u32,
                matches,
            };
            hits.push((hit, mtime));
        }
        tx.commit().map_err(db_error)?;
        verified_top(
            hits,
            opt.group_files,
            opt.limit,
            &candidates.seen,
            cancel,
            |hit, mtime| {
                let file = match db.get_audio(hit.id) {
                    Ok(f) => f,
                    Err(Error::NotFound(_)) => return Ok(false),
                    Err(e) => return Err(e),
                };
                let src = Source::from(&file);
                if file.missing || src.rate != hit.rate || stamp(&src) != hit.stamp {
                    return Ok(false);
                }
                let Ok(fd) = open(&src) else { return Ok(false) };
                Ok(version(&fd, &src).ok() == Some(mtime))
            },
        )
    }
}

/// Each file's matches are already best-first. Once the next file's best interval
/// cannot displace the worst verified result, no later file needs a filesystem open.
/// A stale or inaccessible candidate never counts towards the cutoff.
pub(super) fn verified_top(
    mut files: Vec<(Hit, i64)>,
    grouped: bool,
    limit: usize,
    seen: &[i64],
    cancel: &AtomicBool,
    mut verify: impl FnMut(&Hit, i64) -> Result<bool>,
) -> Result<Vec<Hit>> {
    let order = |a: &Hit, b: &Hit| {
        seen.contains(&a.id)
            .cmp(&seen.contains(&b.id))
            .then_with(|| b.matches[0].score.total_cmp(&a.matches[0].score))
            .then(a.id.cmp(&b.id))
    };
    files.sort_by(|a, b| order(&a.0, &b.0));
    let mut best = Vec::with_capacity(limit);
    for (mut hit, mtime) in files {
        check(cancel)?;
        if best.len() == limit && !order(&hit, &best[limit - 1]).is_lt() {
            break;
        }
        if !verify(&hit, mtime)? {
            continue;
        }
        if grouped {
            best.push(hit);
        } else {
            for m in std::mem::take(&mut hit.matches).into_iter().take(limit) {
                best.push(Hit {
                    matches: vec![m],
                    ..hit.clone()
                });
            }
            // Stable ordering retains each channel's interval tie-breaks.
            best.sort_by(order);
            best.truncate(limit);
        }
    }
    check(cancel)?;
    Ok(best)
}

type Rank = std::cmp::Reverse<(u32, i64)>;
fn admit(heap: &mut BinaryHeap<Rank>, value: Rank, k: usize) {
    if heap.len() < k {
        heap.push(value)
    } else if let Some(mut worst) = heap.peek_mut()
        && value < *worst
    {
        *worst = value;
    }
}
/// File-aligned partitions keep each file's best score in exactly one bounded heap.
fn shortlist(
    bank: &[Row],
    prompts: &[Prompt<'_>],
    query: &Query,
    cancel: &AtomicBool,
    candidates: &Candidates<'_>,
) -> Result<BinaryHeap<Rank>> {
    let opt = &query.options;
    let k = (opt.limit * 3).max(50);
    let band = codec::band(opt.mode);
    let weights = opt.weights.values().map(f32::from);
    let total = weights.iter().sum::<f32>().max(1.);
    let weights = weights.map(|v| v / total);
    let custom: Vec<_> = if opt.mode == Mode::Custom {
        prompts
            .iter()
            .map(|p| (p.f, ranking::scales(&p.f.values, p.scale)))
            .collect()
    } else {
        vec![]
    };
    let rank = |rows: &[Row]| -> Result<BinaryHeap<Rank>> {
        let mut result = BinaryHeap::with_capacity(k);
        let mut pos = 0;
        while pos < rows.len() {
            check(cancel)?;
            let id = rows[pos].id;
            if !candidates.includes(id) {
                while pos < rows.len() && rows[pos].id == id {
                    pos += 1;
                }
                continue;
            }
            let mut best = 0f32;
            while pos < rows.len() && rows[pos].id == id {
                let row = &rows[pos];
                pos += 1;
                if opt.mode == Mode::Custom {
                    let row_scale = ranking::scales(&row.values, row.scale);
                    for (feature, scales) in &custom {
                        best = best.max(ranking::custom(
                            &feature.values,
                            &row.values,
                            scales,
                            &row_scale,
                            weights,
                        ));
                    }
                    continue;
                }
                let scale = if opt.mode == Mode::Overall {
                    row.scale
                } else {
                    codec::inv(&row.values, opt.mode)
                };
                for p in prompts {
                    let score = match opt.mode {
                        Mode::Pitch => ranking::coarse_pitch(&p.f.values, &row.values),
                        _ => {
                            codec::dot(&row.values[band.clone()], &p.f.values[band.clone()]) as f32
                                * scale
                                * p.scale
                        }
                    };
                    best = best.max(score);
                }
            }
            admit(&mut result, std::cmp::Reverse((best.to_bits(), id)), k);
        }
        Ok(result)
    };
    if bank.len() < 32768 {
        return rank(bank);
    }
    let cpus = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    let n = bank.len().div_ceil(cpus);
    std::thread::scope(|scope| {
        let mut threads = vec![];
        let mut start = 0;
        while start < bank.len() {
            let mut end = (start + n).min(bank.len());
            while end < bank.len() && bank[end].id == bank[end - 1].id {
                end += 1;
            }
            let block = &bank[start..end];
            let rank = &rank;
            threads.push(scope.spawn(move || rank(block)));
            start = end;
        }
        let mut result = BinaryHeap::with_capacity(k);
        for thread in threads {
            for entry in thread
                .join()
                .map_err(|_| Error::Database("Audio search worker failed".into()))??
            {
                admit(&mut result, entry, k);
            }
        }
        Ok(result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(id: i64, scores: &[f32]) -> (Hit, i64) {
        let matches = scores
            .iter()
            .enumerate()
            .map(|(index, &score)| Match {
                score,
                ordinal: index as u32 + 1,
                representative: 1,
                range: timbre::Range::default(),
                semitones: 0,
                tone: [0; 8],
            })
            .collect();
        (
            Hit {
                id,
                stamp: id.to_string(),
                rate: 48000,
                events: scores.len() as u32,
                representatives: 1,
                matches,
            },
            id * 10,
        )
    }

    #[test]
    fn timbre_interval_cutoff_skips_losers_and_backfills_unavailable_files() {
        let mut files = vec![
            candidate(4, &[0.8]),
            candidate(3, &[0.8, 0.7]),
            candidate(2, &[0.9]),
            candidate(1, &[1.0, 0.8, 0.1]),
        ];
        files.extend((5..=300).map(|id| candidate(id, &[0.6])));
        let mut opened = vec![];
        let result = verified_top(files, false, 3, &[], &false.into(), |hit, mtime| {
            assert_eq!(mtime, hit.id * 10);
            opened.push(hit.id);
            Ok(hit.id != 2)
        })
        .unwrap();
        let winners = result
            .iter()
            .map(|h| (h.id, h.matches[0].ordinal))
            .collect::<Vec<_>>();
        assert_eq!(winners, [(1, 1), (1, 2), (3, 1)]);
        assert_eq!(opened, [1, 2, 3]);
    }

    #[test]
    fn timbre_interval_cutoff_preserves_exploration_order_and_cancellation() {
        let files = vec![
            candidate(1, &[1.0]),
            candidate(2, &[0.4, 0.4]),
            candidate(3, &[0.5]),
        ];
        let hits = verified_top(files.clone(), false, 2, &[1], &false.into(), |hit, _| {
            assert_ne!(hit.id, 1);
            Ok(true)
        })
        .unwrap();
        assert_eq!(
            (hits[0].id, hits[1].id, hits[1].matches[0].ordinal),
            (3, 2, 1)
        );
        let stop = AtomicBool::new(false);
        let cancelled = verified_top(files, true, 2, &[], &stop, |hit, _| {
            assert_eq!(hit.id, 1);
            stop.store(true, Ordering::Release);
            Ok(true)
        });
        assert!(matches!(cancelled, Err(Error::Cancelled)));
    }

    #[test]
    fn timbre_parallel_shortlist_keeps_distinct_files_and_excludes_source() {
        let mut rows = vec![];
        for i in 0..12001 {
            let mut values = [0u8; DIMS];
            values[0] = 255;
            values[1] = (i % 256) as u8;
            for _ in 0..3 {
                rows.push(Row {
                    id: i,
                    scale: codec::inv(&values, Mode::Overall),
                    values,
                });
            }
        }
        let f = Feature {
            values: rows[0].values.to_vec(),
            tone: [0; 8],
            duration_ms: 1000,
            peak_hz: 110,
        };
        let mut q = Query::new(Options {
            limit: 10,
            ..Options::default()
        });
        q.refs.push(timbre::Reference {
            id: 0,
            stamp: "0".repeat(64),
            range: Range::default(),
        });
        let prompt = Prompt {
            f: &f,
            shift: 0,
            scale: rows[0].scale,
        };
        let candidates = Candidates {
            omit: q.refs.iter().map(|r| r.id).collect(),
            ..Default::default()
        };
        let ranked = shortlist(&rows, &[prompt], &q, &AtomicBool::new(false), &candidates).unwrap();
        let ids: std::collections::HashSet<_> = ranked.iter().map(|v| v.0.1).collect();
        assert_eq!(ids.len(), 50);
        assert!(!ids.contains(&0));
        assert!(ids.contains(&256));
        assert!(ids.iter().all(|i| *i % 256 <= 1));
    }
}

/// Opt-in performance fixture. Synthetic data only, no filesystem or production library access.
#[cfg(test)]
#[test]
#[ignore = "1.8 GB resident RAM; run with --release --ignored --nocapture"]
fn timbre_million_representatives() {
    use std::time::Instant;
    const FILES: usize = 1_115_376;
    let mut rows = Vec::with_capacity(FILES * 4);
    let mut seed = 927u32;
    for id in 0..FILES {
        for _ in 0..4 {
            let mut values = [0u8; DIMS];
            for b in values.chunks_exact_mut(4) {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                b.copy_from_slice(&seed.to_le_bytes());
            }
            values[0] = 255;
            rows.push(Row {
                id: id as i64,
                scale: codec::inv(&values, Mode::Overall),
                values,
            });
        }
    }
    for (mode, transpose, repeats) in [
        (Mode::Overall, false, 100),
        (Mode::Overall, true, 20),
        (Mode::Custom, false, 20),
        (Mode::Custom, true, 20),
    ] {
        let mut times = vec![];
        let q = Query::new(Options {
            limit: 10,
            mode,
            transpose,
            ..Options::default()
        });
        for i in 0..repeats + 3 {
            let sample = &rows[i * 919];
            let f = Feature {
                values: sample.values.to_vec(),
                duration_ms: 900,
                tone: [255; 8],
                peak_hz: 0,
            };
            let now = Instant::now();
            let projections = ranking::projections(&[f], transpose);
            let prompts: Vec<_> = projections
                .iter()
                .map(|(shift, f)| Prompt {
                    f,
                    shift: *shift,
                    scale: codec::inv(&f.values, mode),
                })
                .collect();
            let result = shortlist(
                &rows,
                &prompts,
                &q,
                &AtomicBool::new(false),
                &Candidates::default(),
            )
            .unwrap();
            if i >= 3 {
                times.push(now.elapsed().as_secs_f64() * 1000.);
            }
            assert_eq!(result.len(), 50);
            assert_eq!(result.iter().max_by_key(|x| x.0.0).unwrap().0.1, sample.id);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "Timbre hot shortlist: {mode:?} transpose {transpose}, {FILES} files, {} reps, {repeats} queries, P50 {:.2} ms, P95 {:.2} ms",
            rows.len(),
            times[repeats / 2 - 1],
            times[repeats * 95 / 100 - 1]
        );
    }
}
