//! Only the PTY owner interprets output and answers requests. Readers see
//! immutable grid revisions, never the parser or its input/reply buffers.

use std::{mem, num::NonZeroU16, sync::Arc};

use akash_proto::{
    MouseEncoding, ScreenCursor, TerminalColor, TerminalLine, TerminalModes, TerminalMouse,
    TerminalRow, TerminalRun, TerminalScreen, TerminalSize, TerminalStyle,
};
use vt100::{Color, MouseProtocolEncoding, MouseProtocolMode, Parser, Screen};

use super::filter::Filter;

const HISTORY: usize = 512;
const LOG_BATCH: usize = 128 * 1024;

#[derive(Default)]
struct Controls {
    dropped: usize,
    focus: bool,
    sync: bool,
    replies: Vec<u8>,
}

fn cursor(screen: &Screen) -> ScreenCursor {
    let (row, col) = screen.cursor_position();
    // A pending wrap places the parser one cell beyond the right margin.
    ScreenCursor {
        row,
        col: col.min(screen.size().1.get() - 1),
        visible: !screen.hide_cursor(),
    }
}

impl Controls {
    fn reply(&mut self, text: &str) {
        if self.replies.len() + text.len() <= 2048 {
            self.replies.extend_from_slice(text.as_bytes());
        }
    }

    fn modes(&self, screen: &Screen) -> TerminalModes {
        TerminalModes {
            application_cursor: screen.application_cursor(),
            application_keypad: screen.application_keypad(),
            bracketed_paste: screen.bracketed_paste(),
            focus: self.focus,
            synchronized_output: self.sync,
            mouse: match screen.mouse_protocol_mode() {
                MouseProtocolMode::None => TerminalMouse::Off,
                MouseProtocolMode::Press => TerminalMouse::Press,
                MouseProtocolMode::PressRelease => TerminalMouse::PressRelease,
                MouseProtocolMode::ButtonMotion => TerminalMouse::ButtonMotion,
                MouseProtocolMode::AnyMotion => TerminalMouse::AnyMotion,
            },
            mouse_encoding: match screen.mouse_protocol_encoding() {
                MouseProtocolEncoding::Default => MouseEncoding::Default,
                MouseProtocolEncoding::Utf8 => MouseEncoding::Utf8,
                MouseProtocolEncoding::Sgr => MouseEncoding::Sgr,
            },
        }
    }
}

impl vt100::Callbacks for Controls {
    fn on_scroll(&mut self, _: vt100::capture::RowContents<'_>, alternate: bool) {
        if !alternate {
            self.dropped += 1;
        }
    }

    fn unhandled_escape(&mut self, _: &mut Screen, i: Option<u8>, _: Option<u8>, command: u8) {
        if i.is_none() && command == b'Z' {
            self.reply("\x1b[?1;2c");
        }
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut Screen,
        prefix: Option<u8>,
        intermediate: Option<u8>,
        params: &[&[u16]],
        command: char,
    ) {
        match (prefix, intermediate, params, command) {
            (None, None, [[5]], 'n') => self.reply("\x1b[0n"),
            (None | Some(b'?'), None, [[6]], 'n') => {
                let pos = cursor(screen);
                let marker = if prefix.is_some() { "?" } else { "" };
                self.reply(&format!("\x1b[{marker}{};{}R", pos.row + 1, pos.col + 1));
            }
            (None, None, [] | [[0]], 'c') => self.reply("\x1b[?1;2c"),
            (Some(b'>'), None, [] | [[0]], 'c') => self.reply("\x1b[>0;1;0c"),
            (None, None, [[18]], 't') => {
                let (rows, cols) = screen.size();
                self.reply(&format!("\x1b[8;{rows};{cols}t"));
            }
            (Some(b'?'), None, _, 'h' | 'l') => {
                for param in params {
                    match *param {
                        [1004] => self.focus = command == 'h',
                        [2026] => self.sync = command == 'h',
                        _ => {}
                    }
                }
            }
            (Some(b'?'), Some(b'$'), [[mode]], 'p') => {
                let set = match mode {
                    1004 => self.focus,
                    2004 => screen.bracketed_paste(),
                    2026 => self.sync,
                    _ => return,
                };
                let status = if set { 1 } else { 2 };
                self.reply(&format!("\x1b[?{mode};{status}$y"));
            }
            _ => {}
        }
    }

    fn unhandled_osc(&mut self, _: &mut Screen, params: &[&[u8]]) {
        match params {
            [b"10", b"?"] => self.reply("\x1b]10;rgb:dcdc/dcdc/dcdc\x1b\\"),
            [b"11", b"?"] => self.reply("\x1b]11;rgb:1818/1818/1818\x1b\\"),
            _ => {}
        }
    }
}

pub(super) struct Display {
    parser: Parser<Controls>,
    filter: Filter,
    drawing: Vec<u8>,
    scrolling: bool,
    pending: Vec<u8>,
}

impl Display {
    pub(super) fn new(size: TerminalSize) -> Self {
        Self {
            parser: Parser::new_with_callbacks(
                dimension(size.rows),
                dimension(size.cols),
                HISTORY,
                Controls::default(),
            ),
            filter: Filter::default(),
            drawing: Vec::new(),
            scrolling: false,
            pending: Vec::new(),
        }
    }

    pub(super) fn resize(&mut self, size: TerminalSize) {
        self.flush();
        self.scrolling = false;
        self.parser
            .set_size(dimension(size.rows), dimension(size.cols));
        self.filter.reset = true;
    }

    pub(super) fn process(&mut self, bytes: &[u8]) {
        self.drawing.clear();
        self.filter.push(bytes, &mut self.drawing);
        let lines = self.drawing.contains(&b'\r')
            && self.drawing.contains(&b'\n')
            && self
                .drawing
                .iter()
                .all(|b| matches!(b, b'\r' | b'\n' | b' '..=b'~'));
        if self.scrolling && lines {
            if self.pending.len() + self.drawing.len() > LOG_BATCH {
                self.flush();
            }
            self.pending.extend_from_slice(&self.drawing);
            return;
        }

        // A plain write that evicted history proves the cursor is scrolling.
        // Cursor motion, alternate screens and queries must go through VT in order.
        self.flush();
        let dropped = self.parser.callbacks().dropped;
        self.parser.process(&self.drawing);
        self.scrolling = lines && self.parser.callbacks().dropped != dropped;
    }

    fn flush(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        let rows = usize::from(self.parser.screen().size().0.get());
        self.parser.process(visible_tail(&self.pending, rows));
        self.pending.clear();
    }

    pub(super) fn replies(&mut self) -> Vec<u8> {
        mem::take(&mut self.parser.callbacks_mut().replies)
    }

    pub(super) fn synchronized(&self) -> bool {
        self.parser.callbacks().sync
    }

    pub(super) fn capture(&mut self, previous: Option<&Frame>) -> Frame {
        self.flush();
        let (screen, controls) = self.parser.screen_and_callbacks_mut();
        let (rows, cols) = screen.size();
        let size = TerminalSize {
            cols: cols.get(),
            rows: rows.get(),
        };
        let cursor = cursor(screen);
        let modes = controls.modes(screen);
        let alternate = screen.alternate_screen();
        let seq = previous.map_or(1, |old| old.seq + 1);
        let dropped = mem::take(&mut controls.dropped);
        let len = screen.scrollback_len();
        let reset = mem::take(&mut self.filter.reset);
        let previous = previous.filter(|old| {
            !reset
                && old.alternate == alternate
                && old.size == size
                && dropped <= old.history.len()
                && len >= old.history.len()
        });
        let mut since = seq;
        let mut history = Vec::with_capacity(len);
        if let Some(old) = previous {
            since = old.since;
            if dropped != 0 {
                since = since.max(old.history[dropped - 1].seq);
            }
            history.extend_from_slice(&old.history[dropped..]);
        }
        let added = len - history.len();
        while history.len() < len {
            let remaining = len - history.len();
            screen.set_scrollback(remaining);
            for row in 0..size.rows.min(remaining as u16) {
                history.push(Stamped::new(seq, line(screen, row, size.cols)));
            }
        }
        screen.set_scrollback(0);
        let mut changed =
            previous.is_none_or(|old| old.cursor != cursor || old.modes != modes || added != 0);
        let rows = (0..size.rows)
            .map(|row| {
                let line = line(screen, row, size.cols);
                if let Some(old) = previous
                    && *old.rows[usize::from(row)].line == line
                {
                    return old.rows[usize::from(row)].clone();
                }
                changed = true;
                Stamped::new(seq, line)
            })
            .collect();
        Frame {
            seq: if changed { seq } else { seq - 1 },
            since,
            size,
            cursor,
            modes,
            alternate,
            rows,
            history,
        }
    }
}

// From this carriage return the column is known, and enough lines follow to
// replace both the grid and its history. REP also needs the last printed byte.
fn visible_tail(bytes: &[u8], rows: usize) -> &[u8] {
    let Some((start, _)) = bytes
        .windows(2)
        .enumerate()
        .rev()
        .filter(|(_, pair)| *pair == b"\r\n")
        .nth(rows + HISTORY - 1)
    else {
        return bytes;
    };
    let last = bytes.iter().rposition(|&b| b >= b' ').unwrap_or(start);
    &bytes[start.min(last)..]
}

fn dimension(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).expect("validated terminal dimension")
}

fn color(color: Color) -> Option<TerminalColor> {
    match color {
        Color::Default => None,
        Color::Idx(index) => Some(TerminalColor::Index(index)),
        Color::Rgb(r, g, b) => Some(TerminalColor::Rgb([r, g, b])),
    }
}

fn line(screen: &Screen, row: u16, cols: u16) -> TerminalLine {
    let mut runs: Vec<TerminalRun> = Vec::new();
    for col in 0..cols {
        let Some(cell) = screen.cell(row, col) else {
            break;
        };
        if cell.is_wide_continuation() {
            continue;
        }
        let style = TerminalStyle {
            fg: color(cell.fgcolor()),
            bg: color(cell.bgcolor()),
            bold: cell.bold(),
            dim: cell.dim(),
            italic: cell.italic(),
            underline: cell.underline(),
            inverse: cell.inverse(),
        };
        if runs.last().is_none_or(|last| last.style != style) {
            runs.push(TerminalRun {
                text: String::new(),
                cells: 0,
                style,
            });
        }
        let run = runs.last_mut().unwrap();
        run.cells += if cell.is_wide() { 2 } else { 1 };
        run.text.push_str(if cell.has_contents() {
            cell.contents()
        } else {
            " "
        });
    }
    if let Some(last) = runs.last_mut()
        && last.style == TerminalStyle::default()
    {
        let trimmed = last.text.trim_end_matches(' ').len();
        last.cells -= (last.text.len() - trimmed) as u16;
        last.text.truncate(trimmed);
        if last.cells == 0 {
            runs.pop();
        }
    }
    TerminalLine {
        wrapped: screen.row_wrapped(row),
        runs,
    }
}

#[derive(Clone)]
struct Stamped {
    seq: u64,
    line: Arc<TerminalLine>,
}

impl Stamped {
    fn new(seq: u64, line: TerminalLine) -> Self {
        Self {
            seq,
            line: Arc::new(line),
        }
    }
}

/// The latest version of each row suffices for every reader. Coalescing
/// does not depend on how many bytes arrived between two painted frames.
pub(super) struct Frame {
    pub(super) seq: u64,
    pub(super) size: TerminalSize,
    since: u64,
    cursor: ScreenCursor,
    modes: TerminalModes,
    alternate: bool,
    rows: Vec<Stamped>,
    history: Vec<Stamped>,
}

impl Frame {
    pub(super) fn after(&self, after: u64) -> TerminalScreen {
        let full = after < self.since || after > self.seq;
        TerminalScreen {
            full,
            size: self.size,
            cursor: self.cursor,
            alternate: self.alternate,
            modes: self.modes,
            rows: self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, line)| full || line.seq > after)
                .map(|(row, line)| TerminalRow {
                    row: row as u16,
                    line: (*line.line).clone(),
                })
                .collect(),
            scrollback: self
                .history
                .iter()
                .filter(|line| full || line.seq > after)
                .map(|line| (*line.line).clone())
                .collect(),
            scrollback_len: self.history.len(),
        }
    }
}
