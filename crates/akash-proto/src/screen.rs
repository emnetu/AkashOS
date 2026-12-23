//! A terminal is a grid, not a stream of instructions for the surface.

use serde::{Deserialize, Serialize};

use crate::TerminalSize;

/// Resume each terminal after its own sequence number. Zero requests a
/// complete screen. Updates may coalesce several intermediate sequences.
#[derive(Clone, Serialize, Deserialize)]
pub struct TerminalEvent {
    pub seq: u64,
    #[serde(flatten)]
    pub event: TerminalOutput,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalOutput {
    Screen(TerminalScreen),
    Ended,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TerminalScreen {
    /// Discard the previous grid and history, including on a cursor gap.
    pub full: bool,
    pub size: TerminalSize,
    pub cursor: ScreenCursor,
    pub alternate: bool,
    pub modes: TerminalModes,
    /// Replace these zero-based rows. Unspecified trailing cells are blank.
    pub rows: Vec<TerminalRow>,
    /// Append in order, then keep only the newest `scrollback_len` lines.
    pub scrollback: Vec<TerminalLine>,
    pub scrollback_len: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalRow {
    pub row: u16,
    #[serde(flatten)]
    pub line: TerminalLine,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalLine {
    pub wrapped: bool,
    pub runs: Vec<TerminalRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalRun {
    /// Untrusted text, never markup. `cells` includes wide continuations.
    pub text: String,
    pub cells: u16,
    pub style: TerminalStyle,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalStyle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<TerminalColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<TerminalColor>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dim: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub inverse: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TerminalColor {
    Index(u8),
    Rgb([u8; 3]),
}

/// Both coordinates are zero-based terminal cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenCursor {
    pub row: u16,
    pub col: u16,
    pub visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalModes {
    pub application_cursor: bool,
    pub application_keypad: bool,
    pub bracketed_paste: bool,
    pub focus: bool,
    pub mouse: TerminalMouse,
    pub mouse_encoding: MouseEncoding,
    pub synchronized_output: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalMouse {
    Off,
    Press,
    PressRelease,
    ButtonMotion,
    AnyMotion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseEncoding {
    Default,
    Utf8,
    Sgr,
}
