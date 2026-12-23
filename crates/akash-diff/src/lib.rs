//! Pure text comparison shared by local Git, saved versions and run reviews.

use std::borrow::Cow;

use akash_proto::{DiffHunk, DiffLine, LineEnding, TextSpan};
use imara_diff::{Algorithm, Diff, InternedInput, Token};
use unicode_segmentation::UnicodeSegmentation;

const CONTEXT: u32 = 3;
const MAX_BYTES: usize = 2 << 20;
const MAX_LINES: usize = 65_536;
const MAX_OUTPUT: usize = 16_384;
const FILE_LINES: usize = 20_000;

#[derive(Debug)]
pub enum Error {
    Binary,
    Limit,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Binary => "Binary data cannot be compared as text.",
            Self::Limit => "This comparison is too large.",
        })
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Zero-based edits without context, for tracing a line across versions.
pub fn line_diff(before: &str, after: &str) -> Result<Diff> {
    for text in [before, after] {
        if text.len() > MAX_BYTES || text.lines().take(MAX_LINES + 1).count() > MAX_LINES {
            return Err(Error::Limit);
        }
        if text.contains('\0') {
            return Err(Error::Binary);
        }
    }
    let mut input = InternedInput::default();
    input.update_before(before.split_inclusive('\n'));
    input.update_after(after.split_inclusive('\n'));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    Ok(diff)
}

/// Three lines of context per side. Text is untrusted, not markup.
pub fn diff_text(before: &str, after: &str) -> Result<Vec<DiffHunk>> {
    compare(before, after, line_diff(before, after)?, false)
}

/// One file opened on its own, not a project preview or a run block.
pub fn diff_file(before: &str, after: &str) -> Result<Vec<DiffHunk>> {
    compare(before, after, line_diff(before, after)?, true)
}

/// A Git checkout can add CR before LF. Never drop a lone CR or invent a final break.
pub fn as_lf(text: &str) -> Cow<'_, str> {
    if text.contains("\r\n") {
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Match the lines independently of checkout style, but draw the original bytes.
pub fn diff_checkout(before: &str, after: &str, one_file: bool) -> Result<Vec<DiffHunk>> {
    if before.len().max(after.len()) > MAX_BYTES {
        return Err(Error::Limit);
    }
    let diff = line_diff(&as_lf(before), &as_lf(after))?;
    compare(before, after, diff, one_file)
}

fn compare(before: &str, after: &str, diff: Diff, file: bool) -> Result<Vec<DiffHunk>> {
    let old = before.split_inclusive('\n').collect::<Vec<_>>();
    let new = after.split_inclusive('\n').collect::<Vec<_>>();
    let mut changes = diff.hunks().peekable();
    let mut output: Vec<DiffHunk> = Vec::new();
    let mut last = 0;
    let mut remaining = if file { FILE_LINES * 2 } else { MAX_OUTPUT };
    let mut spans = FILE_LINES * 4;
    while let Some(edit) = changes.next() {
        let gap = edit.before.start - last;
        let separate = output.is_empty() || gap > CONTEXT * 2;
        let prefix = if separate { gap.min(CONTEXT) } else { gap };
        let suffix = if changes
            .peek()
            .is_some_and(|next| next.before.start - edit.before.end <= CONTEXT * 2)
        {
            0
        } else {
            CONTEXT.min(old.len() as u32 - edit.before.end)
        };
        remaining = remaining
            .checked_sub((prefix + suffix) as usize + edit.before.len() + edit.after.len())
            .ok_or(Error::Limit)?;
        if separate {
            output.push(DiffHunk {
                old_start: edit.before.start - prefix + 1,
                new_start: edit.after.start - prefix + 1,
                lines: Vec::new(),
            });
        }
        let lines = &mut output.last_mut().expect("opened a hunk").lines;
        // Expanding a gap checks its context against the working file.
        for i in (1..=prefix).rev() {
            let pos = edit.after.start - i;
            lines.push(line(
                new[pos as usize],
                Some(edit.before.start - i),
                Some(pos),
            ));
        }
        let start = lines.len();
        for i in edit.before.clone() {
            lines.push(line(old[i as usize], Some(i), None));
        }
        for i in edit.after.clone() {
            lines.push(line(new[i as usize], None, Some(i)));
        }
        let (removed, added) = lines[start..].split_at_mut(edit.before.len());
        for (a, b) in removed.iter_mut().zip(added) {
            mark_words(a, b);
            let count = a.changed.len() + b.changed.len();
            if file && count > spans {
                omit_words(a, b);
                continue;
            }
            let budget = if file { &mut spans } else { &mut remaining };
            *budget = budget.checked_sub(count).ok_or(Error::Limit)?;
        }
        for i in 0..suffix {
            let pos = edit.after.end + i;
            lines.push(line(
                new[pos as usize],
                Some(edit.before.end + i),
                Some(pos),
            ));
        }
        last = edit.before.end;
    }
    Ok(output)
}

/// A raw line including its terminator, at zero-based positions in the two texts.
pub fn line(raw: &str, old: Option<u32>, new: Option<u32>) -> DiffLine {
    let (text, ending) = if let Some(text) = raw.strip_suffix("\r\n") {
        (text, LineEnding::CrLf)
    } else if let Some(text) = raw.strip_suffix('\n') {
        (text, LineEnding::Lf)
    } else {
        (raw, LineEnding::None)
    };
    DiffLine::new(text, ending, old.map(|n| n + 1), new.map(|n| n + 1))
}

fn omit_words(old: &mut DiffLine, new: &mut DiffLine) {
    for line in [old, new] {
        line.changed = Vec::new();
        line.words_omitted = true;
    }
}

/// Mark one replacement pair. A minified line must not hide the rest of the file.
pub fn mark_words(old: &mut DiffLine, new: &mut DiffLine) {
    for line in [&mut *old, &mut *new] {
        line.changed.clear();
        line.words_omitted = false;
    }
    if old.text == new.text {
        return;
    }
    let mut input = InternedInput::default();
    input.update_before(old.text.split_word_bounds().take(MAX_OUTPUT + 1));
    input.update_after(new.text.split_word_bounds().take(MAX_OUTPUT + 1));
    if input.before.len() + input.after.len() > MAX_OUTPUT {
        return omit_words(old, new);
    }
    let offsets = |tokens: &[Token]| {
        let mut pos = 0;
        std::iter::once(0)
            .chain(tokens.iter().map(|&token| {
                pos += input.interner[token].chars().count() as u32;
                pos
            }))
            .collect::<Vec<_>>()
    };
    let a = offsets(&input.before);
    let b = offsets(&input.after);
    let diff = Diff::compute(Algorithm::Histogram, &input);
    for edit in diff.hunks() {
        if !edit.before.is_empty() {
            old.changed.push(TextSpan {
                start: a[edit.before.start as usize],
                end: a[edit.before.end as usize],
            });
        }
        if !edit.after.is_empty() {
            new.changed.push(TextSpan {
                start: b[edit.after.start as usize],
                end: b[edit.after.end as usize],
            });
        }
    }
}

/// Percentage of words in common, in order. For rename detection, require
/// two shared words and consider at most 8,192 words per side.
pub fn word_similarity(old: &str, new: &str) -> u32 {
    let mut input = InternedInput::default();
    input.update_before(old.unicode_words().take(8193));
    input.update_after(new.unicode_words().take(8193));
    if input.before.len().max(input.after.len()) > 8192 || input.before.is_empty() {
        return 0;
    }
    let diff = Diff::compute(Algorithm::Histogram, &input);
    let shared = input.before.len() as u32 - diff.count_removals();
    if shared < 2 {
        return 0;
    }
    200 * shared / (input.before.len() + input.after.len()) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::DiffLineKind;

    #[test]
    fn an_oversized_pair_only_loses_its_own_word_marks() {
        let long = "go();".repeat(5000);
        let before = format!("{long}\nnext one\n");
        let after = "short\nnext two\n";
        for compare in [diff_text, diff_file] {
            let diff = compare(&before, after).unwrap();
            let lines = &diff[0].lines;
            assert_eq!(lines[0].text, long);
            assert!(lines[0].words_omitted && lines[2].words_omitted);
            assert!(lines[0].changed.is_empty() && lines[2].changed.is_empty());
            assert!(!lines[1].words_omitted && !lines[3].words_omitted);
            assert_eq!(lines[3].changed, [TextSpan { start: 5, end: 8 }]);
        }
    }

    #[test]
    fn only_an_opened_file_can_replace_twenty_thousand_lines() {
        let before = "keep one\n".repeat(20_000);
        let after = "keep two\n".repeat(20_000);
        assert!(matches!(diff_text(&before, &after), Err(Error::Limit)));
        let diff = diff_file(&before, &after).unwrap();
        let lines = &diff[0].lines;
        assert_eq!(lines.len(), 40_000);
        assert_eq!(lines[19_999].old_line, Some(20_000));
        assert_eq!(lines[39_999].new_line, Some(20_000));
        assert_eq!(lines[39_999].changed, [TextSpan { start: 5, end: 8 }]);
        assert!(matches!(
            diff_file(&before, &(after + "extra\n")),
            Err(Error::Limit)
        ));
    }

    #[test]
    fn nearby_edits_share_context_and_unicode_word_offsets() {
        let hunks = diff_text(
            "before\n\u{1f34a} red and blue.\r\nstable\nlast",
            "before\n\u{1f34a} green and pink.\r\nstable\nlast\n",
        )
        .unwrap();
        assert_eq!(hunks.len(), 1);
        let lines = &hunks[0].lines;
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0].kind, DiffLineKind::Context);
        assert_eq!(
            lines[1].changed,
            [
                TextSpan { start: 2, end: 5 },
                TextSpan { start: 10, end: 14 }
            ]
        );
        assert_eq!(
            lines[2].changed,
            [
                TextSpan { start: 2, end: 7 },
                TextSpan { start: 12, end: 16 }
            ]
        );
        assert_eq!(lines[2].ending, LineEnding::CrLf);
        assert_eq!(lines[3].old_line, Some(3));
        assert_eq!(lines[4].ending, LineEnding::None);
        assert_eq!(lines[5].ending, LineEnding::Lf);
    }

    #[test]
    fn distant_edits_split_hunks_and_keep_both_line_numbers() {
        let text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";
        let hunks = diff_text(text, &format!("new\n{text}tail")).unwrap();
        assert_eq!(hunks.len(), 2);
        assert_eq!(hunks[0].lines.len(), 4);
        assert_eq!((hunks[1].old_start, hunks[1].new_start), (6, 7));
        assert_eq!(hunks[1].lines[3].new_line, Some(10));
        assert_eq!(hunks[1].lines[3].old_line, None);
        assert!(diff_text(text, text).unwrap().is_empty());
        assert!(matches!(diff_text("a\0b", ""), Err(Error::Binary)));
        assert!(matches!(
            diff_text("", &"\n".repeat(70_000)),
            Err(Error::Limit)
        ));
    }
}
