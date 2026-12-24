//! The pictures and pages that agents made, as the person looks through them.

use akash_proto::{Made, MadeList, MadeQuery, RunId};

/// How many there are at once, without a wish and at most.
const SHOWN: u32 = 60;
const MOST: u32 = 200;

/// Those that were asked for, the newest first. `after` is the one that
/// [`MadeQuery::before`] names, also when a newer version has taken its place by now.
pub(crate) fn listed(made: Vec<&Made>, query: &MadeQuery, after: Option<&Made>) -> MadeList {
    let order = |made: &Made| (made.at_ms, made.made_id.0.clone());
    let wanted = |made: &&Made| {
        let here = &query.project_id;
        let by = |run: &RunId| made.by.iter().any(|by| by.run_id == *run);
        (here.is_none() || made.project_id == *here)
            && query.run_id.as_ref().is_none_or(by)
            && query.since_ms.is_none_or(|since| made.at_ms >= since)
            && after.is_none_or(|after| order(made) < order(after))
    };
    let mut made: Vec<&Made> = made.into_iter().filter(wanted).collect();
    made.sort_by_key(|made| std::cmp::Reverse(order(made)));
    let shown = query.limit.unwrap_or(SHOWN).clamp(1, MOST) as usize;
    MadeList {
        more: made.len() > shown,
        made: made.into_iter().take(shown).cloned().collect(),
    }
}
