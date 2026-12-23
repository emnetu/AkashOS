use crate::{Point, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// What an arrow key leads to. Straight ahead beats close by.
pub fn toward(from: Point, direction: Direction, things: &[Rect]) -> Option<usize> {
    // Wider than half a right angle, so everything lies ahead of at least one key.
    const WIDEST: f64 = 1.5;
    const OFF_COURSE: f64 = 1.9;
    let cost = |thing: &Rect| {
        let to = thing.center();
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        let (ahead, aside) = match direction {
            Direction::Left => (-dx, dy.abs()),
            Direction::Right => (dx, dy.abs()),
            Direction::Up => (-dy, dx.abs()),
            Direction::Down => (dy, dx.abs()),
        };
        (ahead > 1.0 && aside <= ahead * WIDEST).then_some(ahead + aside * OFF_COURSE)
    };
    things
        .iter()
        .enumerate()
        .filter_map(|(index, thing)| Some((index, cost(thing)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}
