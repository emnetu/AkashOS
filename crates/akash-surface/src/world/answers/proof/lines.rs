//! Lines of a file below each other, each with its number, so that a person can check what
//! somebody says about them.

use akash_proto::{FieldName, Record, Value};
use leptos::prelude::*;

use crate::world::work::diff::{Source, paint, source_text};

/// What the record shows of the file at `path`. The line it names is marked.
pub fn lines(record: &Record, path: &str) -> Option<impl IntoView + use<>> {
    let named = record.number(FieldName::Line);
    let (from, lines) = match record.known(FieldName::Code)? {
        Value::Lines { from, lines } => (*from, lines.as_slice()),
        Value::Code(line) => (named? as u32, std::slice::from_ref(line)),
        _ => return None,
    };
    let source = Source::new(path);
    let aside = indent(lines);
    let rows = lines.iter().zip(from..).map(|(line, at)| {
        let here = named == Some(f64::from(at));
        let line = line.get(aside..).unwrap_or_default();
        view! {
            <li data-here=here aria-current=here.then_some("location")>
                <span aria-hidden="true">{at}</span>
                <code dir="ltr" use:paint=source>
                    {source_text(line)}
                </code>
            </li>
        }
    });
    let rows = rows.collect_view();
    Some(view! { <ol class="w-answer-lines" start=from>{rows}</ol> })
}

/// How far all of them are indented. That says nothing about them here, and takes their room.
fn indent(lines: &[String]) -> usize {
    let mut lines = lines.iter().filter(|line| !line.trim().is_empty());
    let Some(first) = lines.next() else {
        return 0;
    };
    let own = first.len() - first.trim_start_matches([' ', '\t']).len();
    lines.fold(own, |most, line| {
        let both = first.bytes().zip(line.bytes()).take(most);
        both.take_while(|(one, other)| one == other).count()
    })
}

#[cfg(test)]
mod tests {
    use super::indent;

    #[test]
    fn only_what_all_lines_share_is_left_out() {
        let of = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|line| (*line).into()).collect();
            indent(&lines)
        };
        assert_eq!(of(&["    if late {", "", "        return;", "    }"]), 4);
        assert_eq!(of(&["\t\treturn;", "\t}", "}"]), 0);
        assert_eq!(of(&["\t\treturn;", "\t    }"]), 1);
        assert_eq!(of(&["  \u{3000}a", "  \u{3001}b"]), 2);
        assert_eq!(of(&["", " "]), 0);
    }
}
