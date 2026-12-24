//! What the day answers where real runs do, as long as nobody changes anything.

use akash_proto::{
    ChangeRules, MadeId, MadeList, MadePage, MadeQuery, MadeWhat, PictureOf, PictureSize,
    ProjectId, Run, RunApply, RunDetail, RunFile, RunGap, RunHurdle, RunId, RunNews, RunPath,
    RunPlan, RunPreview, RunResult, RunReview, RunRules, RunSince, RunStart, RunUpdates, Standing,
};
use base64::{Engine, engine::general_purpose::STANDARD};

use super::{pictures, player::Day};
use crate::{Drawn, Error, Result, news, office::GONE, wall};

const NOT_THERE: Error = Error::Missing("This picture isn't there any more.");
/// The day has no files, so nothing of these can be done with it.
const NO_START: &str = "This is the sample day. No real agent can start here.";
const NO_FILES: Error = Error::Invalid(Day::NO_FILES);

impl Day {
    /// The answer to everything that needs a project's files.
    pub const NO_FILES: &str = "This is the sample day. There are no files behind it.";

    pub fn since(&self, after: u64) -> RunUpdates {
        self.0.now().scene.since(after)
    }

    pub fn get(&self, run: &RunId) -> Result<RunDetail> {
        self.0.now().scene.detail(run).ok_or(GONE)
    }

    pub(crate) fn name_in(&self, project: &ProjectId, run: &RunId) -> Option<String> {
        let run = self.0.now().scene.run(run)?;
        (run.project_id.as_ref() == Some(project)).then_some(run.name)
    }

    pub fn standing(&self, project: &ProjectId) -> Option<Standing> {
        self.0.now().scene.standing(project)
    }

    pub fn made(&self, asked: &MadeQuery) -> Result<MadeList> {
        let now = self.0.now();
        let after = match &asked.before {
            Some(before) => Some(now.scene.made(&before.0).ok_or(NOT_THERE)?),
            None => None,
        };
        Ok(wall::listed(now.scene.latest(), asked, after))
    }

    pub fn picture(&self, asked: &PictureOf) -> Result<Drawn> {
        let bytes = self.drawn(&asked.made_id, asked.size)?;
        Ok(Drawn {
            mime: "image/webp",
            bytes: bytes.into(),
        })
    }

    /// The day's pages are pictures of pages. Nobody wrote the real ones.
    pub fn page(&self, made: &MadeId) -> Result<MadePage> {
        let bytes = self.drawn(made, PictureSize::Whole)?;
        let now = self.0.now();
        let page = |what: &MadeWhat| matches!(what, MadeWhat::Page { .. });
        if !now.scene.made(&made.0).is_some_and(|it| page(&it.what)) {
            return Err(NOT_THERE);
        }
        Ok(MadePage {
            html: format!(
                "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Sample</title>\
                 <style>html,body{{margin:0;height:100%}}img{{display:block;width:100%;\
                 height:100%;object-fit:contain}}</style><img alt=\"A page of the sample day, as \
                 a picture\" src=\"data:image/webp;base64,{}\">",
                STANDARD.encode(bytes)
            ),
            missing: Vec::new(),
        })
    }

    /// Only what somebody has made by now.
    fn drawn(&self, made: &MadeId, size: PictureSize) -> Result<&'static [u8]> {
        let now = self.0.now();
        let there = now.scene.made(&made.0).ok_or(NOT_THERE)?;
        pictures::bytes(&there.made_id, size).ok_or(NOT_THERE)
    }

    pub fn news(&self, asked: RunSince) -> RunNews {
        let now = self.0.now();
        let (runs, made) = (now.scene.runs(), now.scene.latest());
        let projects = now.projects().into_iter().map(|(id, name)| {
            let here = |project: &Option<ProjectId>| project.as_ref() == Some(&id);
            let new = made.iter().filter(|it| it.at_ms >= asked.since_ms);
            news::Here {
                made: new.filter(|it| here(&it.project_id)).count(),
                standing: now.scene.standing(&id),
                runs: runs
                    .iter()
                    .filter(|run| here(&run.project_id))
                    .cloned()
                    .collect(),
                id: Some(id),
                name,
            }
        });
        news::news(self.0.kernel.now_ms(), asked.since_ms, projects.collect())
    }

    pub fn preview(&self, _: RunPlan) -> Result<RunPreview> {
        Ok(RunPreview {
            hurdles: vec![RunHurdle {
                at: RunGap::Room,
                path: None,
                says: NO_START.into(),
            }],
            unsaved: false,
            rules: Vec::new(),
            left_out: Vec::new(),
            left_out_count: 0,
            given_anyway: Vec::new(),
            whole: true,
            blind_spot: None,
            crowd: None,
        })
    }

    pub fn start(&self, _: RunStart) -> Result<Run> {
        Err(Error::Conflict(format!("{NO_START} Nothing was started.")))
    }

    pub fn rules(&self, _: &ProjectId) -> Result<RunRules> {
        Ok(RunRules { rules: Vec::new() })
    }

    pub fn change_rules(&self, _: &ChangeRules) -> Result<RunRules> {
        Err(NO_FILES)
    }

    pub fn review(&self, _: &RunId) -> Result<RunReview> {
        Err(NO_FILES)
    }

    pub fn file(&self, _: &RunPath) -> Result<RunFile> {
        Err(NO_FILES)
    }

    pub fn apply(&self, _: &RunApply) -> Result<RunResult> {
        Err(NO_FILES)
    }

    pub fn undo(&self, _: &RunId) -> Result<RunResult> {
        Err(NO_FILES)
    }
}
