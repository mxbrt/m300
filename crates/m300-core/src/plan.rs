//! Orders vector paths so that cut-out parts stay in place and the head
//! travels little.

use crate::job::Point;

type Bounds = (i32, i32, i32, i32);

fn bounds(points: &[Point]) -> Bounds {
    points
        .iter()
        .fold((i32::MAX, i32::MAX, i32::MIN, i32::MIN), |b, &(x, y)| {
            (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y))
        })
}

fn contains(outer: Bounds, inner: Bounds) -> bool {
    outer.0 <= inner.0 && outer.1 <= inner.1 && outer.2 >= inner.2 && outer.3 >= inner.3
}

/// Orders paths by always taking the one that starts nearest to where the
/// previous one ended, beginning at `start`. Returns the end position.
fn nearest_first(mut paths: Vec<Vec<Point>>, start: Point, out: &mut Vec<Vec<Point>>) -> Point {
    let mut position = start;
    while !paths.is_empty() {
        let distance = |p: &Vec<Point>| {
            let dx = i64::from(p[0].0 - position.0);
            let dy = i64::from(p[0].1 - position.1);
            dx * dx + dy * dy
        };
        let next = (0..paths.len())
            .min_by_key(|&i| distance(&paths[i]))
            .expect("not empty");
        let path = paths.swap_remove(next);
        position = *path.last().expect("paths are not empty");
        out.push(path);
    }
    position
}

/// Orders the paths of one pen: inner shapes before the shapes around them,
/// so a part is still held by the sheet while its holes are cut, and within
/// that by shortest travel. Empty paths are dropped.
///
/// "Inside" is judged by bounding boxes.
pub fn order_paths(paths: Vec<Vec<Point>>) -> Vec<Vec<Point>> {
    let paths: Vec<Vec<Point>> = paths.into_iter().filter(|p| !p.is_empty()).collect();
    let boxes: Vec<Bounds> = paths.iter().map(|p| bounds(p)).collect();
    // How many other paths enclose each path.
    let depths: Vec<usize> = (0..paths.len())
        .map(|i| {
            (0..paths.len())
                .filter(|&j| j != i && contains(boxes[j], boxes[i]))
                .count()
        })
        .collect();

    let mut levels: Vec<usize> = depths.clone();
    levels.sort_unstable();
    levels.dedup();

    let mut tagged: Vec<(usize, Vec<Point>)> = depths.into_iter().zip(paths).collect();
    let mut out = Vec::with_capacity(tagged.len());
    let mut position = (0, 0);
    for level in levels.into_iter().rev() {
        let (group, rest): (Vec<_>, Vec<_>) = tagged.into_iter().partition(|(d, _)| *d == level);
        tagged = rest;
        let group = group.into_iter().map(|(_, p)| p).collect();
        position = nearest_first(group, position, &mut out);
    }
    out
}

/// Total distance the head moves with the laser off between the paths,
/// starting at the origin, in mils.
pub fn travel_mils(paths: &[Vec<Point>]) -> f64 {
    let mut position = (0, 0);
    let mut total = 0.0;
    for path in paths.iter().filter(|p| !p.is_empty()) {
        total += f64::from(path[0].0 - position.0).hypot(f64::from(path[0].1 - position.1));
        position = *path.last().expect("not empty");
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: i32, y: i32, size: i32) -> Vec<Point> {
        vec![
            (x, y),
            (x + size, y),
            (x + size, y + size),
            (x, y + size),
            (x, y),
        ]
    }

    #[test]
    fn inner_shapes_are_cut_before_the_shapes_around_them() {
        let outer = square(0, 0, 1000);
        let hole = square(100, 100, 300);
        let hole_in_hole = square(200, 200, 50);
        let got = order_paths(vec![outer.clone(), hole.clone(), hole_in_hole.clone()]);
        assert_eq!(got, vec![hole_in_hole, hole, outer]);
    }

    #[test]
    fn paths_at_the_same_depth_are_ordered_by_travel() {
        let far = square(9000, 0, 10);
        let near = square(100, 0, 10);
        let middle = square(4000, 0, 10);
        let got = order_paths(vec![far.clone(), near.clone(), middle.clone()]);
        assert_eq!(got, vec![near, middle, far]);
    }

    #[test]
    fn ordering_never_makes_travel_longer_than_a_bad_order() {
        let paths: Vec<_> = [7000, 100, 9000, 3000, 500]
            .iter()
            .map(|&x| square(x, 50, 20))
            .collect();
        assert!(travel_mils(&order_paths(paths.clone())) < travel_mils(&paths));
    }

    #[test]
    fn empty_paths_are_dropped_and_nothing_is_lost() {
        let got = order_paths(vec![vec![], square(0, 0, 5), vec![(3, 3)]]);
        assert_eq!(got.len(), 2);
        assert!(order_paths(vec![]).is_empty());
    }
}
