//! Writing a file to disk, and taking that back.

use akash_proto::{CreatePath, FileRevision, ProjectFile, ProjectId, SaveConflict, SaveFile};
use leptos::{prelude::*, task::spawn_local};

use super::{
    super::agents,
    draft::Standing,
    service,
    state::{File, State, Work},
    text::{Line, Span, Text, same, split},
};
use crate::live::Refused;

/// Follows whatever went wrong with a save.
const SAFE: &str = "Your draft is here.";

impl Work {
    /// Saves the file someone is in, and no other. If there is nothing to save, it says so.
    pub fn save(&self) {
        let is_there = |file: &File| file.state.get_untracked() == State::Ready;
        let Some(file) = self.current.get_untracked().filter(is_there) else {
            return;
        };
        let draft = file.draft;
        if draft.saving.get_untracked() {
            draft.again.set_value(true);
            return;
        }
        match draft.standing.get_untracked() {
            Standing::Two => self.to_choice(file),
            Standing::Saved if !file.gone.get_untracked() => {
                draft.say("Already saved. No files changed.");
            }
            Standing::Saved | Standing::Draft => spawn_local(self.put_down(file)),
        }
    }

    /// Takes back the save that led to this revision.
    pub fn take_back(&self, file: File, revision: String) {
        self.go_on(file);
        spawn_local(self.undo_save(file, revision));
    }

    async fn put_down(self, file: File) {
        let draft = file.draft;
        draft.saving.set(true);
        loop {
            draft.again.set_value(false);
            let is_saved = self.put_once(file).await;
            // Whoever pressed again meanwhile means what they typed since.
            let is_more = draft.standing.get_untracked() == Standing::Draft;
            if !(is_saved && is_more && draft.again.get_value()) {
                break;
            }
        }
        draft.saving.set(false);
        self.area.world.stream.listen_again();
    }

    async fn put_once(self, file: File) -> bool {
        let Some(project_id) = self.project() else {
            let told = format!("Not saved. This project isn’t open any more. {SAFE}");
            file.draft.say(told);
            return false;
        };
        // What was asked before this would come back older.
        file.next_turn();
        let (sent, text) = file.sends();
        let answer = match file.gone.get_untracked() {
            true => create(project_id, file, text).await,
            false => {
                let question = SaveFile {
                    project_id: project_id.clone(),
                    path: file.path.get_value(),
                    revision: file.revision.get_value(),
                    text: text.clone(),
                    keep_final_newline: false,
                    allow_private: file.private.get_value(),
                };
                match service::ask("/api/live/save", &question, None).await {
                    // It was deleted meanwhile, and saving brings it back.
                    Err(Refused {
                        status: Some(404), ..
                    }) => create(project_id, file, text).await,
                    answer => answer,
                }
            }
        };
        match answer {
            Ok(saved) => {
                // One that was only put back keeps what was known before.
                if let Some(last) = file.changes(&sent, js_sys::Date::now() as i64) {
                    file.draft.last.set_value(Some(last));
                }
                let is_back = file.gone.get_untracked();
                file.arrived_there(sent, saved);
                self.was_changed(file, if is_back { Change::Back } else { Change::Saved });
                true
            }
            Err(refused) => {
                let is_back = file.gone.get_untracked() && refused.status == Some(409);
                file.stayed_here(refused);
                if is_back {
                    // Somebody else put it back, so there are two versions again.
                    self.read(file);
                }
                false
            }
        }
    }

    async fn undo_save(self, file: File, revision: String) {
        let Some(project_id) = self.project() else {
            return;
        };
        let draft = file.draft;
        draft.saving.set(true);
        file.next_turn();
        let question = FileRevision {
            project_id,
            path: file.path.get_value(),
            revision,
            allow_private: file.private.get_value(),
        };
        match service::ask::<ProjectFile>("/api/live/undo", &question, None).await {
            Ok(before) => {
                file.is_at(before.revision);
                file.saved(split(&before.text).0);
                draft.last.set_value(None);
                draft.say("Save undone. Your changes are back in the draft.");
                self.was_changed(file, Change::Undone);
            }
            Err(Refused {
                status: Some(409), ..
            }) => draft.say(
                "There are newer edits. Undoing this would erase them. Your copy is unchanged.",
            ),
            Err(refused) => draft.say(format!("Not undone. {}", refused.message)),
        }
        draft.saving.set(false);
        self.area.world.stream.listen_again();
    }

    fn was_changed(self, file: File, change: Change) {
        let path = file.path.get_value();
        let name = path.rsplit('/').next().unwrap_or(&path);
        let project = self.place.name.get_untracked();
        agents::undo_elsewhere(self.area.world, change.way_back(name, &project));
    }
}

/// What was last done to a file on disk. The history of the store knows nothing of it.
#[derive(Clone, Copy)]
enum Change {
    Saved,
    Undone,
    /// It was deleted while it was open here, and saving wrote it again.
    Back,
}

impl Change {
    /// What `Ctrl Z` says outside the text, where it would take back something older.
    fn way_back(self, name: &str, project: &str) -> String {
        let button = match self {
            Self::Saved => "Undo save",
            Self::Undone => "Save",
            Self::Back => {
                return format!(
                    "Saving put {name} in {project} back on disk. That can't be undone."
                );
            }
        };
        format!("The last change was to {name} in {project}. Open it and press {button}.")
    }
}

/// Puts a file back that was deleted while it was open here.
async fn create(project_id: ProjectId, file: File, text: String) -> Result<ProjectFile, Refused> {
    let question = CreatePath {
        project_id,
        path: file.path.get_value(),
        directory: false,
        text: Some(text),
        allow_private: file.private.get_value(),
    };
    let made = service::ask::<Option<ProjectFile>>("/api/live/create", &question, None).await?;
    made.ok_or_else(|| Refused::from("The service didn’t say what it wrote."))
}

impl File {
    /// What is saved now. Undo stops here on its way back, whatever is typed from now on.
    fn sends(&self) -> (Vec<Line>, String) {
        self.text.update_value(Text::settle);
        self.text
            .with_value(|text| (text.lines().to_vec(), text.whole()))
    }

    /// What was sent is on disk now. The service keeps to the line endings of a file, so what
    /// it wrote can differ from what was sent.
    fn arrived_there(&self, sent: Vec<Line>, saved: ProjectFile) {
        let is_back = self.gone.get_untracked();
        self.gone.set(false);
        self.is_at(saved.revision.clone());
        let written = split(&saved.text).0;
        let mut ended = Text::of(sent.clone());
        ended.end_like(&written, Span::default());
        if same(ended.lines(), &written) {
            self.end_like(&written);
            self.saved(ended.lines().to_vec());
        } else {
            self.saved(sent);
            self.meet(written);
        }
        self.draft.note.set(None);
        self.draft.wrote.set((!is_back).then_some(saved.revision));
    }

    /// Nothing was written. Says why, and what else is on disk.
    fn stayed_here(&self, refused: Refused) {
        let conflict = (refused.status == Some(409))
            .then(|| serde_json::from_str::<SaveConflict>(&refused.body).ok())
            .flatten();
        let Some(SaveConflict { current, .. }) = conflict else {
            let told = format!("Not saved. {} {SAFE}", refused.message);
            self.draft.say(told);
            return;
        };
        self.is_at(current.revision);
        let came = self.meet(split(&current.text).0);
        match (self.draft.standing.get_untracked(), came) {
            // The two versions speak for themselves.
            (Standing::Two, _) => self.draft.note.set(None),
            (Standing::Saved, _) => self.draft.note.set(None),
            (Standing::Draft, Some(came)) => {
                self.draft.say(format!("{came} Ctrl S saves both."));
            }
            (Standing::Draft, None) => {
                self.draft
                    .say(format!("Not saved. {} {SAFE}", refused.message));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::text::{How, Spot};
    use super::*;

    #[test]
    fn a_save_can_be_undone_whenever_what_it_wrote_stands_here() {
        let owner = Owner::new();
        owner.set();
        let file = File::new(1, "src/board.rs");
        let write = |at, text| file.write(Spot::new(0, at), Spot::new(0, at), text, How::Typed);
        let saved = |text: &str, revision: &str| ProjectFile {
            text: text.to_owned(),
            revision: revision.to_owned(),
        };
        file.begin(Text::new("Six rows\n"));
        assert_eq!(file.last_save(), None);

        write(8, ".");
        file.arrived_there(file.sends().0, saved("Six rows.\n", "2"));
        assert_eq!(file.last_save().as_deref(), Some("2"));
        write(9, "x");
        assert_eq!(file.last_save(), None);
        file.undo();
        assert_eq!(file.last_save().as_deref(), Some("2"));

        // It is the last thing that happened to the file only until someone else saves.
        file.is_at("3".to_owned());
        assert_eq!(file.last_save(), None);

        // They typed on while the second save was on its way.
        write(9, "!");
        let (sent, _) = file.sends();
        write(10, "!");
        file.arrived_there(sent, saved("Six rows.!\n", "4"));
        assert_eq!(file.last_save(), None);
        file.undo();
        assert_eq!(file.last_save().as_deref(), Some("4"));
    }
}
