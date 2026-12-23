//! Questions that nothing AkashOS keeps can answer. It says so, says what it does see, and
//! offers what it can answer.

use crate::{Answer, Subject};

pub fn unseen(subject: Subject) -> Answer {
    let (says, next): (_, &[&str]) = match subject {
        Subject::Computer => (
            "I can't know that. Of this computer I only see how busy it is, and that for one hour.",
            &["Why is my computer slow?"],
        ),
        Subject::Work => (
            "I can't know that. Builds and tests aren't recorded, only what you save here and what \
             is committed.",
            &[
                "Where did I stop yesterday?",
                "What did the agents do last night?",
            ],
        ),
        Subject::Agents => (
            "I can't know that. Of the agents I only see what they read, changed and asked here.",
            &[
                "What did the agents do last night?",
                "What are the agents doing?",
            ],
        ),
        Subject::Project => (
            "I can't know that. Of a project I only see its files, its commits and its agents.",
            &[
                "Where did I stop yesterday?",
                "What did the agents do last night?",
            ],
        ),
    };
    Answer::unread(says).then(next)
}

/// Looking for a name works where one types, but its places aren't an answer yet.
pub fn uses() -> Answer {
    Answer::unread(
        "I can't answer that yet. Type \"find\" and the name, and I look for it in this project.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Clock, Question, read};

    #[test]
    fn it_says_what_it_cannot_know_and_offers_only_what_it_can() {
        let clock = Clock {
            now_ms: 5_000,
            utc_offset_min: 0,
        };
        let all = [
            Subject::Computer,
            Subject::Work,
            Subject::Agents,
            Subject::Project,
        ];
        for subject in all {
            let view = unseen(subject).view("a-1".into(), "Why?".into(), clock);
            assert_eq!(akash_cards::check_view(&view), Ok(()));
            assert!(view.title.starts_with("I can't know that. "));
            for next in &view.followups {
                let meant = read(next);
                let known = !matches!(meant, None | Some(Question::Unseen(_)));
                assert!(known, "{next} leads nowhere");
            }
        }
    }
}
