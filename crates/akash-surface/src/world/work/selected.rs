//! The lines someone has selected, for an agent that is told about them.

use std::ops::Range;

use akash_proto::RunAbout;
use leptos::prelude::*;

use super::{
    state::{File, State, Work},
    text::Span,
};

/// What fits into a task. The service refuses more, and says so only at the start.
const LINES: usize = 200;
const BYTES: usize = 16 << 10;

impl Work {
    pub fn selected(&self) -> Result<Option<RunAbout>, &'static str> {
        match self.current.get_untracked() {
            Some(file) => file.selected(),
            None => Ok(None),
        }
    }
}

impl File {
    /// Whole lines, as they stand here and not only as they are saved.
    fn selected(&self) -> Result<Option<RunAbout>, &'static str> {
        if self.state.get_untracked() != State::Ready {
            return Ok(None);
        }
        let Some(touched) = touched(self.span.get_untracked()) else {
            return Ok(None);
        };
        if self.private.get_value() {
            return Err("This file looks private, and no agent gets it.");
        }
        let line = touched.start as u32 + 1;
        let lines: Vec<String> = self.text.with_value(|text| {
            let lines = text.lines()[touched].iter().take(LINES + 1);
            lines.map(|line| line.text.to_string()).collect()
        });
        let bytes: usize = lines.iter().map(|line| line.len() + 1).sum();
        if lines.len() > LINES || bytes > BYTES {
            return Err("An agent can be told about 200 lines at most. Select fewer.");
        }
        let revision = self.revision.get_value();
        Ok(Some(RunAbout {
            path: self.path.get_value(),
            line,
            lines,
            revision: Some(revision).filter(|revision| !revision.is_empty()),
        }))
    }
}

/// The lines a selection reaches into. One that ends before the first letter of a line
/// doesn't reach into that one.
fn touched(span: Span) -> Option<Range<usize>> {
    let (start, end) = (span.start(), span.end());
    let is_before = end.at == 0 && end.line > start.line;
    (start != end).then(|| start.line..end.line + usize::from(!is_before))
}

#[cfg(test)]
mod tests {
    use super::{
        super::text::{Spot, Text},
        *,
    };

    fn told(text: &str, from: (usize, usize), to: (usize, usize)) -> Result<String, &'static str> {
        let file = File::new(1, "src/times.rs");
        file.state.set(State::Ready);
        file.text.set_value(Text::new(text));
        let at = |(line, at)| Spot::new(line, at);
        file.span.set(Span {
            anchor: at(from),
            head: at(to),
        });
        file.selected().map(|about| {
            let about = about.map(|about| format!("{}: {}", about.line, about.lines.join("|")));
            about.unwrap_or_default()
        })
    }

    #[test]
    fn an_agent_hears_of_whole_lines_and_not_too_many() {
        let owner = Owner::new();
        owner.set();
        let text = "one\r\ntwo\r\n\r\nfour\r\n";
        assert_eq!(told(text, (1, 1), (1, 1)).unwrap(), "");
        assert_eq!(told(text, (1, 1), (1, 2)).unwrap(), "2: two");
        // Backwards, and with the line break at the end.
        assert_eq!(told(text, (2, 0), (0, 2)).unwrap(), "1: one|two");
        assert_eq!(told(text, (0, 0), (4, 0)).unwrap(), "1: one|two||four");

        let long = "line\n".repeat(300);
        assert!(told(&long, (0, 0), (200, 0)).is_ok());
        assert!(told(&long, (0, 0), (200, 1)).is_err());
        assert!(told(&"wide".repeat(BYTES), (0, 0), (0, 1)).is_err());
    }
}
