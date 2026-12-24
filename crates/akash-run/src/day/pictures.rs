//! Pictures and pages of the day. The pictures were made for it and belong to AkashOS.

use akash_proto::{MadeFile, MadeId, MadeWhat, PictureSize};

use super::told::{Agent, Picture, PictureKind, Step, Told};

/// One version of something that an agent made.
#[derive(Debug, Clone)]
pub struct Version {
    pub id: MadeId,
    pub file: MadeFile,
    pub version: u32,
    pub before: Option<MadeId>,
    pub path: String,
    pub what: MadeWhat,
    pub title: String,
    pub says: String,
}

/// The oldest picture of the same thing gives them all their name.
fn mark(picture: &Picture) -> &str {
    picture.replaces.as_deref().unwrap_or(&picture.id)
}

pub fn path_of(picture: &Picture) -> String {
    match picture.kind {
        PictureKind::Picture => format!("pictures/{}.svg", mark(picture)),
        PictureKind::Page => format!("pages/{}.html", mark(picture)),
    }
}

/// What a step made. One that shows a thing before and after made both.
pub fn made_by(agent: &Agent, step: &Step, picture: &Picture) -> Vec<String> {
    let Some(before) = &picture.before else {
        return vec![picture.id.clone()];
    };
    if step.earlier {
        return vec![before.id.clone()];
    }
    let mut steps = agent.steps.iter();
    let known = steps.any(|it| it.earlier && it.picture.as_ref() == Some(&picture.id));
    let before = (!known).then(|| before.id.clone());
    before.into_iter().chain([picture.id.clone()]).collect()
}

/// Everything that is made in the day, in every version.
pub fn versions(told: &Told) -> Vec<Version> {
    let mut versions = Vec::new();
    for picture in &told.pictures {
        let (width, height) = (picture.width, picture.height);
        let latest = Version {
            id: MadeId(picture.id.clone()),
            file: MadeFile(mark(picture).into()),
            version: 1,
            before: None,
            path: path_of(picture),
            what: match picture.kind {
                PictureKind::Picture => MadeWhat::Picture { width, height },
                PictureKind::Page => MadeWhat::Page { scripts: true },
            },
            title: picture.title.clone(),
            says: picture.why.clone(),
        };
        let own = picture.before.as_ref().map(|before| before.id.clone());
        let Some(before) = own.clone().or(picture.replaces.clone()) else {
            versions.push(latest);
            continue;
        };
        versions.extend(own.map(|id| Version {
            id: MadeId(id),
            title: before_title(told, picture),
            says: String::new(),
            ..latest.clone()
        }));
        versions.push(Version {
            version: 2,
            before: Some(MadeId(before)),
            ..latest
        });
    }
    versions
}

/// The step that made it says what it was called: "Made a picture: The boat, without a wake".
fn before_title(told: &Told, picture: &Picture) -> String {
    let mut steps = told.agents.iter().flat_map(|agent| &agent.steps);
    let step = steps.find(|it| it.earlier && it.picture.as_ref() == Some(&picture.id));
    let title = step.and_then(|step| Some(step.line.split_once(": ")?.1));
    title.unwrap_or(&picture.title).into()
}

macro_rules! pictures {
    ($($id:literal)*) => {
        /// What it looks like, as WebP.
        pub fn bytes(id: &MadeId, size: PictureSize) -> Option<&'static [u8]> {
            let (small, whole): (&[u8], &[u8]) = match id.0.as_str() {
                $($id => (
                    include_bytes!(concat!("../../day/pictures/small/", $id, ".webp")),
                    include_bytes!(concat!("../../day/pictures/", $id, ".webp")),
                ),)*
                _ => return None,
            };
            Some(match size {
                PictureSize::Small => small,
                PictureSize::Whole => whole,
            })
        }
    };
}

pictures! {
    "boat-turning" "boat-turning-before" "dusk" "eleven-houses" "five-evenings"
    "fourteen-houses" "harbour-first-cut" "lighter-coats" "night-moon" "night-windows"
    "nine-people" "row-yourself" "sleep-timer" "stop-button" "stop-button-before"
    "twelve-labels"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::day::{clock::Clock, told::told};

    #[test]
    fn every_version_has_a_picture_and_leads_to_the_one_before() {
        let versions = versions(&told(&Clock::unmoved("15:20")));
        assert_eq!(versions.len(), 16);
        for version in &versions {
            for size in [PictureSize::Small, PictureSize::Whole] {
                let bytes = bytes(&version.id, size).unwrap();
                assert!(bytes.starts_with(b"RIFF") && bytes[8..12] == *b"WEBP");
            }
            let before = version.before.as_ref().map(|id| {
                let mut versions = versions.iter();
                versions.find(|it| it.id == *id).unwrap()
            });
            assert_eq!(version.version, if before.is_some() { 2 } else { 1 });
            assert!(before.is_none_or(|it| it.file == version.file && it.path == version.path));
        }
        let titles = versions.iter().filter(|it| it.file.0 == "boat-turning");
        let titles: Vec<_> = titles.map(|it| it.title.as_str()).collect();
        assert_eq!(titles, ["The boat, without a wake", "The boat turning"]);
    }
}
