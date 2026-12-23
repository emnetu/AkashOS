//! Writing a file to disk, and taking that back.

use akash_proto::{CreatePath, FileRevision, ProjectFile, ProjectId, SaveConflict, SaveFile};
use leptos::{prelude::*, task::spawn_local};

use super::{
    draft::{Note, Standing, Undo},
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
                // The save before this one can still be taken back.
                let undo = |note: &Option<Note>| note.as_ref()?.undo.clone();
                let undo = draft.note.with_untracked(undo);
                draft.say("Already saved. No files changed.", undo);
            }
            Standing::Saved | Standing::Draft => spawn_local(self.put_down(file)),
        }
    }

    /// Takes back a save or a choice.
    pub fn take_back(&self, file: File, undo: Undo) {
        match undo {
            Undo::Choice => file.undo_choice(),
            Undo::Save(revision) => spawn_local(self.undo_save(file, revision)),
        }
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
            file.draft.say(told, None);
            return false;
        };
        // What was asked before this would come back older.
        file.next_turn();
        let sent = file.text.with_value(|text| text.lines().to_vec());
        let text = file.text.with_value(Text::whole);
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
                file.arrived_there(sent, saved);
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
                file.revision.set_value(before.revision);
                file.saved(split(&before.text).0);
                draft.say("Save undone. Your changes are back in the draft.", None);
            }
            Err(Refused {
                status: Some(409), ..
            }) => draft.say(
                "There are newer edits. Undoing this would erase them. Your copy is unchanged.",
                None,
            ),
            Err(refused) => draft.say(format!("Not undone. {}", refused.message), None),
        }
        draft.saving.set(false);
        self.area.world.stream.listen_again();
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
    /// What was sent is on disk now. The service keeps to the line endings of a file, so what
    /// it wrote can differ from what was sent.
    fn arrived_there(&self, sent: Vec<Line>, saved: ProjectFile) {
        let is_back = self.gone.get_untracked();
        self.gone.set(false);
        self.revision.set_value(saved.revision.clone());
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
        if self.draft.is_open() {
            // They typed on, and that is a draft of its own.
            self.draft.note.set(None);
        } else {
            let undo = (!is_back).then_some(Undo::Save(saved.revision));
            self.draft.say("", undo);
        }
    }

    /// Nothing was written. Says why, and what else is on disk.
    fn stayed_here(&self, refused: Refused) {
        let conflict = (refused.status == Some(409))
            .then(|| serde_json::from_str::<SaveConflict>(&refused.body).ok())
            .flatten();
        let Some(SaveConflict { current, .. }) = conflict else {
            let told = format!("Not saved. {} {SAFE}", refused.message);
            self.draft.say(told, None);
            return;
        };
        self.revision.set_value(current.revision);
        let came = self.meet(split(&current.text).0);
        match (self.draft.standing.get_untracked(), came) {
            // The two versions speak for themselves.
            (Standing::Two, _) => self.draft.note.set(None),
            (Standing::Saved, _) => self.draft.note.set(None),
            (Standing::Draft, Some(came)) => {
                self.draft.say(format!("{came} Ctrl S saves both."), None);
            }
            (Standing::Draft, None) => {
                self.draft
                    .say(format!("Not saved. {} {SAFE}", refused.message), None);
            }
        }
    }
}
