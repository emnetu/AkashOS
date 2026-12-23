use crate::{Rect, Size};

/// How the things in one place share its space: the first is the work itself, the next
/// ones stand beside it, and the rest wait under the last of them as small sheets. More
/// width makes more columns, not longer lines, and nothing takes height from the work.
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
    /// The height of what stands below the work, if anything does.
    pub foot: f64,
    /// How large a small sheet is, or a little wider.
    pub sheet: Size,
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
/// The share of the last column the lower thing gets, when there are two.
const LOWER: f64 = 0.38;
/// In less height than this nobody can use a thing, so it doesn't share its column.
const LOWEST: f64 = 160.0;

impl Table {
    /// The width of the work when something stands beside it.
    pub fn lead(&self) -> f64 {
        let rest = self.width - self.gap.w - self.least;
        self.most.min(rest).max(self.least.min(self.width))
    }

    /// Whether one more thing gets a column of its own, and those that stand here already
    /// stay as wide as they are.
    pub fn has_room(&self, things: usize) -> bool {
        let columns = |things| self.columns(things, |_| 0.0);
        let more = columns(things + 1);
        more.len() > things && more[..things] == columns(things)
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
    /// `sizes` are what the contents would like to be. Those in front fill what they get.
    /// One more than columns shares the last column. More than that stand at its foot as
    /// small sheets, and those it has no room for wait below everything.
    pub fn arrange(&self, sizes: &[Size]) -> Vec<Slot> {
        self.arrange_with(sizes, sizes.len(), None)
    }

    /// The same when only so many share what is seen at once, and the others wait below
    /// everything. `open` is as large as what was opened beside the work: that stands at the
    /// top of the last column, and everything gives way to it for as long as it is open.
    pub fn arrange_with(&self, sizes: &[Size], sharing: usize, open: Option<Size>) -> Vec<Slot> {
        let mut sharing = sharing.max(1).min(sizes.len());
        let below = self.gap.h;
        let high = self.front - self.head;
        let mut columns = self.columns(sharing, |at| sizes[at].w);
        let down = open.map_or(0.0, |open| self.give_way(&mut columns, open));
        if down > 0.0 && high - down < LOWEST {
            columns.pop();
            sharing = columns.len();
        }
        let mut slots: Vec<Slot> = columns
            .iter()
            .map(|(from, width)| Slot {
                rect: Rect::new(*from, self.head, *width, high),
                scale: 1.0,
            })
            .collect();
        let mut near = sharing - slots.len();
        let Some(Slot { rect: last, .. }) = slots.last_mut() else {
            return slots;
        };
        if high - down >= LOWEST {
            last.y += down;
            last.h -= down;
        }
        let high = last.h;
        let lower = ((high - below) * LOWER).round();
        let mut shared = None;
        if near == 1 && lower >= LOWEST {
            last.h = high - below - lower;
            shared = Some(Rect::new(last.x, last.bottom() + below, last.w, lower));
            near = 0;
        }

        let fit = |room: f64, width: f64| ((room + below) / (width + below)).floor().max(1.0);
        let across = fit(last.w, self.sheet.w);
        let wide = ((last.w + below) / across - below).floor();
        let step = Size {
            w: wide + below,
            h: self.sheet.h + below,
        };
        let rows = (near as f64 / across).ceil();
        let rows = rows.min(((high - LOWEST) / step.h).floor()).max(0.0);
        last.h -= rows * step.h;
        let at_foot = (last.x, last.bottom() + below);
        slots.extend(shared.map(|rect| Slot { rect, scale: 1.0 }));

        let across = across as usize;
        let near = near.min(rows as usize * across);
        let small = sizes[slots.len()..].iter().enumerate().map(|(at, size)| {
            let (from, at, across) = if at < near {
                (at_foot, at, across)
            } else {
                let across = fit(self.width, wide) as usize;
                ((0.0, self.sheets()), at - near, across)
            };
            let x = from.0 + (at % across) as f64 * step.w;
            let y = from.1 + (at / across) as f64 * step.h;
            Slot {
                rect: Rect::new(x, y, wide, self.sheet.h),
                scale: (wide / size.w.clamp(1.0, self.most)).min(1.0),
            }
        });
        let small: Vec<Slot> = small.collect();
        slots.extend(small);
        slots
    }

    /// Where the one thing stands that has the whole width for now, except for what is open
    /// beside it.
    pub fn whole(&self, open: Option<Size>) -> Slot {
        let size = Size {
            w: self.width,
            h: 0.0,
        };
        self.arrange_with(&[size], 1, open)[0]
    }

    /// Makes room at the right for something of this size, and says how far down what
    /// stands there has to begin. The work gives up as much width as that takes.
    fn give_way(&self, columns: &mut [(f64, f64)], open: Size) -> f64 {
        let Some(&(from, width)) = columns.last() else {
            return 0.0;
        };
        let alone = columns.len() == 1;
        let clear = self.width - from - width - self.gap.w;
        if clear >= open.w {
            return 0.0;
        }
        let more = if alone {
            open.w - clear
        } else {
            (open.w - width).max(0.0)
        };
        let more = more.min((columns[0].1 - self.least).max(0.0));
        columns[0].1 -= more;
        if alone {
            return 0.0;
        }
        for column in &mut columns[1..] {
            column.0 -= more;
        }
        if let Some(last) = columns.last_mut() {
            last.1 += more;
        }
        open.h + self.gap.h
    }

    /// Where the small sheets begin that wait below everything.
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
