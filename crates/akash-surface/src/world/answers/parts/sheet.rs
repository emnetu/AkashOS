//! Where pictures stand beside each other: in rows, each picture in its own proportions, and
//! nothing cut off.

/// What is between two pictures, and between two rows.
pub const GAP: f64 = 12.0;

/// Pictures that stand in one row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    pub count: usize,
    /// How wide they are together if they are 1 high.
    pub share: f64,
}

impl Line {
    pub fn of(ratios: &[f64]) -> Self {
        Self {
            count: ratios.len(),
            share: ratios.iter().sum(),
        }
    }

    fn gaps(self) -> f64 {
        GAP * self.count.saturating_sub(1) as f64
    }

    /// How high it is if it fills this width.
    pub fn tall(self, wide: f64) -> f64 {
        (wide - self.gaps()) / self.share.max(0.01)
    }

    pub fn wide(self, tall: f64) -> f64 {
        self.share * tall + self.gaps()
    }
}

/// As many rows as fit into `high`, because then the pictures are largest. All of them are
/// equally wide and hold about the same, so they are about equally high. `below` is what
/// stands under each row.
pub fn lines(ratios: &[f64], wide: f64, high: f64, below: f64) -> Vec<Line> {
    let all: f64 = ratios.iter().sum();
    let mut fitting = broken(ratios, all);
    for count in 2..=ratios.len() {
        let lines = broken(ratios, all / count as f64);
        let tall: f64 = lines.iter().map(|line| line.tall(wide) + below).sum();
        if tall > high {
            break;
        }
        fitting = lines;
    }
    fitting
}
/// A picture belongs to the row its middle lies in.
fn broken(ratios: &[f64], share: f64) -> Vec<Line> {
    let mut lines: Vec<(usize, Line)> = Vec::new();
    let mut before = 0.0;
    for ratio in ratios {
        let place = ((before + ratio / 2.0) / share) as usize;
        match lines.last_mut() {
            Some((at, line)) if *at == place => {
                line.count += 1;
                line.share += ratio;
            }
            _ => lines.push((place, Line::of(&[*ratio]))),
        }
        before += ratio;
    }
    lines.into_iter().map(|(_, line)| line).collect()
}

/// The picture one row further up or down that is nearest to straight on. A place is the
/// middle of a picture and its upper edge.
pub fn beyond(places: &[(f64, f64)], at: usize, down: bool) -> Option<usize> {
    let (x, y) = *places.get(at)?;
    let far = |edge: f64| if down { edge - y } else { y - edge };
    let ways = places.iter().map(|(_, edge)| far(*edge));
    let next = ways.filter(|far| *far > 1.0).fold(f64::INFINITY, f64::min);
    let row = places.iter().enumerate();
    let row = row.filter(|(_, (_, edge))| (far(*edge) - next).abs() < 1.0);
    let aside = |place: &(f64, f64)| (place.0 - x).abs();
    row.min_by(|a, b| aside(a.1).total_cmp(&aside(b.1)))
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(ratios: &[f64], wide: f64, high: f64) -> Vec<usize> {
        let lines = lines(ratios, wide, high, GAP);
        lines.iter().map(|line| line.count).collect()
    }

    #[test]
    fn an_album_is_one_row_where_two_would_not_fit() {
        let three = [16.0 / 9.0, 2.0 / 3.0, 1.5];
        assert_eq!(counts(&three, 1136.0, 510.0), [3]);
        let tall = Line::of(&three).tall(1136.0);
        assert_eq!(tall.round(), 282.0);
        assert_eq!(Line::of(&three).wide(tall).round(), 1136.0);
        assert_eq!(counts(&three, 420.0, 510.0), [2, 1]);
        // There is a row even where nothing fits.
        assert_eq!(counts(&three, 1136.0, 90.0), [3]);
    }

    #[test]
    fn many_pictures_stand_in_rows_that_are_about_equally_high_and_fit() {
        let many: Vec<f64> = [1.5, 0.8, 1.0, 0.8, 1.5, 1.0].repeat(4);
        let lines = lines(&many, 1136.0, 510.0, GAP);
        assert_eq!(lines.iter().map(|line| line.count).sum::<usize>(), 24);
        let tall: Vec<f64> = lines.iter().map(|line| line.tall(1136.0)).collect();
        let (low, high) = tall.iter().fold((f64::MAX, 0.0_f64), |(low, high), t| {
            (low.min(*t), high.max(*t))
        });
        assert!(low > 100.0 && high < 1.3 * low, "{tall:?}");
        assert!(tall.iter().map(|tall| tall + GAP).sum::<f64>() <= 510.0);
    }

    #[test]
    fn one_very_wide_picture_does_not_put_every_other_one_in_a_row_of_its_own() {
        assert_eq!(counts(&[1.5, 1.5, 10.0, 1.5], 1136.0, 510.0), [2, 2]);
    }
    #[test]
    fn up_and_down_lead_to_the_nearest_picture_of_the_next_row() {
        let places = [
            (100.0, 0.0),
            (300.0, 0.0),
            (80.0, 200.0),
            (290.0, 200.0),
            (150.0, 400.0),
        ];
        assert_eq!(beyond(&places, 1, true), Some(3));
        assert_eq!(beyond(&places, 3, true), Some(4));
        assert_eq!(beyond(&places, 4, false), Some(2));
        assert_eq!(beyond(&places, 0, false), None);
        assert_eq!(beyond(&places, 4, true), None);
    }
}
