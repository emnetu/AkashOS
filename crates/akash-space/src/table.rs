use crate::{Rect, Size};

/// How the things in one place share its space: the first is the work itself, the next
/// ones stand beside it, and the rest wait underneath as small sheets. More width makes
/// more columns, not longer lines.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Table {
    pub width: f64,
    /// A line longer than this is hard to follow, so no column is wider, unless what stands
    /// in it asks for that.
    pub most: f64,
    /// No column beside the work is narrower.
    pub least: f64,
    /// Where the work begins, below what the place says about itself.
    pub head: f64,
    /// Where the work ends.
    pub front: f64,
    /// The height of what stands between the work and the small sheets, if anything does.
    pub foot: f64,
    /// The height of a small sheet.
    pub sheet: f64,
    /// Between columns, and between rows.
    pub gap: Size,
}

/// Where one thing stands. Its content is laid out at its own size and drawn at `scale`,
/// so coming close to a small sheet makes it readable without rearranging anything.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub rect: Rect,
    pub scale: f64,
}

/// Every column is a little wider than the next.
const LEAN: f64 = 1.27;
/// The share of the last column the upper thing gets, when there are two.
const UPPER: f64 = 0.62;
/// Nothing is so wide that it fills the row alone.
const WIDEST: f64 = 0.3;

impl Table {
    /// The width of the work when something stands beside it.
    pub fn lead(&self) -> f64 {
        let rest = self.width - self.gap.w - self.least;
        self.most.min(rest).max(self.least.min(self.width))
    }

    /// Whether one more thing gets a column of its own, and the work stays as wide as it is.
    pub fn has_room(&self, things: usize) -> bool {
        things == 0 || self.lead() >= self.most && self.columns(things + 1, |_| 0.0).len() > things
    }

    /// How many of so many things aren't small sheets.
    pub fn in_front(&self, things: usize) -> usize {
        let columns = self.columns(things, |_| 0.0).len();
        things.min(columns + 1)
    }

    /// Where each column begins and how wide it is, for so many things that like to be so
    /// wide.
    fn columns(&self, things: usize, likes: impl Fn(usize) -> f64) -> Vec<(f64, f64)> {
        let aside = self.gap.w;
        let lead = match things {
            0 => return Vec::new(),
            1 => self.most.max(likes(0)).min(self.width),
            _ => self.lead(),
        };
        // What the next of so many columns gets of this room.
        let share = |room: f64, count: usize| {
            let parts: f64 = (0..count).map(|at| LEAN.powi(-(at as i32))).sum();
            (room - (count - 1) as f64 * aside) / parts
        };
        let mut columns = vec![(0.0, lead)];
        let mut from = lead + aside;
        let narrowest = |count: usize| {
            share(self.width - from, count) * LEAN.powi(1 - count as i32) >= self.least
        };
        let count = (2..things).rev().find(|count| narrowest(*count));
        let count = count.unwrap_or(1).min(things - 1);
        for left in (1..=count).rev() {
            let most = self.most.max(likes(columns.len()));
            let width = share(self.width - from, left).min(most).round();
            columns.push((from, width));
            from += width + aside;
        }
        columns
    }

    /// A slot for everything, in the same order, measured from the top left corner.
    /// `sizes` are what the contents would like to be. Those in front fill what they get,
    /// and two of them share the last column if there is one more than columns.
    pub fn arrange(&self, sizes: &[Size]) -> Vec<Slot> {
        let below = self.gap.h;
        let columns = self.columns(sizes.len(), |at| sizes[at].w);
        let high = self.front - self.head;
        let mut front: Vec<Rect> = columns
            .iter()
            .map(|&(from, width)| Rect::new(from, self.head, width, high))
            .collect();
        if sizes.len() > front.len()
            && let Some(last) = front.last_mut()
        {
            let upper = ((high - below) * UPPER).round();
            let lower = Rect::new(last.x, last.y + upper + below, last.w, high - upper - below);
            last.h = upper;
            front.push(lower);
        }
        let mut corner = (0.0, self.sheets());
        let small = sizes.iter().skip(front.len()).map(|size| {
            let (w, h) = (size.w.max(1.0), size.h.max(1.0));
            let scale = (self.sheet / h).min(self.width * WIDEST / w);
            if corner.0 > 0.0 && corner.0 + w * scale > self.width {
                corner = (0.0, corner.1 + self.sheet + below);
            }
            let rect = Rect::new(corner.0, corner.1, w * scale, h * scale);
            corner.0 = rect.right() + below;
            Slot { rect, scale }
        });
        let small: Vec<Slot> = small.collect();
        front
            .into_iter()
            .map(|rect| Slot { rect, scale: 1.0 })
            .chain(small)
            .collect()
    }

    /// Where the small sheets begin.
    fn sheets(&self) -> f64 {
        let foot = if self.foot > 0.0 {
            self.foot + self.gap.h
        } else {
            0.0
        };
        self.front + self.gap.h + foot
    }

    /// What the whole place takes, whether or not anything stands in it yet.
    pub fn extent(&self, slots: &[Slot]) -> Size {
        let low = slots.iter().map(|slot| slot.rect.bottom());
        let least = if self.foot > 0.0 {
            self.front + self.gap.h + self.foot
        } else {
            self.front
        };
        Size {
            w: self.width,
            h: low.fold(least, f64::max),
        }
    }
}

/// How many columns make `count` equal cells look largest when all of them are in sight.
/// None is drawn larger than at `most`, so a few of them share one row.
pub fn columns(count: usize, cell: Size, screen: Size, most: f64) -> usize {
    let zoom = |columns: usize| {
        let rows = count.div_ceil(columns).max(1);
        let fits = (screen.w / (columns as f64 * cell.w)).min(screen.h / (rows as f64 * cell.h));
        fits.min(most)
    };
    (1..=count.max(1))
        .max_by(|a, b| zoom(*a).total_cmp(&zoom(*b)))
        .unwrap_or(1)
}
