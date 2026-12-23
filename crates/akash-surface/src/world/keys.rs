//! Keys: what they are called on this computer, and whether one was pressed.
//!
//! The code gives every key its name from Windows and Linux, like `Ctrl Shift Z`. That one
//! name does everything:
//! - `<Keys of="Ctrl Shift Z" />` draws it. On a Mac that is `⌘⇧Z`, and while the caret is in
//!   a terminal it is the key that leads out of there. A key without a way out isn't shown.
//! - [`pressed`] says whether it was pressed, by any of its names. `F8` is also `Ctrl J`,
//!   for keyboards where `F8` takes two hands.
//! - [`spoken`] is the same for a screen reader, in `aria-keyshortcuts`.
//!
//! So what the screen shows is what works. Only [`OTHERS`] and [`OUT`] know the exceptions.

use std::cell::OnceCell;

use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::state::World;

/// Keys with more than one name, and keys that are others on a Mac: `⌘H` hides the window
/// there, and `F8` needs `fn`. The first name is the one that is shown.
const OTHERS: &[(&str, &[&str], &[&str])] = &[
    ("F8", &["F8", "Ctrl J"], &["⌘J", "F8"]),
    ("Shift F8", &["Shift F8", "Ctrl Shift J"], &["⌘⇧J", "⇧F8"]),
    ("F9", &["F9", "Ctrl ."], &["⌘.", "F9"]),
    ("?", &["?", "F1"], &["?", "F1"]),
    ("Ctrl H", &["Ctrl H"], &["⌘Y"]),
    ("Ctrl Shift Z", &["Ctrl Shift Z", "Ctrl Y"], &["⌘⇧Z"]),
    ("Ctrl `", &["Ctrl `"], &["⌃`"]),
    ("Ctrl Shift `", &["Ctrl Shift `"], &["⌃⇧`"]),
    ("Ctrl Home", &["Ctrl Home"], &["⌘Up"]),
    ("Ctrl End", &["Ctrl End"], &["⌘Down"]),
];

/// In a terminal a key belongs to the program. These lead out of it on Windows and Linux.
const OUT: &[(&str, &str)] = &[
    ("Ctrl K", "Ctrl Shift K"),
    ("Ctrl Z", "Ctrl Shift Z"),
    ("Ctrl H", "Ctrl Shift H"),
    ("Ctrl ,", "Ctrl ,"),
    ("Ctrl `", "Ctrl `"),
    ("Ctrl Shift `", "Ctrl Shift `"),
    ("F6", "Shift F6"),
    ("F8", "Shift F8"),
    ("F9", "Shift F9"),
    ("Esc", "Shift Esc"),
    ("?", "Shift F1"),
];

/// Whether ⌘ is the key for commands.
pub fn is_mac() -> bool {
    thread_local!(static IS_MAC: OnceCell<bool> = const { OnceCell::new() });
    IS_MAC.with(|known| {
        *known.get_or_init(|| {
            let platform = window().navigator().platform().unwrap_or_default();
            ["Mac", "iPhone", "iPad"]
                .iter()
                .any(|apple| platform.starts_with(apple))
        })
    })
}

/// A key as it is called here and now.
#[component]
pub fn Keys(of: &'static str) -> impl IntoView {
    let world = World::expect();
    let here = move || shown(of, world.in_terminal.get(), is_mac());
    // A key that does nothing in a terminal keeps its room, so nothing beside it moves.
    view! {
        <kbd style:visibility=move || {
            here().is_none().then_some("hidden")
        }>{move || here().or_else(|| shown(of, false, is_mac()))}</kbd>
    }
}

/// What a key is called on this computer, for a sentence.
pub fn called(name: &str) -> String {
    let mac = is_mac();
    names(name, mac)[0].shown(mac)
}

/// All its names, for the page about keys.
pub fn all(name: &str) -> Vec<String> {
    let mac = is_mac();
    let names = names(name, mac).into_iter();
    names.map(|stroke| stroke.shown(mac)).collect()
}

/// Whether this key was pressed, by any of its names and with nothing else held down.
pub fn pressed(name: &str, event: &KeyboardEvent) -> bool {
    let mac = is_mac();
    let mut names = names(name, mac).into_iter();
    names.any(|stroke| stroke.is_pressed(event, mac))
}

/// `Control+Shift+Z`, for `aria-keyshortcuts`.
pub fn spoken(name: &'static str) -> String {
    let stroke = names(name, is_mac())[0];
    let held = stroke.held(["Control", "Meta", "Alt", "Shift"]);
    held.chain([stroke.called()]).collect::<Vec<_>>().join("+")
}

/// What stands on the screen, if the key does anything while the caret is where it is.
fn shown(name: &'static str, in_terminal: bool, mac: bool) -> Option<String> {
    let mut stroke = names(name, mac)[0];
    // A program never gets ⌘ on a Mac, so nothing changes with it.
    if in_terminal && !(mac && (stroke.command || stroke.control)) {
        let (_, out) = OUT.iter().find(|(of, _)| *of == name)?;
        stroke = Stroke::read(out);
    }
    Some(stroke.shown(mac))
}

/// All names of a key on this computer.
fn names(name: &str, mac: bool) -> Vec<Stroke<'_>> {
    if let Some((_, here, on_a_mac)) = OTHERS.iter().find(|(of, ..)| *of == name) {
        let names = if mac { on_a_mac } else { here };
        return names.iter().map(|name| Stroke::read(name)).collect();
    }
    let mut stroke = Stroke::read(name);
    if mac {
        (stroke.control, stroke.command) = (false, stroke.control);
    }
    vec![stroke]
}
/// The letter or the sign on the key. A letter of another alphabet counts by its place, so
/// that `Ctrl Z` is also there on a Russian keyboard.
fn written(event: &KeyboardEvent) -> String {
    let key = event.key();
    let is_other = !key.is_ascii() && key.chars().all(char::is_alphabetic);
    match event.code().strip_prefix("Key") {
        Some(place) if is_other => place.to_owned(),
        _ => key,
    }
}

/// One key with what is held down beside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Stroke<'a> {
    control: bool,
    command: bool,
    alt: bool,
    shift: bool,
    key: &'a str,
}

impl<'a> Stroke<'a> {
    /// Reads `Ctrl Shift Z` as well as `⌘⇧Z`.
    fn read(name: &'a str) -> Self {
        let mut stroke = Self {
            key: name,
            ..Self::default()
        };
        loop {
            let after = |names: [&str; 2]| {
                let mut names = names.into_iter();
                names.find_map(|name| stroke.key.strip_prefix(name))
            };
            let (held, rest) = if let Some(rest) = after(["Ctrl ", "⌃"]) {
                (&mut stroke.control, rest)
            } else if let Some(rest) = after(["Win ", "⌘"]) {
                (&mut stroke.command, rest)
            } else if let Some(rest) = after(["Alt ", "⌥"]) {
                (&mut stroke.alt, rest)
            } else if let Some(rest) = after(["Shift ", "⇧"]) {
                (&mut stroke.shift, rest)
            } else {
                return stroke;
            };
            *held = true;
            stroke.key = rest;
        }
    }

    /// The names of what is held down, in the order they are read out.
    fn held<'b>(&self, names: [&'b str; 4]) -> impl Iterator<Item = &'b str> + use<'b> {
        let held = [self.control, self.command, self.alt, self.shift];
        let held = held.into_iter().zip(names);
        held.filter_map(|(is, name)| is.then_some(name))
    }

    /// The key itself, as the browser calls it.
    fn called(&self) -> &'a str {
        match self.key {
            "Esc" => "Escape",
            "Up" => "ArrowUp",
            "Down" => "ArrowDown",
            "Left" => "ArrowLeft",
            "Right" => "ArrowRight",
            key => key,
        }
    }

    fn shown(&self, mac: bool) -> String {
        let key = match self.key {
            "Up" => "↑",
            "Down" => "↓",
            "Left" => "←",
            "Right" => "→",
            "Esc" if mac => "esc",
            key => key,
        };
        let held = if mac {
            ["⌃", "⌘", "⌥", "⇧"]
        } else {
            ["Ctrl ", "Win ", "Alt ", "Shift "]
        };
        self.held(held).chain([key]).collect()
    }

    fn is_pressed(&self, event: &KeyboardEvent, mac: bool) -> bool {
        let is_held = self.control == event.ctrl_key()
            && self.command == event.meta_key()
            && self.alt == event.alt_key();
        if self.key == "`" {
            // It has another sign on every keyboard, so its place counts.
            let place = event.code();
            let is_there = place == "Backquote" || mac && place == "IntlBackslash";
            return is_held && is_there && self.shift == event.shift_key();
        }
        // Some keyboards need Shift for a sign or a digit.
        let is_sign = matches!(self.key.as_bytes(), [sign] if !sign.is_ascii_alphabetic());
        is_held
            && (is_sign || self.shift == event.shift_key())
            && written(event).eq_ignore_ascii_case(self.called())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_has_the_name_this_computer_gives_it() {
        let both = |name| {
            let on = |mac| shown(name, false, mac).unwrap();
            (on(false), on(true))
        };
        for (name, here, on_a_mac) in [
            ("Ctrl K", "Ctrl K", "⌘K"),
            ("Ctrl Shift Z", "Ctrl Shift Z", "⌘⇧Z"),
            ("Ctrl H", "Ctrl H", "⌘Y"),
            ("F8", "F8", "⌘J"),
            ("Shift F8", "Shift F8", "⌘⇧J"),
            ("Shift F9", "Shift F9", "⇧F9"),
            ("Ctrl Shift `", "Ctrl Shift `", "⌃⇧`"),
            ("Ctrl Shift Enter", "Ctrl Shift Enter", "⌘⇧Enter"),
            ("Alt Up", "Alt ↑", "⌥↑"),
            ("Ctrl End", "Ctrl End", "⌘↓"),
            ("Esc", "Esc", "esc"),
        ] {
            assert_eq!(both(name), (here.to_owned(), on_a_mac.to_owned()));
        }
    }

    #[test]
    fn in_a_terminal_a_key_is_the_one_that_leads_out() {
        let out = |name, mac| shown(name, true, mac);
        assert_eq!(out("Ctrl K", false).as_deref(), Some("Ctrl Shift K"));
        assert_eq!(out("Ctrl ,", false).as_deref(), Some("Ctrl ,"));
        assert_eq!(out("Esc", false).as_deref(), Some("Shift Esc"));
        assert_eq!(out("Ctrl P", false), None);
        // The program doesn't get ⌘, so nothing changes with it.
        assert_eq!(out("Ctrl P", true).as_deref(), Some("⌘P"));
        assert_eq!(out("Esc", true).as_deref(), Some("⇧esc"));
    }

    #[test]
    fn every_name_of_a_key_reads_back_as_that_key() {
        for (_, here, on_a_mac) in OTHERS {
            for (names, mac) in [(here, false), (on_a_mac, true)] {
                for name in *names {
                    let stroke = Stroke::read(name);
                    assert_eq!(
                        Stroke::read(&stroke.shown(mac)).shown(mac),
                        stroke.shown(mac)
                    );
                    assert!(!mac || !stroke.control || name.contains('`'), "{name}");
                }
            }
        }
    }
}
