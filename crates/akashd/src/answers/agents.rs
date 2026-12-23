//! What the agents did, from what AkashOS wrote down while they worked.

use std::{cmp::Reverse, sync::Arc};

use akash_answers::{Answer, Clock, Day, Worked};
use akash_run::Error;

use super::wait;
use crate::Services;

/// Nobody has this many at work in one day, and all they ever did would take long to read.
const LATEST: usize = 200;

pub async fn agents(services: &Arc<Services>, day: Option<Day>, clock: Clock) -> Option<Answer> {
    let answer = wait(services, move |services| {
        let mut runs = services.runs.since(0).runs;
        runs.sort_by_key(|run| Reverse(run.last.at_ms));
        runs.truncate(LATEST);
        let mut known = Vec::new();
        for run in runs {
            match services.runs.get(&run.run_id) {
                Ok(detail) => known.push(Worked {
                    run: detail.run,
                    steps: detail.steps,
                }),
                // It was removed just now.
                Err(Error::Missing(_)) => {}
                Err(error) => {
                    tracing::error!(%error, "what an agent did could not be read");
                    return None;
                }
            }
        }
        Some(akash_answers::agents(day, &known, clock))
    });
    answer.await.flatten()
}
