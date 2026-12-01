//! Lining things up while they're dragged (spec 09, BOARD-190): what's
//! dragged snaps to the edges and middles of what's near it, and a guide
//! line shows each line it snapped to.

use nodus_domain::Rect;

use crate::geometry::Point;

/// How a drag snapped: how far it moved what's dragged, and the guides to
/// draw, each from one end to the other, in board units.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snap {
    pub dx: f64,
    pub dy: f64,
    pub lines: Vec<(Point, Point)>,
}

/// How far a guide runs past what it lines up, in board units.
const OVERHANG: f64 = 10.0;

/// The left, middle and right of a box (or its top, middle and bottom).
fn stops(start: f64, size: f64) -> [f64; 3] {
    [start, start + size / 2.0, start + size]
}

/// Snaps `moving` to the nearest edge or middle of `others` within `tol`
/// each way: across to their lefts, middles and rights, and down to their
/// tops, middles and bottoms.
pub fn snap(moving: Rect, others: &[Rect], tol: f64) -> Snap {
    let nearest = |mine: [f64; 3], theirs: &dyn Fn(&Rect) -> [f64; 3]| {
        let mut best: Option<(f64, f64)> = None;
        for o in others {
            for t in theirs(o) {
                for m in mine {
                    let d = t - m;
                    if d.abs() <= tol && best.is_none_or(|(bd, _)| d.abs() < bd.abs()) {
                        best = Some((d, t));
                    }
                }
            }
        }
        best
    };
    let across = nearest(stops(moving.x, moving.w), &|o| stops(o.x, o.w));
    let down = nearest(stops(moving.y, moving.h), &|o| stops(o.y, o.h));
    let (dx, dy) = (across.map_or(0.0, |a| a.0), down.map_or(0.0, |d| d.0));
    let moved = Rect {
        x: moving.x + dx,
        y: moving.y + dy,
        ..moving
    };
    let mut lines = Vec::new();
    if let Some((_, x)) = across {
        let (mut top, mut bottom) = (moved.y, moved.y + moved.h);
        for o in others
            .iter()
            .filter(|o| stops(o.x, o.w).iter().any(|v| (v - x).abs() < 0.5))
        {
            top = top.min(o.y);
            bottom = bottom.max(o.y + o.h);
        }
        lines.push((
            Point { x, y: top - OVERHANG },
            Point {
                x,
                y: bottom + OVERHANG,
            },
        ));
    }
    if let Some((_, y)) = down {
        let (mut left, mut right) = (moved.x, moved.x + moved.w);
        for o in others
            .iter()
            .filter(|o| stops(o.y, o.h).iter().any(|v| (v - y).abs() < 0.5))
        {
            left = left.min(o.x);
            right = right.max(o.x + o.w);
        }
        lines.push((Point { x: left - OVERHANG, y }, Point { x: right + OVERHANG, y }));
    }
    Snap { dx, dy, lines }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn snaps_to_the_nearest_edge_or_middle_each_way() {
        let other = rect(0.0, 0.0, 160.0, 72.0);
        // 4 below its middle and 3 right of its left: both snap.
        let s = snap(rect(3.0, 200.0, 160.0, 80.0), &[other], 6.0);
        assert_eq!((s.dx, s.dy), (-3.0, 0.0));
        assert_eq!(s.lines, vec![(Point { x: 0.0, y: -10.0 }, Point { x: 0.0, y: 290.0 })]);
        // Middles in a row.
        let s = snap(rect(300.0, -9.0, 160.0, 100.0), &[other], 6.0);
        assert_eq!(s.dy, -5.0);
        assert_eq!(s.lines.len(), 1);
        assert_eq!(s.lines[0].0.y, 36.0);
        // Too far: nothing.
        assert_eq!(snap(rect(20.0, 300.0, 50.0, 50.0), &[other], 6.0), Snap::default());
    }
}
