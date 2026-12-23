/// Bézier pieces from each point to the next: two handles and the point itself.
///
/// Steffen's monotone cubic (1990). A handle never leaves the span between the two
/// heights it joins, so neither does the curve.
pub(crate) fn curve(points: &[(f64, f64)]) -> Vec<[f64; 6]> {
    let pieces = points.len().saturating_sub(1);
    let run = |i: usize| points[i + 1].0 - points[i].0;
    let slope = |i: usize| {
        if run(i) > 0.0 {
            (points[i + 1].1 - points[i].1) / run(i)
        } else {
            0.0
        }
    };
    let inner = |i: usize| {
        let (before, after) = (slope(i - 1), slope(i));
        if before * after <= 0.0 {
            return 0.0;
        }
        let through = (before * run(i) + after * run(i - 1)) / (run(i - 1) + run(i));
        2.0 * before.signum() * before.abs().min(after.abs()).min(through.abs() / 2.0)
    };
    let tangent = |i: usize| match i {
        _ if pieces == 1 => slope(0),
        0 => (3.0 * slope(0) - inner(1)) / 2.0,
        _ if i == pieces => (3.0 * slope(i - 1) - inner(i - 1)) / 2.0,
        _ => inner(i),
    };
    (0..pieces)
        .map(|i| {
            let ((x0, y0), (x1, y1)) = (points[i], points[i + 1]);
            let third = run(i) / 3.0;
            let between = |y: f64| y.clamp(y0.min(y1), y0.max(y1));
            [
                x0 + third,
                between(y0 + tangent(i) * third),
                x1 - third,
                between(y1 - tangent(i + 1) * third),
                x1,
                y1,
            ]
        })
        .collect()
}

/// The points that keep a line's shape when there is only room for `most` of them, as
/// indexes. Largest triangle three buckets (Steinarsson, 2013): the first, the last, and
/// from each bucket between them the point that bends the line most.
pub(crate) fn thin(points: &[(f64, f64)], most: usize) -> Vec<usize> {
    let count = points.len();
    let most = most.max(3);
    if count <= most {
        return (0..count).collect();
    }
    let buckets = most - 2;
    let edge = |bucket: usize| 1 + bucket * (count - 2) / buckets;
    let mut kept = vec![0];
    for bucket in 0..buckets {
        let next = if bucket + 1 == buckets {
            &points[count - 1..]
        } else {
            &points[edge(bucket + 1)..edge(bucket + 2)]
        };
        let size = next.len() as f64;
        let x = next.iter().map(|p| p.0).sum::<f64>() / size;
        let y = next.iter().map(|p| p.1).sum::<f64>() / size;
        let last = points[kept[bucket]];
        let bend = |i: &usize| {
            let point = points[*i];
            ((last.0 - x) * (point.1 - last.1) - (last.0 - point.0) * (y - last.1)).abs()
        };
        kept.extend((edge(bucket)..edge(bucket + 1)).max_by(|a, b| bend(a).total_cmp(&bend(b))));
    }
    kept.push(count - 1);
    kept
}
