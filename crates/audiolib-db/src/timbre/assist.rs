// crates/audiolib-db/src/timbre/assist.rs
//! Candidate membership, late fusion, and bounded evidence computed from the existing DSP store.
use super::*;
use audiolib_core::{
    similarity::{Channel, Clip, Clips, Evidence, Ranked, Request, Response, Summary},
    timbre::{Feature, Hit, MAX_HITS, Options, Reference},
};
use std::collections::{BTreeMap, HashMap};
fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(Error::Cancelled)
    } else {
        Ok(())
    }
}
fn stale() -> Error {
    Error::Validation("Audio or index changed. Refresh and retry".into())
}

/// Resolve a completed scan on the authoritative provider. Never fall back to all roots.
pub fn scanned_folder(db: &dyn DataProvider, session: i64) -> Result<i64> {
    let row = db
        .scan_history(32, 0)?
        .into_iter()
        .find(|s| session > 0 && s.id == session && s.state == audiolib_core::ScanState::Completed)
        .ok_or_else(|| Error::Validation("Completed scan unavailable".into()))?;
    db.find_folder_by_path(Path::new(&row.scan_path))?
        .map(|f| f.id)
        .ok_or_else(|| Error::Validation("Scanned folder not in library".into()))
}

/// Analyze or audition exactly the requested intervals without creating any vector database.
pub fn clips(
    db: &dyn DataProvider,
    q: &Clips,
    open: impl Fn(&Source) -> Result<File>,
    cancel: &AtomicBool,
) -> Result<Vec<Clip>> {
    q.validate()?;
    let mut out = Vec::new();
    for item in &q.refs {
        check(cancel)?;
        let file = style::verified_file(db, item.id, &item.stamp, None, &open)?;
        let source = Source::from(&db.get_audio(item.id)?);
        if stamp(&source) != item.stamp {
            return Err(stale());
        }
        let guard = file.try_clone()?;
        let before = version(&guard, &source)?;
        let mut reference = item.clone();
        let (summary, wav_base64, rate) = if let Some(ms) = q.preview_ms {
            let (range, rate, b64) =
                audiolib_audio::timbre::preview::render(file, item.range, ms, cancel)?;
            reference.range = range;
            (None, Some(b64), rate)
        } else {
            let analysis = audiolib_audio::timbre::analyze(file, item.range, 500, cancel)?;
            let event = analysis
                .events
                .iter()
                .max_by_key(|e| e.feature.duration_ms)
                .ok_or_else(|| Error::Validation("No active audio".into()))?;
            reference.range = event.range;
            (
                Some(Summary::from_feature(&event.feature)?),
                None,
                analysis.rate,
            )
        };
        if rate != source.rate || before != version(&guard, &source)? {
            return Err(stale());
        }
        out.push(Clip {
            reference,
            sample_rate: rate,
            summary,
            wav_base64,
        });
    }
    Ok(out)
}
fn indexed_events(conn: &Connection, id: i64, key: &str) -> Result<Vec<codec::Candidate>> {
    let (frames, heads, tails): (i64, Vec<u8>, Vec<u8>) = conn
        .query_row(
            "SELECT frames,heads,tails FROM sounds WHERE id=?1 AND stamp=?2",
            params![id, key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_error)?
        .ok_or_else(stale)?;
    codec::decode(&heads, &tails, frames.try_into().map_err(|_| stale())?)
}
pub(super) fn feedback(
    conn: &Connection,
    db: &dyn DataProvider,
    refs: &[Reference],
    budget: usize,
    open: &impl Fn(&Source) -> Result<File>,
    cancel: &AtomicBool,
) -> Result<Vec<Feature>> {
    let mut features = vec![];
    for r in refs {
        check(cancel)?;
        let mtime = conn
            .query_row(
                "SELECT mtime FROM sounds WHERE id=?1 AND stamp=?2",
                params![r.id, r.stamp],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        let file = style::verified_file(db, r.id, &r.stamp, mtime, open)?;
        if mtime.is_some() {
            let events = indexed_events(conn, r.id, &r.stamp)?;
            if let Some(e) = events.iter().find(|e| e.event.range == r.range) {
                features.push(e.event.feature.clone());
                continue;
            }
            if r.range == Range::default() && !events.is_empty() {
                features.extend(
                    events
                        .into_iter()
                        .filter(|e| e.ordinal == e.representative)
                        .take(budget)
                        .map(|e| e.event.feature),
                );
                continue;
            }
        }
        let a = audiolib_audio::timbre::analyze(file, r.range, 500, cancel)?;
        if a.events.is_empty() {
            return Err(Error::Validation("No active feedback audio".into()));
        }
        features.extend(audiolib_audio::timbre::examples(&a, budget));
    }
    Ok(features)
}
fn affinity(refs: &[Feature], f: &Feature) -> f32 {
    refs.iter()
        .filter_map(|r| ranking::score(r, f, 0, &Options::default()))
        .fold(0., f32::max)
}
fn keyword_fraction(file: &audiolib_core::AudioFile, terms: &[String]) -> f32 {
    if terms.is_empty() {
        return 0.;
    }
    let text = [
        &file.filename,
        &file.tags,
        &file.album,
        &file.bext_description,
        &file.notes,
    ]
    .map(|s| s.to_lowercase())
    .join("\n");
    terms.iter().filter(|s| text.contains(s.as_str())).count() as f32 / terms.len() as f32
}

struct Candidate {
    hit: Hit,
    ranks: [Option<usize>; 2],
    scores: [Option<f32>; 2],
}
impl Index {
    /// Retrieve independently, fuse only identical intervals, and optionally boost Metadata or a preferred library.
    pub fn assist(
        &self,
        db: &dyn DataProvider,
        request: &Request,
        open: impl Fn(&Source) -> Result<File>,
        cancel: &AtomicBool,
    ) -> Result<Response> {
        request.validate()?;
        check(cancel)?;
        let hints = &request.hints;
        let selected = if hints.scope.selected() {
            Some(db.timbre_plan(&[], hints.scope, cancel)?)
        } else {
            None
        };
        let mut passes = vec![selected.as_deref()];
        if hints.prefer {
            passes.push(None);
        }
        let mut query = request.query.clone();
        query.options.limit = MAX_HITS;
        query.options.group_files = false;
        let mut style = request.style.clone();
        if let Some(s) = &mut style {
            s.limit = MAX_HITS;
            s.group_files = false;
            s.explore = query.options.explore;
        }
        let mut warnings = vec![];
        if hints.channel == Channel::Auto && style.is_none() {
            warnings.push("DSP_ONLY".to_string())
        }
        let mut pool = BTreeMap::new();
        for allowed in passes {
            let candidates = search::Candidates {
                allowed,
                omit: hints.negative.iter().map(|r| r.id).collect(),
                ..Default::default()
            };
            let dsp = if hints.channel == Channel::Style128 {
                vec![]
            } else {
                self.search_within(db, &query, &open, cancel, candidates.clone(), true)?
            };
            let learned = if let Some(s) = &style {
                if !self.style_path().try_exists()? && hints.channel == Channel::Auto {
                    vec![]
                } else {
                    match self.style_within(db, s, &open, cancel, candidates) {
                        Err(Error::Validation(_))
                            if hints.channel == Channel::Auto
                                && self.style_status()?.indexed == 0 =>
                        {
                            vec![]
                        }
                        other => other?,
                    }
                }
            } else {
                vec![]
            };
            for (channel, hits) in [dsp, learned].into_iter().enumerate() {
                for (i, hit) in hits.into_iter().enumerate() {
                    let m = &hit.matches[0];
                    let key = (hit.id, m.range.start, m.range.end);
                    let score = m.score;
                    let entry = pool.entry(key).or_insert_with(|| Candidate {
                        hit: hit.clone(),
                        ranks: [None; 2],
                        scores: [None; 2],
                    });
                    if entry.hit.stamp != hit.stamp || entry.hit.rate != hit.rate {
                        return Err(stale());
                    }
                    if entry.ranks[channel].is_none_or(|r| r > i + 1) {
                        entry.ranks[channel] = Some(i + 1);
                        entry.scores[channel] = Some(score);
                    }
                }
            }
        }
        // Style has no pitch or duration gate. Under strict DSP options only fuse
        // evidence for intervals the DSP pass admitted, including its pitch shifts.
        if hints.channel != Channel::Style128
            && (ranking::requires_peak(&query.options) || query.options.strict_duration)
        {
            pool.retain(|_, c| c.ranks[0].is_some());
        }
        let dsp_count = pool.values().filter(|c| c.ranks[0].is_some()).count();
        let style_count = pool.values().filter(|c| c.ranks[1].is_some()).count();
        if style.is_some() && style_count == 0 {
            warnings.push("STYLE_NO_HITS".to_string());
        }
        let terms = hints
            .keyword
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        let conn = self.read_connection()?;
        let mut positive = feedback(&conn, db, &hints.positive, 4, &open, cancel)?;
        let mut negative = feedback(&conn, db, &hints.negative, 4, &open, cancel)?;
        positive.extend(
            hints
                .positive_indices
                .iter()
                .map(|&i| query.features[i].clone()),
        );
        negative.extend_from_slice(&hints.negative_features);
        let mut ranked = vec![];
        let mut last = None;
        let mut events = vec![];
        let mut fraction = 0.;
        for ((id, start, end), Candidate { hit, ranks, scores }) in pool {
            check(cancel)?;
            if last != Some(id) {
                let file = resolve(db, &hit)?;
                events = indexed_events(&conn, id, &hit.stamp)?;
                fraction = keyword_fraction(&file, &terms);
                last = Some(id);
            }
            let f = &events
                .iter()
                .find(|c| c.event.range == Range { start, end })
                .ok_or_else(stale)?
                .event
                .feature;
            let in_scope = selected
                .as_ref()
                .is_some_and(|ids| ids.binary_search(&id).is_ok());
            let pos = affinity(&positive, f);
            let neg = affinity(&negative, f);
            let rrf = ranks
                .iter()
                .flatten()
                .map(|r| 1. / (10. + *r as f32))
                .sum::<f32>();
            let rank_score = rrf
                * (1. + 0.35 * fraction + if in_scope && hints.prefer { 0.5 } else { 0. })
                * (1. + 0.65 * pos.powi(4))
                * (1. - 0.85 * neg.powi(4));
            let evidence = Evidence {
                dsp_rank: ranks[0],
                style_rank: ranks[1],
                dsp_score: scores[0],
                style_score: scores[1],
                keyword_fraction: fraction,
                in_scope,
                positive: pos,
                negative: neg,
                rank_score,
                summary: Summary::from_feature(f)?,
            };
            ranked.push(Ranked { hit, evidence });
        }
        ranked.sort_by(|a, b| {
            b.evidence
                .rank_score
                .total_cmp(&a.evidence.rank_score)
                .then(a.hit.id.cmp(&b.hit.id))
        });
        let mut results: Vec<Ranked> = vec![];
        let mut groups = HashMap::<i64, usize>::new();
        for row in ranked {
            if request.query.options.group_files
                && let Some(&i) = groups.get(&row.hit.id)
            {
                if results[i].hit.matches.len() < MAX_HITS {
                    results[i].hit.matches.extend(row.hit.matches);
                }
            } else if results.len() < request.query.options.limit {
                groups.insert(row.hit.id, results.len());
                results.push(row);
            }
        }
        Ok(Response {
            results,
            dsp_count,
            style_count,
            warnings,
        })
    }
}
