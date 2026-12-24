//! Directing many real agents. Only what doesn't need a tree yet: they can't start others, are
//! only told something when they have ended, and what they make isn't drawn.

use std::collections::HashSet;

use akash_proto::{
    MadeId, MadeList, MadePage, MadeQuery, PictureOf, RunNews, RunSaid, RunSay, RunSince, RunUnsay,
};

use crate::{Drawn, Error, Result, news, runs::Runs, standing::standing};

const NOT_YET: Error = Error::Invalid(
    "Agents can't be told anything while they work yet. Stop one, and say it when it goes on.",
);
const NOT_DRAWN: Error = Error::Missing("AkashOS doesn't draw what agents make yet.");

impl Runs {
    pub fn say(&self, _: RunSay) -> Result<RunSaid> {
        Err(NOT_YET)
    }

    pub fn unsay(&self, _: &RunUnsay) -> Result<RunSaid> {
        Err(NOT_YET)
    }

    pub fn made(&self, _: &MadeQuery) -> Result<MadeList> {
        Ok(MadeList {
            made: Vec::new(),
            more: false,
        })
    }

    pub fn picture(&self, _: &PictureOf) -> Result<Drawn> {
        Err(NOT_DRAWN)
    }

    pub fn page(&self, _: &MadeId) -> Result<MadePage> {
        Err(NOT_DRAWN)
    }

    /// Over all granted projects, and those that only their runs still know.
    pub fn news(&self, asked: RunSince) -> RunNews {
        let office = &self.0;
        let granted = office.places.iter().map(|place| {
            let identity = place.project.identity();
            let name = place.project.name().to_owned();
            (identity.to_owned(), Some(place.id.clone()), name)
        });
        let mut projects: Vec<_> = granted.collect();
        let mut known: HashSet<String> = projects.iter().map(|(id, ..)| id.clone()).collect();
        for record in office.records(|_| true) {
            if known.insert(record.project.clone()) {
                projects.push((record.project, None, record.project_name));
            }
        }
        projects.sort_by(|a, b| (&a.2, &a.0).cmp(&(&b.2, &b.0)));

        let here = projects.into_iter().map(|(identity, id, name)| {
            let runs = office.views(|record| record.project == identity);
            news::Here {
                standing: standing(runs.clone()),
                made: 0,
                runs,
                id,
                name,
            }
        });
        news::news(office.kernel.now_ms(), asked.since_ms, here.collect())
    }
}
