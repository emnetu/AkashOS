use crate::{Rect, Size};

/// How the things in one place share its space: the first is the work itself, the next
/// two stand beside it, and the rest wait underneath as small sheets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Table {
    pub width: f64,
    /// What the sentence about the place takes, above the work.
    pub head: f64,
    /// The height of everything above the small sheets.
    pub front: f64,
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

/// The work is a little wider than what stands beside it.
const LEAN: f64 = 1.27;
/// The share of the second column the upper thing gets, when there are two.
const UPPER: f64 = 0.62;
/// Nothing is so wide that it fills the row alone.
const WIDEST: f64 = 0.3;

impl Table {
    /// The width of the first column.
    pub fn lead(&self) -> f64 {
        ((self.width - self.gap.w) * LEAN / (1.0 + LEAN)).round()
    }

    /// A slot for everything, in the same order, measured from the top left corner.
    /// `sizes` are what the contents would like to be. The first three fill what they get.
    pub fn arrange(&self, sizes: &[Size]) -> Vec<Slot> {
        let Size { w: aside, h: below } = self.gap;
        let left = self.lead();
        let right = self.width - aside - left;
        let beside = left + aside;
        let upper = if sizes.len() > 2 {
            ((self.front - below) * UPPER).round()
        } else {
            self.front
        };
        let front = [
            Rect::new(0.0, self.head, left, self.front - self.head),
            Rect::new(beside, 0.0, right, upper),
            Rect::new(beside, upper + below, right, self.front - upper - below),
        ];
        let mut corner = (0.0, self.front + below);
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
        front
            .into_iter()
            .take(sizes.len())
            .map(|rect| Slot { rect, scale: 1.0 })
            .chain(small.collect::<Vec<_>>())
            .collect()
    }

    /// What the whole place takes, whether or not anything stands in it yet.
    pub fn extent(&self, slots: &[Slot]) -> Size {
        let low = slots.iter().map(|slot| slot.rect.bottom());
        Size {
            w: self.width,
            h: low.fold(self.front, f64::max),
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
