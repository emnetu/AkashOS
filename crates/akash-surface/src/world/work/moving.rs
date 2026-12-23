//! Keys that lead somewhere in the lines, where the browser would do it differently.
//!
//! Everything else is left to the browser, on a Mac also what the system does with `⌃`:
//! `⌃A` goes to the beginning of a line there, and `⌃K` deletes to its end.

use std::rc::Rc;

use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::{
    super::keys,
    lines::Sheet,
    text::{Span, Spot, Text, units},
};

/// How far `Alt PgDn` goes.
const STRIDE: isize = 50;

/// Where a key leads. With Shift the selection goes along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    First,
    Last,
    Up,
    Down,
    Start,
    End,
}

/// Only `⌘` is for commands on a Mac, and only `Ctrl` elsewhere. `AltGr` arrives as `Ctrl`
/// and `Alt` together and writes a letter.
fn way(key: &str, [ctrl, command, alt]: [bool; 3], mac: bool) -> Option<Way> {
    let (is, other) = if mac {
        (command, ctrl)
    } else {
        (ctrl, command)
    };
    if other {
        return None;
    }
    Some(match (key, is, alt, mac) {
        ("Home", true, false, false) | ("ArrowUp", true, false, true) => Way::First,
        ("End", true, false, false) | ("ArrowDown", true, false, true) => Way::Last,
        ("PageUp", false, true, _) => Way::Up,
        ("PageDown", false, true, _) => Way::Down,
        // The browser would stop where a long line wraps.
        ("Home", false, false, _) | ("ArrowLeft", true, false, true) => Way::Start,
        ("End", false, false, _) | ("ArrowRight", true, false, true) => Way::End,
        _ => return None,
    })
}

impl Sheet {
    pub(super) fn press(self: &Rc<Self>, event: &KeyboardEvent) {
        self.holding.set(false);
        // Whoever puts a letter together needs every key for that.
        if self.composing.get() || event.is_composing() || event.key_code() == 229 {
            return;
        }
        // The browser tells about a new selection only later, and a key can come before that.
        self.read_selection();
        if self.takes(event) {
            event.prevent_default();
            return;
        }
        if keys::pressed("Ctrl A", event) {
            event.prevent_default();
            self.select_all();
            return;
        }
        let text = self.file.text;
        let (first, last) = (Spot::default(), text.with_value(Text::end));
        let span = self.file.span.get_untracked();
        let key = event.key();
        let held = [event.ctrl_key(), event.meta_key(), event.alt_key()];
        let to = match way(&key, held, keys::is_mac()) {
            Some(Way::First) => first,
            Some(Way::Last) => last,
            Some(Way::Up) => stride(span.head, -STRIDE, last),
            Some(Way::Down) => stride(span.head, STRIDE, last),
            _ if self.is_all() => match key.as_str() {
                "ArrowLeft" | "ArrowUp" | "Home" | "PageUp" => first,
                "ArrowRight" | "ArrowDown" | "End" | "PageDown" => last,
                _ => return,
            },
            Some(Way::Start) => Spot::new(span.head.line, 0),
            Some(Way::End) => {
                let long = text.with_value(|text| units(text.line(span.head.line)));
                Spot::new(span.head.line, long)
            }
            None => return,
        };
        event.prevent_default();
        let is_here = to.line == span.head.line && !self.is_all();
        let anchor = if event.shift_key() { span.anchor } else { to };
        self.file.span.set(Span { anchor, head: to });
        self.mark();
        if is_here {
            self.show_selection();
            self.reveal();
            self.scrolled();
        } else {
            self.file.top.set_value(None);
            self.put();
            self.show_selection();
        }
    }
}

fn stride(from: Spot, by: isize, last: Spot) -> Spot {
    Spot::new(from.line.saturating_add_signed(by).min(last.line), 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: [bool; 3] = [false; 3];
    const CTRL: [bool; 3] = [true, false, false];
    const COMMAND: [bool; 3] = [false, true, false];
    const ALT: [bool; 3] = [false, false, true];

    #[test]
    fn each_computer_has_its_own_keys_through_a_file() {
        for (key, held, way_there) in [("Home", CTRL, Way::First), ("End", CTRL, Way::Last)] {
            assert_eq!(way(key, held, false), Some(way_there));
            assert_eq!(way(key, held, true), None);
        }
        for (key, way_there) in [
            ("ArrowUp", Way::First),
            ("ArrowDown", Way::Last),
            ("ArrowLeft", Way::Start),
            ("ArrowRight", Way::End),
        ] {
            assert_eq!(way(key, COMMAND, true), Some(way_there));
            assert_eq!(way(key, COMMAND, false), None);
            // A word further, and what the system does with ⌃.
            assert_eq!(way(key, CTRL, false), None);
            assert_eq!(way(key, CTRL, true), None);
        }
        for mac in [false, true] {
            assert_eq!(way("Home", NONE, mac), Some(Way::Start));
            assert_eq!(way("End", NONE, mac), Some(Way::End));
            assert_eq!(way("PageUp", ALT, mac), Some(Way::Up));
            assert_eq!(way("PageDown", ALT, mac), Some(Way::Down));
            assert_eq!(way("PageDown", NONE, mac), None);
            assert_eq!(way("Home", [true, false, true], mac), None);
        }
    }
}
