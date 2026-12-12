// crates/audiolib-ai/src/verify.rs
//! Restrict recommendations to matches within one request and search revision.
use audiolib_core::{
    DataProvider, SearchRequest,
    ai_search::{
        AiQueryKind, AiQueryPlan, MAX_AI_LAYERED_RECOMMENDATIONS, MAX_AI_MAIN_RECOMMENDATIONS,
        validate_ai_query,
    },
};
use std::sync::{Arc, atomic::AtomicBool};

/// Verify a generated plan, discarding it if its owner or scope changes.
pub fn verify_plan(
    provider: &dyn DataProvider,
    base: &SearchRequest,
    cancel: &Arc<AtomicBool>,
    plan: &mut AiQueryPlan,
    allow_layers: bool,
    cancelled: impl Fn() -> bool,
) -> audiolib_core::Result<()> {
    if cancelled() {
        return Err(audiolib_core::Error::Cancelled);
    }
    let revision = provider
        .search_revision()?
        .ok_or(audiolib_core::Error::Cancelled)?;
    let has_results = |text: &str| -> audiolib_core::Result<bool> {
        if cancelled() {
            return Err(audiolib_core::Error::Cancelled);
        }
        validate_ai_query(text)?;
        let mut request = base.clone();
        request.query = text.to_owned();
        request.limit = 1;
        request.offset = 0;
        request.cursor = None;
        request.page = None;
        if request.needs_more_search_text() {
            return Ok(false);
        }
        Ok(!provider
            .search_cancellable(&request, cancel.clone())?
            .results
            .is_empty())
    };
    let mut seen = std::collections::HashSet::new();
    let mut verified: Vec<audiolib_core::ai_search::AiQuery> = Vec::new();
    let mut ranked_queries = std::mem::take(&mut plan.queries);
    ranked_queries.retain(|query| allow_layers || query.kind == AiQueryKind::Main);
    // Keep provider ranking across roles. If a later main query duplicates
    // a verified layer, it owns that existing rank slot and provenance.
    for mut query in ranked_queries.iter().cloned() {
        if cancelled() {
            return Err(audiolib_core::Error::Cancelled);
        }
        let mut matched = None;
        for text in short_ai_query_variants(&query.text) {
            if cancelled() {
                return Err(audiolib_core::Error::Cancelled);
            }
            if !seen.insert(ai_query_key(&text)) {
                if let Some(previous) = verified
                    .iter_mut()
                    .find(|previous| ai_query_key(&previous.text) == ai_query_key(&text))
                {
                    if query.kind == AiQueryKind::Main && previous.kind == AiQueryKind::Layer {
                        query.text = text;
                        *previous = query.clone();
                    }
                    break;
                }
                continue;
            }
            if text.split_whitespace().count() == 1 && is_ai_query_modifier(&text) {
                continue;
            }
            if has_results(&text)? {
                matched = Some(text);
                break;
            }
        }
        if let Some(text) = matched {
            // One concise, verified variant represents this source scheme;
            // its reason, layer and provenance remain unchanged.
            query.text = text;
            verified.push(query);
        }
    }
    // Keep the role/rank order apart from its strongest verified single
    // word, preserving the relative order of the remaining schemes.
    if let Some(index) = verified
        .iter()
        .position(|query| query.text.split_whitespace().count() == 1)
    {
        let single = verified.remove(index);
        verified.insert(0, single);
    } else {
        // A ranked scheme's core word may match even when its AND pair
        // does not. Probe original candidates without broadening the scope,
        // retaining the strongest matching source's reason and provenance.
        let mut single = None;
        for query in &ranked_queries {
            if let Some(anchor) = query
                .text
                .split_whitespace()
                .find(|word| !is_ai_query_modifier(word))
                && has_results(anchor)?
            {
                let mut anchored = query.clone();
                anchored.text = anchor.to_owned();
                single = Some(anchored);
                break;
            }
        }
        if let Some(single) = single {
            verified.insert(0, single);
        } else {
            verified.clear();
        }
    }
    let mut final_seen = std::collections::HashSet::new();
    verified.retain(|query| final_seen.insert(ai_query_key(&query.text)));
    let limit = if verified
        .iter()
        .any(|query| query.kind == AiQueryKind::Layer)
    {
        MAX_AI_LAYERED_RECOMMENDATIONS
    } else {
        MAX_AI_MAIN_RECOMMENDATIONS
    };
    if let Some(main) = verified
        .iter()
        .position(|query| query.kind == AiQueryKind::Main)
    {
        if main >= limit {
            let main = verified.remove(main);
            verified.truncate(limit - 1);
            verified.push(main);
        }
    } else {
        // Layer-only hits cannot stand in for the requested main sound.
        verified.clear();
    }
    verified.truncate(limit);
    if verified.iter().all(|query| query.kind == AiQueryKind::Main) {
        verified.truncate(MAX_AI_MAIN_RECOMMENDATIONS);
    }
    if cancelled() || provider.search_revision()? != Some(revision) {
        return Err(audiolib_core::Error::Cancelled);
    }
    plan.queries = verified;
    Ok(())
}

// Long legacy/model queries get at most three core-word alternatives, not
// every pairwise combination. Ordinary manually entered searches are untouched.
fn short_ai_query_variants(text: &str) -> Vec<String> {
    let words = text.split_whitespace().collect::<Vec<_>>();
    if words.len() <= 2 {
        return if words.is_empty() {
            Vec::new()
        } else {
            vec![words.join(" ")]
        };
    }
    let mut seen = std::collections::HashSet::new();
    let core = words
        .into_iter()
        .filter(|word| {
            let normalized = word.to_ascii_lowercase();
            !is_ai_query_modifier(word) && seen.insert(normalized)
        })
        .collect::<Vec<_>>();
    let Some(anchor) = core.first() else {
        return Vec::new();
    };
    let mut variants = Vec::with_capacity(3);
    if let Some(second) = core.get(1) {
        variants.push(format!("{anchor} {second}"));
        if core.last() != Some(second) {
            variants.push(format!("{anchor} {}", core.last().unwrap()));
        }
    }
    variants.push((*anchor).to_owned());
    variants
}

fn is_ai_query_modifier(word: &str) -> bool {
    matches!(
        word.to_ascii_lowercase().as_str(),
        "very"
            | "really"
            | "extremely"
            | "heavy"
            | "heavily"
            | "strong"
            | "strongly"
            | "intense"
            | "loud"
            | "quiet"
            | "soft"
            | "faint"
            | "subtle"
            | "gentle"
            | "distant"
            | "near"
            | "nearby"
            | "close"
            | "far"
            | "remote"
            | "large"
            | "big"
            | "small"
            | "huge"
            | "massive"
            | "tiny"
            | "constant"
            | "steady"
            | "continuous"
            | "sustained"
            | "scifi"
            | "sci-fi"
            | "low"
            | "high"
            | "sub"
            | "deep"
    )
}

/// Canonical key for an unordered conjunction.
pub fn ai_query_key(text: &str) -> String {
    let mut words = text
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>();
    words.sort_unstable();
    words.dedup();
    words.join(" ")
}
