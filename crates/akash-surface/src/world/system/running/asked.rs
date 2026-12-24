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
        load::{Group, words::SEE},
        machine::{Machine, Now},
    },
};

#[rustfmt::skip]
const AROUND: &[&str] = &[
    "again", "any", "at", "been", "being", "by", "currently", "else", "feel", "feels", "for",
    "from", "getting", "got", "here", "in", "moment", "most", "much", "of", "open", "our", "really",
    "right", "see", "show", "so", "some", "still", "such", "suddenly", "tell", "there", "thing",
    "things", "today", "too", "up", "very",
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
#[rustfmt::skip]
const WHO: &[&str] = &["anything", "something", "what", "whatever", "whats", "which", "who", "whos"];
const TAKES: &[&str] = &[
    "eating", "eats", "hogging", "hogs", "running", "runs", "slowing", "slows", "takes", "taking",
    "uses", "using",
];
const USE: &[&str] = &["doing", "load", "usage", "use", "used"];
const MEMORY: &[&str] = &["memory", "ram"];
const TERMINAL: &[&str] = &["terminal", "terminals"];
const END: &[&str] = &["close", "end", "exit", "kill", "quit", "stop"];
/// What people call such a list elsewhere, in one word or in two.
const LISTS: &[&str] = &["htop", "processes"];
const LONGER_LISTS: &[[&str; 2]] = &[
    ["activity", "monitor"],
    ["resource", "monitor"],
    ["running", "process"],
    ["system", "monitor"],
    ["task", "manager"],
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Meant {
    /// Who takes the time and the memory.
    Who,
    /// How much memory is in use. The service has that number.
    Amount,
    /// Stopping or closing a terminal.
    End,
}

pub fn offers(world: World, typed: &Words) -> Option<Offer> {
    let meant = meant(typed).filter(|_| !world.sample)?;
    // Nothing may move under a hand, so it stays what it was when the words were typed.
    let (now, why) = untrack(|| {
        let machine = Machine::of(world);
        (machine.now.get(), machine.why(world))
    });
    let effect = match (meant, now) {
        (Meant::End, Now::Measured(loads))
            if !super::super::sample_or_loading(world)
                && loads.iter().any(|load| load.group == Group::Terminals) =>
        {
            "Stop a terminal there, or close it".into()
        }
        (Meant::End, _) => return None,
        (Meant::Who, _) | (_, Now::Blind) if let Some(why) = why => {
            why.trim_end_matches('.').to_owned()
        }
        _ => "What your terminals and AkashOS use right now".into(),
    };
    let about = match meant {
        Meant::Amount => MachineQuestion::Memory,
        Meant::Who | Meant::End => MachineQuestion::WhySlow,
    };
    Some(Offer {
        label: SEE.into(),
        effect,
        way_back: true,
        deed: Deed::ShowMachine { about },
    })
}

fn meant(typed: &Words) -> Option<Meant> {
    let words = words(&typed.text);
    let said: Vec<&str> = words.iter().map(String::as_str).collect();
    // Its own name, or the beginning of it.
    if typed.text.len() > 2 && !said.is_empty() && typed.fit(SEE) {
        return Some(Meant::Who);
    }
    let is_list = |two: &[&str]| LONGER_LISTS.iter().any(|list| list == two);
    let lists = has(&said, LISTS) || said.windows(2).any(is_list);
    let parts = LONGER_LISTS.as_flattened();
    let known = [
        ASKING, AROUND, COMPUTER, SLOW, LIKE_SLOW, WHO, TAKES, USE, LISTS, parts, TERMINAL, END,
    ];
    if !only(&said, &known) {
        return None;
    }
    let computer = has(&said, COMPUTER);
    let who = lists
        || has(&said, SLOW)
        || has(&said, LIKE_SLOW) && (computer || has(&said, &["why"]))
        || has(&said, TAKES) && (computer || has(&said, WHO))
        || has(&said, &["terminals"]) && !has(&said, END) && said[0] != "open";
    let used = has(&said, USE) && computer || matches!(said.as_slice(), ["cpu" | "ram"]);
    match () {
        _ if who => Some(Meant::Who),
        _ if used && has(&said, MEMORY) => Some(Meant::Amount),
        _ if used => Some(Meant::Who),
        _ => (has(&said, TERMINAL) && has(&said, END)).then_some(Meant::End),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_ask_about_their_computer_in_many_ways_and_about_other_things_as_well() {
        let who = "why is it slow?; Why is it so slow; it's slow; this is really slow; slow;
            everything is slow today; my computer is slow; is my laptop slow?; why does it lag?;
            why is my laptop so hot?; the fans are loud; why is it so loud; pc is busy;
            what's running?; What is running right now; what’s running on my computer;
            is anything running?; what's running in the terminal; terminals; show my terminals;
            which terminals are open?; what is using my computer?; what's using the cpu;
            who is hogging the processor?; what takes the memory; how much memory are terminals using;
            what's slowing it; stop whatever is eating my ram; cpu; cpu usage;
            what is my computer doing?; task manager; open the task manager; Activity Monitor;
            htop; processes; show me running processes; see what's running; running; see what";
        let amount = "ram; memory use; how much memory is used; what's my memory usage?";
        let end =
            "stop the terminal; close this terminal; kill all terminals; how do I stop a terminal?";
        let other = "; ru; why; it; why is the harbour so busy in June?; it's hot; busy; loud;
            Slow Harbor; slow down the animation; make it slower; process; processor; memory; task;
            manager; monitor; what's running late today?; run the tests; run it; stop it; use tabs;
            what should I use?; what takes so long; what's my computer called?; open the mac photo;
            who runs the ferry?; what is it?; what's in my memory; a new computer; terminal;
            open a terminal; open terminals; don't stop the terminal; close it; close the file";
        for (means, all) in [
            (Some(Meant::Who), who),
            (Some(Meant::Amount), amount),
            (Some(Meant::End), end),
            (None, other),
        ] {
            for text in all.split(';').map(str::trim) {
                assert_eq!(meant(&Words::new(text)), means, "{text:?}");
            }
        }
    }
}
