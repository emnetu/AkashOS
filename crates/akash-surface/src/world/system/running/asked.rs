//! What the words in the asking field say about the computer: that it's slow, or what runs.
//!
//! `Enter` takes the first line, so every single word has to be about that: "Why is the
//! harbour so busy in June?" is a question for somebody else. A word that is more often the
//! name of a file, like "process", isn't enough alone.

use akash_proto::{Deed, MachineQuestion, Offer};
use leptos::prelude::*;

use crate::world::{
    areas::Words,
    state::World,
    system::{
        asked::{ASKING, has, only, words},
        load::words::SEE,
        machine::Machine,
    },
};

#[rustfmt::skip]
const AROUND: &[&str] = &[
    "again", "any", "anything", "at", "been", "being", "by", "currently", "else", "end", "feel",
    "feels", "for", "from", "getting", "got", "here", "in", "kill", "moment", "most", "much", "of",
    "open", "our", "really", "right", "see", "show", "so", "some", "something", "still", "stop",
    "such", "suddenly", "tell", "there", "thing", "things", "today", "too", "up", "very", "whatever",
];
const COMPUTER: &[&str] = &[
    "computer",
    "computers",
    "cpu",
    "fan",
    "fans",
    "laptop",
    "mac",
    "machine",
    "memory",
    "notebook",
    "pc",
    "processor",
    "ram",
];
const SLOW: &[&str] = &[
    "freezes",
    "freezing",
    "lag",
    "lagging",
    "laggy",
    "lags",
    "slow",
    "slowly",
    "sluggish",
    "stutters",
    "stuttering",
];
/// These mean the computer only beside a "why", or beside its name.
const LIKE_SLOW: &[&str] = &["busy", "hot", "loud", "noisy", "slower", "warm"];
const WHO: &[&str] = &["what", "whatever", "whats", "which", "who", "whos"];
const TAKES: &[&str] = &[
    "eating", "eats", "hogging", "hogs", "running", "runs", "slowing", "slows", "takes", "taking",
    "uses", "using",
];
const USE: &[&str] = &["doing", "load", "usage", "use", "used"];
/// What people call such a list elsewhere, in one word or in two.
const LISTS: &[&str] = &["htop", "processes"];
const LONGER_LISTS: &[[&str; 2]] = &[
    ["activity", "monitor"],
    ["resource", "monitor"],
    ["running", "process"],
    ["system", "monitor"],
    ["task", "manager"],
];

pub fn offers(world: World, typed: &Words) -> Option<Offer> {
    if world.sample || !is_meant(typed) {
        return None;
    }
    // Nothing may move under a hand, so it stays what it was when the words were typed.
    let why = untrack(|| Machine::of(world).why(world));
    let effect = match why {
        Some(why) => why.trim_end_matches('.').to_owned(),
        None => "What your terminals and AkashOS use right now".into(),
    };
    let about = MachineQuestion::WhySlow;
    Some(Offer {
        label: SEE.into(),
        effect,
        way_back: true,
        deed: Deed::ShowMachine { about },
    })
}

fn is_meant(typed: &Words) -> bool {
    let words = words(&typed.text);
    let said: Vec<&str> = words.iter().map(String::as_str).collect();
    // Its own name, or the beginning of it.
    if typed.text.len() > 2 && !said.is_empty() && typed.fit(SEE) {
        return true;
    }
    let is_list = |two: &[&str]| LONGER_LISTS.iter().any(|list| list == two);
    let lists = has(&said, LISTS) || said.windows(2).any(is_list);
    let parts = LONGER_LISTS.as_flattened();
    let known = [
        ASKING, AROUND, COMPUTER, SLOW, LIKE_SLOW, WHO, TAKES, USE, LISTS, parts,
    ];
    if !only(&said, &known) {
        return false;
    }
    let computer = has(&said, COMPUTER);
    lists
        || has(&said, SLOW)
        || has(&said, LIKE_SLOW) && (computer || has(&said, &["why"]))
        || has(&said, TAKES) && (computer || has(&said, WHO))
        || has(&said, USE) && computer
        || matches!(said.as_slice(), ["cpu" | "ram"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_ask_about_their_computer_in_many_ways_and_about_other_things_as_well() {
        let about = "why is it slow?; Why is it so slow; it's slow; this is really slow; slow;
            everything is slow today; my computer is slow; is my laptop slow?; why does it lag?;
            why is my laptop so hot?; the fans are loud; why is it so loud; pc is busy;
            what's running?; What is running right now; what’s running on my computer;
            what is using my computer?; what's using the cpu; who is hogging the processor?;
            what takes the memory; what's slowing it; stop whatever is eating my ram;
            cpu; ram; cpu usage; memory use; how much memory is used; what is my computer doing?;
            task manager; open the task manager; Activity Monitor; htop; processes;
            show me running processes; see what's running; running; see what";
        for text in about.split(';').map(str::trim) {
            assert!(is_meant(&Words::new(text)), "{text:?}");
        }
        let other = "; ru; why; it; why is the harbour so busy in June?; it's hot; busy; loud;
            Slow Harbor; slow down the animation; make it slower; process; processor; memory; task;
            manager; monitor; what's running late today?; run the tests; run it; stop it; use tabs;
            what should I use?; what takes so long; what's my computer called?; open the mac photo;
            who runs the ferry?; what is it?; what's in my memory; a new computer";
        for text in other.split(';').map(str::trim) {
            assert!(!is_meant(&Words::new(text)), "{text:?}");
        }
    }
}
