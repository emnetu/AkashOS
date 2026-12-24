//! A question that AkashOS answers from what it keeps itself. No model takes part, so the line
//! says where the answer comes from.

use akash_answers::{Day, Question};
use akash_proto::{Deed, MachineQuestion, Offer};

use super::{Here, called, offer};
use crate::about;

pub(crate) fn offers(text: &str, here: &Here) -> Vec<Offer> {
    let Some(question) = about(text, None) else {
        return vec![];
    };
    let when = |day: Day| match day {
        Day::Yesterday => " yesterday",
        Day::LastNight => " last night",
        Day::Today => " today",
        Day::Last => "",
    };
    let (label, effect) = match question {
        Question::Computer => {
            let about = MachineQuestion::Processor;
            let effect = "What your terminals and AkashOS use right now.";
            return vec![offer(
                "See what's running",
                effect,
                Deed::ShowMachine { about },
            )];
        }
        Question::Needs { who: true } => (
            "Show who is waiting for you".into(),
            "From your agents and your mail. No model takes part.",
        ),
        Question::Needs { who: false } => (
            "Show what needs you".into(),
            "From your agents, mail, tasks and calendar. No model takes part.",
        ),
        Question::Stopped(day) => (
            format!("Show where you stopped{}", when(day)),
            "From what you saved and committed. No model takes part.",
        ),
        Question::Agents(None) => (
            "Show what the agents are doing".into(),
            "From what they do here. No model takes part.",
        ),
        Question::Agents(Some(day)) => (
            format!("Show what the agents did{}", when(day)),
            "From what they did here. No model takes part.",
        ),
        // Every place where a name stands is what a search finds, and that is exact.
        Question::Uses(Some(name)) => {
            let place = here.place().filter(|place| place.project.is_some());
            let within = place.map_or(String::new(), |place| format!(" in {}", called(place)));
            let deed = Deed::Find {
                project: place.and_then(|place| place.project.clone()),
                words: format!("find {name}"),
            };
            let label = format!("Find “{name}”{within}");
            return vec![offer(label, "Every line with this name.", deed)];
        }
        Question::Uses(None) | Question::Unseen(_) => return vec![],
    };
    let request = text.trim().to_owned();
    vec![offer(label, effect, Deed::Ask { request })]
}
