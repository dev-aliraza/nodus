//! A rail's tickets drawn as a small dependency diagram (RAIL-040…RAIL-048):
//! each a row below what it needs, groups joined by arrows in the leftmost
//! columns, loners filling the free places, and the places of tickets that
//! moved on kept where they were. Positions are in board units from the
//! rail's top-left corner.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use nodus_domain::{BoardRail, BoardTicket, Rect};

use super::order::Tickets;
use crate::geometry::Point;

/// RAIL-022: the header's height; the diagram starts 8 below it.
pub const HEADER_H: f64 = 56.0;
pub const DIAGRAM_TOP: f64 = HEADER_H + 8.0;
/// RAIL-043: a ticket's chip, and the room between them.
pub const CHIP_W: f64 = 124.0;
pub const CHIP_H: f64 = 44.0;
pub const COL_GAP: f64 = 12.0;
pub const ROW_STEP: f64 = 68.0;
/// RAIL-047: a need's arrow goes down this far, to the middle of the gap
/// under its row, before it goes across.
pub const ARROW_DROP: f64 = (ROW_STEP - CHIP_H) / 2.0;
/// RAIL-022, RAIL-043: how far in from the lane's left the header and the
/// first column are.
pub const INSET: f64 = 14.0;
/// How far in from the lane's right the last column may come: less than
/// the left's, so the default rail (286 wide) holds two columns (RAIL-042).
pub const RIGHT_INSET_MIN: f64 = 10.0;
/// RAIL-043: the add row is this far under the last row.
pub const ADD_ROW_GAP: f64 = 16.0;
/// RAIL-029: a rail's height without rows; each row adds a step.
pub const BASE_H: f64 = 116.0;

/// RAIL-042: how many columns of chips fit across a rail `w` wide.
pub fn columns(w: f64) -> usize {
    let n = ((w - INSET - RIGHT_INSET_MIN + COL_GAP) / (CHIP_W + COL_GAP)).floor();
    if n.is_finite() && n >= 1.0 { n as usize } else { 1 }
}

/// Where a chip is drawn in a rail's diagram.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub id: String,
    /// RAIL-048: for the place of a ticket that moved on, the rail it went
    /// to from here.
    pub moved_to: Option<String>,
    pub row: usize,
    pub col: usize,
    pub rect: Rect,
}

/// RAIL-047: an arrow from a need's chip to the ticket that waits for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    /// The need.
    pub from: String,
    /// The ticket that waits for it.
    pub to: String,
    /// The rail's brain set it (RAIL-128).
    pub brain: bool,
    /// The middle of the bottom of the need's chip, and of the top of the
    /// ticket's.
    pub start: Point,
    pub end: Point,
    /// Where it runs, from `start` to `end`, through the gaps between the
    /// chips (RAIL-047): its corners, which the window rounds.
    pub corners: Vec<Point>,
}

/// A rail's diagram.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub cols: usize,
    pub rows: usize,
    /// The tickets and places, in the rail's order.
    pub slots: Vec<Slot>,
    pub arrows: Vec<Arrow>,
}

impl Layout {
    pub fn slot(&self, id: &str) -> Option<&Slot> {
        self.slots.iter().find(|s| s.id == id)
    }

    /// TICKET-010: the top of the add row: under the last row, or at the top
    /// of an empty rail's diagram.
    pub fn add_row_y(&self) -> f64 {
        if self.rows == 0 {
            DIAGRAM_TOP
        } else {
            row_y(self.rows - 1) + CHIP_H + ADD_ROW_GAP
        }
    }
}

fn row_y(row: usize) -> f64 {
    DIAGRAM_TOP + row as f64 * ROW_STEP
}

fn col_x(col: usize) -> f64 {
    INSET + col as f64 * (CHIP_W + COL_GAP)
}

/// RAIL-048: the tickets that moved on from this rail whose places it still
/// draws: done on it, on another rail now, and not cleared (RAIL-033).
pub fn places<'a>(rail: &BoardRail, tickets: &Tickets<'a>) -> Vec<&'a BoardTicket> {
    tickets
        .all()
        .iter()
        .copied()
        .filter(|t| t.rail != rail.id && t.passed.contains(&rail.id) && !rail.cleared.contains(&t.id))
        .collect()
}

/// RAIL-048: where a ticket went from `rail_id`: the rail after it in its
/// `passed`, else the one it's on.
pub fn moved_to<'a>(ticket: &'a BoardTicket, rail_id: &str) -> &'a str {
    ticket
        .passed
        .iter()
        .rposition(|r| r == rail_id)
        .and_then(|i| ticket.passed.get(i + 1))
        .unwrap_or(&ticket.rail)
}

/// RAIL-029: how tall a rail is drawn: the height it was given, or taller,
/// down to its diagram's end.
pub fn drawn_height(rail: &BoardRail, layout: &Layout) -> f64 {
    rail.h.max(BASE_H + ROW_STEP * layout.rows as f64)
}

/// The box a rail is drawn in, which links hold and other things keep clear
/// of (RAIL-020, RAIL-029).
pub fn drawn_rect(rail: &BoardRail, tickets: &Tickets<'_>) -> Rect {
    Rect {
        h: drawn_height(rail, &layout(rail, tickets)),
        ..rail.rect()
    }
}

/// One chip to lay out, with when it came onto the rail.
struct Item<'a> {
    ticket: &'a BoardTicket,
    moved_to: Option<String>,
}

impl Item<'_> {
    /// The rail's order (RAIL-041). A place's ticket has left, so it goes
    /// by when it was made, which keeps it where it was for a ticket that
    /// started on this rail.
    fn order(&self, other: &Self) -> Ordering {
        let since = |i: &Self| {
            if i.moved_to.is_some() {
                i.ticket.created_at
            } else {
                i.ticket.since
            }
        };
        since(self)
            .total_cmp(&since(other))
            .then(self.ticket.number.cmp(&other.ticket.number))
    }
}

/// The places taken in each row of the diagram: a row with no room left
/// goes on in more rows under it.
struct Grid {
    cols: usize,
    /// For each row of needs, its lines of columns.
    rows: Vec<Vec<Vec<bool>>>,
}

impl Grid {
    /// The leftmost free column in row `row`, in a new line under it when
    /// it's full. Returns (row, line, column).
    fn take_in_row(&mut self, row: usize) -> (usize, usize, usize) {
        while self.rows.len() <= row {
            self.rows.push(Vec::new());
        }
        let cols = self.cols;
        let lines = &mut self.rows[row];
        for (line, taken) in lines.iter_mut().enumerate() {
            if let Some(col) = taken.iter().position(|t| !t) {
                taken[col] = true;
                return (row, line, col);
            }
        }
        let mut taken = vec![false; cols];
        taken[0] = true;
        lines.push(taken);
        (row, lines.len() - 1, 0)
    }

    /// The first free place from the top, left to right, in a new row at
    /// the bottom when there's none.
    fn take_anywhere(&mut self) -> (usize, usize, usize) {
        for (row, lines) in self.rows.iter_mut().enumerate() {
            for (line, taken) in lines.iter_mut().enumerate() {
                if let Some(col) = taken.iter().position(|t| !t) {
                    taken[col] = true;
                    return (row, line, col);
                }
            }
        }
        let row = self.rows.len();
        self.take_in_row(row)
    }

    /// The drawn row of each (row, line), counting every line.
    fn drawn_rows(&self) -> HashMap<(usize, usize), usize> {
        let mut out = HashMap::new();
        let mut at = 0;
        for (row, lines) in self.rows.iter().enumerate() {
            for line in 0..lines.len() {
                out.insert((row, line), at);
                at += 1;
            }
        }
        out
    }

    fn line_count(&self) -> usize {
        self.rows.iter().map(Vec::len).sum()
    }
}

/// RAIL-040…RAIL-043, RAIL-048: a rail's tickets and the places of those
/// that moved on, laid out in rows by what they need and in as many columns
/// as fit across it.
pub fn layout(rail: &BoardRail, tickets: &Tickets<'_>) -> Layout {
    let mut items: Vec<Item<'_>> = tickets
        .on_rail(&rail.id)
        .into_iter()
        .map(|ticket| Item { ticket, moved_to: None })
        .chain(places(rail, tickets).into_iter().map(|ticket| Item {
            ticket,
            moved_to: Some(moved_to(ticket, &rail.id).to_owned()),
        }))
        .collect();
    items.sort_by(Item::order);
    let index: HashMap<&str, usize> = items
        .iter()
        .enumerate()
        .map(|(i, t)| (t.ticket.id.as_str(), i))
        .collect();
    // RAIL-040: only needs drawn on this rail get arrows.
    let needs: Vec<Vec<usize>> = items
        .iter()
        .map(|item| {
            let mut out: Vec<usize> = Vec::new();
            for n in &item.ticket.needs {
                if let Some(&i) = index.get(n.as_str())
                    && !out.contains(&i)
                {
                    out.push(i);
                }
            }
            out
        })
        .collect();

    // RAIL-041: a row below the lowest of its needs drawn here.
    let mut rows: Vec<Option<usize>> = vec![None; items.len()];
    for i in 0..items.len() {
        row_of(i, &needs, &mut rows, &mut HashSet::new());
    }
    let rows: Vec<usize> = rows.into_iter().map(|r| r.unwrap_or(0)).collect();

    // RAIL-042: tickets joined by arrows, a group at a time.
    let mut group: Vec<usize> = (0..items.len()).collect();
    fn root(group: &mut [usize], i: usize) -> usize {
        let mut i = i;
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for (i, ns) in needs.iter().enumerate() {
        for &n in ns {
            let (a, b) = (root(&mut group, i), root(&mut group, n));
            if a != b {
                group[a.max(b)] = a.min(b);
            }
        }
    }
    let roots: Vec<usize> = (0..items.len()).map(|i| root(&mut group, i)).collect();
    let mut members: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, &r) in roots.iter().enumerate() {
        members.entry(r).or_default().push(i);
    }

    let cols = columns(rail.w);
    let mut grid = Grid { cols, rows: Vec::new() };
    let mut at: Vec<(usize, usize, usize)> = vec![(0, 0, 0); items.len()];
    // Groups in the order of their first ticket, which is their root.
    let mut groups: Vec<&Vec<usize>> = members.values().filter(|m| m.len() > 1).collect();
    groups.sort_by_key(|m| m[0]);
    for m in groups {
        let mut m = m.clone();
        m.sort_by_key(|&i| (rows[i], i));
        for i in m {
            at[i] = grid.take_in_row(rows[i]);
        }
    }
    // Then the loners, in the free places.
    for i in 0..items.len() {
        if members[&roots[i]].len() == 1 {
            at[i] = grid.take_anywhere();
        }
    }

    let drawn = grid.drawn_rows();
    let slots: Vec<Slot> = items
        .iter()
        .zip(&at)
        .map(|(item, &(row, line, col))| {
            let row = drawn[&(row, line)];
            Slot {
                id: item.ticket.id.clone(),
                moved_to: item.moved_to.clone(),
                row,
                col,
                rect: Rect {
                    x: col_x(col),
                    y: row_y(row),
                    w: CHIP_W,
                    h: CHIP_H,
                },
            }
        })
        .collect();
    let taken: HashSet<(usize, usize)> = slots.iter().map(|s| (s.row, s.col)).collect();
    let mut arrows = Vec::new();
    for (i, ns) in needs.iter().enumerate() {
        for &n in ns {
            let corners = route(&slots[n], &slots[i], &taken);
            arrows.push(Arrow {
                from: slots[n].id.clone(),
                to: slots[i].id.clone(),
                brain: items[i].ticket.brain_needs.contains_key(&slots[n].id),
                start: corners[0],
                end: corners[corners.len() - 1],
                corners,
            });
        }
    }
    Layout {
        cols,
        rows: grid.line_count(),
        slots,
        arrows,
    }
}

/// RAIL-047: where a need's arrow runs, from the middle of the bottom of
/// the need's chip (`from`) to the middle of the top of the ticket's (`to`,
/// in a row below it), never through another chip (`taken` holds every
/// chip's row and column):
/// - straight down in one column, or down 12, across the gap under the
///   need's row and down into the ticket, while nothing is drawn between
///   them in the ticket's column;
/// - else down 12, across that gap to the 12-unit gap between columns
///   beside the ticket's column (on the need's side; left of it in one
///   column, or right of the first column), down that gap to the gap over
///   the ticket's row, across to the ticket and down into it.
pub fn route(from: &Slot, to: &Slot, taken: &HashSet<(usize, usize)>) -> Vec<Point> {
    let start = Point {
        x: from.rect.x + from.rect.w / 2.0,
        y: from.rect.y + from.rect.h,
    };
    let end = Point {
        x: to.rect.x + to.rect.w / 2.0,
        y: to.rect.y,
    };
    let under = start.y + ARROW_DROP;
    let blocked = (from.row + 1..to.row).any(|row| taken.contains(&(row, to.col)));
    if !blocked {
        if from.col == to.col {
            return vec![start, end];
        }
        return vec![start, Point { x: start.x, y: under }, Point { x: end.x, y: under }, end];
    }
    let left_of = to.rect.x - COL_GAP / 2.0;
    let right_of = to.rect.x + to.rect.w + COL_GAP / 2.0;
    let gap = match from.col.cmp(&to.col) {
        Ordering::Greater => right_of,
        Ordering::Less => left_of,
        Ordering::Equal if to.col > 0 => left_of,
        Ordering::Equal => right_of,
    };
    let over = end.y - ARROW_DROP;
    vec![
        start,
        Point { x: start.x, y: under },
        Point { x: gap, y: under },
        Point { x: gap, y: over },
        Point { x: end.x, y: over },
        end,
    ]
}

/// The row of needs item `i` is in; a loop (which is refused, TICKET-024)
/// counts as no need.
fn row_of(i: usize, needs: &[Vec<usize>], rows: &mut [Option<usize>], visiting: &mut HashSet<usize>) -> usize {
    if let Some(r) = rows[i] {
        return r;
    }
    if !visiting.insert(i) {
        return 0;
    }
    let mut row = 0;
    for &n in &needs[i] {
        if !visiting.contains(&n) {
            row = row.max(row_of(n, needs, rows, visiting) + 1);
        }
    }
    visiting.remove(&i);
    rows[i] = Some(row);
    row
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rails::tests::{rail, ticket};
    use nodus_domain::TicketStatus;

    fn needing(id: &str, number: u32, needs: &[&str]) -> BoardTicket {
        BoardTicket {
            needs: needs.iter().map(|n| (*n).to_owned()).collect(),
            ..ticket(id, number, "code")
        }
    }

    fn at(layout: &Layout, id: &str) -> (usize, usize) {
        let s = layout.slot(id).unwrap();
        (s.row, s.col)
    }

    #[test]
    fn rail_042_columns_fit_the_lane() {
        assert_eq!(columns(200.0), 1);
        assert_eq!(columns(286.0), 2, "the default rail holds two");
        assert_eq!(columns(420.0), 3);
        assert_eq!(columns(4000.0), 29);
        assert_eq!(columns(10.0), 1);
    }

    #[test]
    fn rail_041_a_chain_stays_in_the_first_column() {
        let a = needing("a", 1, &[]);
        let b = needing("b", 2, &["a"]);
        let c = needing("c", 3, &["b"]);
        let l = layout(&rail("code"), &Tickets::new([&a, &b, &c]));
        assert_eq!((at(&l, "a"), at(&l, "b"), at(&l, "c")), ((0, 0), (1, 0), (2, 0)));
        assert_eq!((l.rows, l.cols, l.arrows.len()), (3, 2, 2));
        let arrow = &l.arrows[0];
        assert_eq!((arrow.from.as_str(), arrow.to.as_str()), ("a", "b"));
        assert_eq!(
            (arrow.start, arrow.end),
            (Point { x: 76.0, y: 108.0 }, Point { x: 76.0, y: 132.0 })
        );
        assert_eq!(
            l.slot("c").unwrap().rect,
            Rect {
                x: 14.0,
                y: 200.0,
                w: 124.0,
                h: 44.0
            }
        );
    }

    #[test]
    fn rail_042_a_diamond_takes_the_first_two_columns() {
        let a = needing("a", 1, &[]);
        let b = needing("b", 2, &["a"]);
        let c = needing("c", 3, &["a"]);
        let d = needing("d", 4, &["b", "c"]);
        let l = layout(&rail("code"), &Tickets::new([&a, &b, &c, &d]));
        assert_eq!(
            (at(&l, "a"), at(&l, "b"), at(&l, "c"), at(&l, "d")),
            ((0, 0), (1, 0), (1, 1), (2, 0))
        );
        assert_eq!(l.arrows.len(), 4);
    }

    #[test]
    fn rail_042_loners_fill_the_free_places_and_full_rows_go_on_under() {
        let a = needing("a", 1, &[]);
        let b = needing("b", 2, &["a"]);
        let loners: Vec<BoardTicket> = (3..=6).map(|n| needing(&format!("l{n}"), n, &[])).collect();
        let mut all = vec![&a, &b];
        all.extend(loners.iter());
        let l = layout(&rail("code"), &Tickets::new(all));
        // The chain takes column 0; the loners fill column 1, then a new row.
        assert_eq!((at(&l, "a"), at(&l, "b")), ((0, 0), (1, 0)));
        assert_eq!((at(&l, "l3"), at(&l, "l4")), ((0, 1), (1, 1)));
        assert_eq!((at(&l, "l5"), at(&l, "l6")), ((2, 0), (2, 1)));
        assert_eq!(l.rows, 3);
        // A row of needs with no room left goes on in a row under it.
        let wide: Vec<BoardTicket> = (2..=4).map(|n| needing(&format!("w{n}"), n, &["a"])).collect();
        let mut all = vec![&a];
        all.extend(wide.iter());
        let l = layout(&rail("code"), &Tickets::new(all));
        assert_eq!((at(&l, "w2"), at(&l, "w3"), at(&l, "w4")), ((1, 0), (1, 1), (2, 0)));
    }

    #[test]
    fn rail_048_a_place_keeps_its_slot_and_arrows() {
        let mut a = needing("a", 1, &[]);
        let b = needing("b", 2, &["a"]);
        let before = layout(&rail("code"), &Tickets::new([&a, &b]));
        a.rail = "review".into();
        a.since = 99.0;
        a.status = TicketStatus::Waiting;
        a.passed = vec!["code".into()];
        let after = layout(&rail("code"), &Tickets::new([&a, &b]));
        assert_eq!(
            before.slots.iter().map(|s| (s.row, s.col)).collect::<Vec<_>>(),
            after.slots.iter().map(|s| (s.row, s.col)).collect::<Vec<_>>()
        );
        assert_eq!(after.slot("a").unwrap().moved_to.as_deref(), Some("review"));
        assert_eq!(after.arrows.len(), 1);
        // Cleared, it isn't drawn.
        let mut cleared = rail("code");
        cleared.cleared = vec!["a".into()];
        let l = layout(&cleared, &Tickets::new([&a, &b]));
        assert_eq!(l.slots.len(), 1);
        assert!(l.arrows.is_empty());
        // It went from Code to the rail after Code in its passed.
        a.passed = vec!["code".into(), "review".into()];
        a.rail = "release".into();
        assert_eq!(moved_to(&a, "code"), "review");
        assert_eq!(moved_to(&a, "review"), "release");
    }

    #[test]
    fn rail_029_a_rail_grows_to_fit_its_diagram() {
        let rail = rail("code");
        let chain = |n: u32| -> Vec<BoardTicket> {
            (1..=n)
                .map(|i| {
                    let needs: Vec<String> = if i == 1 { vec![] } else { vec![format!("t{}", i - 1)] };
                    BoardTicket {
                        needs,
                        ..ticket(&format!("t{i}"), i, "code")
                    }
                })
                .collect()
        };
        let five = chain(5);
        assert_eq!(drawn_height(&rail, &layout(&rail, &Tickets::new(&five))), 470.0);
        let six = chain(6);
        assert_eq!(drawn_height(&rail, &layout(&rail, &Tickets::new(&six))), 524.0);
        assert_eq!(drawn_rect(&rail, &Tickets::new(&six)).h, 524.0);
        let empty = layout(&rail, &Tickets::new([]));
        assert_eq!((empty.rows, empty.add_row_y()), (0, 64.0));
        assert_eq!(
            layout(&rail, &Tickets::new(&five)).add_row_y(),
            64.0 + 4.0 * 68.0 + 44.0 + 16.0
        );
    }

    /// A slot at a row and column, as the layout places it.
    fn slot(row: usize, col: usize) -> Slot {
        Slot {
            id: format!("{row}-{col}"),
            moved_to: None,
            row,
            col,
            rect: Rect {
                x: col_x(col),
                y: row_y(row),
                w: CHIP_W,
                h: CHIP_H,
            },
        }
    }

    fn taken(slots: &[(usize, usize)]) -> HashSet<(usize, usize)> {
        slots.iter().copied().collect()
    }

    /// Whether a polyline crosses a chip's box (a hair inside its edge).
    fn crosses(line: &[Point], r: Rect) -> bool {
        line.windows(2).any(|w| {
            (0..=100).any(|i| {
                let t = f64::from(i) / 100.0;
                let (x, y) = (w[0].x + (w[1].x - w[0].x) * t, w[0].y + (w[1].y - w[0].y) * t);
                x > r.x + 0.5 && x < r.x + r.w - 0.5 && y > r.y + 0.5 && y < r.y + r.h - 0.5
            })
        })
    }

    #[test]
    fn rail_047_an_arrow_goes_down_or_bends_across_when_nothing_is_in_the_way() {
        let all = taken(&[(0, 0), (1, 0), (1, 1)]);
        // Straight down in one column.
        assert_eq!(
            route(&slot(0, 0), &slot(1, 0), &all),
            vec![Point { x: 76.0, y: 108.0 }, Point { x: 76.0, y: 132.0 }]
        );
        // Down 12, across, then down.
        assert_eq!(
            route(&slot(0, 0), &slot(1, 1), &all),
            vec![
                Point { x: 76.0, y: 108.0 },
                Point { x: 76.0, y: 120.0 },
                Point { x: 212.0, y: 120.0 },
                Point { x: 212.0, y: 132.0 },
            ]
        );
        // Two rows down with nothing between, still the plain way.
        let sparse = taken(&[(0, 1), (2, 0)]);
        assert_eq!(route(&slot(0, 1), &slot(2, 0), &sparse).len(), 4);
    }

    #[test]
    fn rail_047_an_arrow_goes_round_the_chips_in_its_way() {
        // A need in column 1 for a ticket two rows down in column 0, with a
        // chip in column 0 between them: through the gap between the
        // columns, not through that chip.
        let all = taken(&[(0, 0), (0, 1), (1, 0), (2, 0)]);
        let line = route(&slot(0, 1), &slot(2, 0), &all);
        assert_eq!(
            line,
            vec![
                Point { x: 212.0, y: 108.0 },
                Point { x: 212.0, y: 120.0 },
                Point { x: 144.0, y: 120.0 },
                Point { x: 144.0, y: 188.0 },
                Point { x: 76.0, y: 188.0 },
                Point { x: 76.0, y: 200.0 },
            ]
        );
        for (row, col) in [(0, 0), (1, 0), (1, 1)] {
            assert!(!crosses(&line, slot(row, col).rect), "through {row},{col}");
        }
        // The other way round: in the gap left of the ticket's column.
        let line = route(&slot(0, 0), &slot(3, 1), &taken(&[(0, 0), (2, 1), (3, 1)]));
        assert_eq!(line[2].x, 144.0);
        assert!(!crosses(&line, slot(2, 1).rect));
        // In one column, round a chip between: beside the first column…
        let line = route(&slot(0, 0), &slot(2, 0), &taken(&[(0, 0), (1, 0), (2, 0)]));
        assert_eq!((line[2].x, line[3].y), (144.0, 188.0));
        assert!(!crosses(&line, slot(1, 0).rect));
        // …or left of any other.
        let line = route(&slot(0, 2), &slot(3, 2), &taken(&[(0, 2), (1, 2), (3, 2)]));
        assert_eq!(line[2].x, col_x(2) - 6.0);
        assert!(!crosses(&line, slot(1, 2).rect));
        // Every run is straight, and it ends going down into the ticket.
        assert!(line.windows(2).all(|w| w[0].x == w[1].x || w[0].y == w[1].y));
        assert_eq!(line[line.len() - 2].x, line[line.len() - 1].x);
    }

    #[test]
    fn rail_047_a_laid_out_diagram_keeps_its_arrows_off_other_chips() {
        // RAIL-042: a, then b needs a (column 0); c, d loners; e needs c, two
        // rows under it, with b in its way.
        let a = needing("a", 1, &[]);
        let b = needing("b", 2, &["a"]);
        let c = needing("c", 3, &[]);
        let d = needing("d", 4, &["c"]);
        let e = needing("e", 5, &["d", "a"]);
        let l = layout(&rail("code"), &Tickets::new([&a, &b, &c, &d, &e]));
        for arrow in &l.arrows {
            for s in &l.slots {
                if s.id != arrow.from && s.id != arrow.to {
                    assert!(
                        !crosses(&arrow.corners, s.rect),
                        "{} → {} through {}",
                        arrow.from,
                        arrow.to,
                        s.id
                    );
                }
            }
        }
    }

    #[test]
    fn rail_047_a_need_the_brain_set_is_marked() {
        let a = needing("a", 1, &[]);
        let mut b = needing("b", 2, &["a"]);
        b.brain_needs.insert("a".into(), "same file".into());
        let l = layout(&rail("code"), &Tickets::new([&a, &b]));
        assert!(l.arrows[0].brain);
    }
}
