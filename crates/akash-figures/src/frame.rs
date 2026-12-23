use std::fmt::Write;

/// Where to draw, in the caller's own coordinates. Usually the CSS pixels of an `<svg>`,
/// so that a pointer's position can be looked up as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

/// Anything smaller than this is a unit box to be stretched, not a size in pixels.
pub(crate) const UNIT_BOX: f64 = 16.0;

impl Frame {
    pub fn new(width: f64, height: f64) -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            width,
            height,
        }
        .usable()
    }

    /// Leaves room for labels, dots and stroke ends, in the order CSS lists sides.
    pub fn inset(self, top: f64, right: f64, bottom: f64, left: f64) -> Self {
        Self {
            left: self.left + left,
            top: self.top + top,
            width: self.width - left - right,
            height: self.height - top - bottom,
        }
        .usable()
    }

    pub fn right(&self) -> f64 {
        self.left + self.width
    }

    pub fn bottom(&self) -> f64 {
        self.top + self.height
    }

    /// A card is measured before it has a size, and that must not put `NaN` in a path.
    pub(crate) fn usable(self) -> Self {
        let real = |n: f64| if n.is_finite() { n } else { 0.0 };
        Self {
            left: real(self.left),
            top: real(self.top),
            width: real(self.width).max(0.0),
            height: real(self.height).max(0.0),
        }
    }
}

/// An SVG path, as precise as its frame needs.
pub(crate) struct Path {
    pub text: String,
    places: usize,
}

impl Path {
    pub fn new(frame: Frame) -> Self {
        let size = frame.width.max(frame.height);
        Self {
            text: String::new(),
            places: match size {
                s if s >= 100.0 => 2,
                s if s >= 10.0 => 3,
                _ => 5,
            },
        }
    }

    pub fn add(&mut self, command: char, numbers: &[f64]) {
        self.text.push(command);
        for (i, number) in numbers.iter().enumerate() {
            if i > 0 {
                self.text.push(' ');
            }
            let from = self.text.len();
            let _ = write!(self.text, "{:.*}", self.places, number);
            let kept = self.text[from..]
                .trim_end_matches('0')
                .trim_end_matches('.')
                .len();
            self.text.truncate(from + kept);
            if &self.text[from..] == "-0" {
                self.text.truncate(from);
                self.text.push('0');
            }
        }
    }
}
