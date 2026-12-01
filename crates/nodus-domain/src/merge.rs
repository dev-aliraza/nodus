//! A doc's text compared and merged by lines (spec 24): what changed when
//! its file changed on disk (DOC-053), and a change on disk merged with the
//! editor's unsaved edits, three ways (DOC-054).

use std::ops::Range;

/// A stretch of lines one side changed: `a` in the old text's lines, `b`
/// in the new text's. Either may be empty (lines only added or removed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub a: Range<usize>,
    pub b: Range<usize>,
}

/// The longest stretch compared line by line: past this many line pairs
/// the changed middle is taken as one hunk.
const MAX_CELLS: usize = 1_000_000;

/// The lines that differ between `a` and `b`, in order: what's the same at
/// either end is left out, and the middle compared by the longest common
/// run of lines.
pub fn line_hunks(a: &[&str], b: &[&str]) -> Vec<Hunk> {
    let head = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (am, bm) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if am.is_empty() && bm.is_empty() {
        return Vec::new();
    }
    if am.is_empty() || bm.is_empty() || am.len() * bm.len() > MAX_CELLS {
        return vec![Hunk {
            a: head..head + am.len(),
            b: head..head + bm.len(),
        }];
    }
    // The common run's length from each pair of positions to the ends.
    let (n, m) = (am.len(), bm.len());
    let mut run = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            run[i * (m + 1) + j] = if am[i] == bm[j] {
                run[(i + 1) * (m + 1) + j + 1] + 1
            } else {
                run[(i + 1) * (m + 1) + j].max(run[i * (m + 1) + j + 1])
            };
        }
    }
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open: Option<(usize, usize)> = None;
    let close = |open: &mut Option<(usize, usize)>, i: usize, j: usize, hunks: &mut Vec<Hunk>| {
        if let Some((ai, bj)) = open.take() {
            hunks.push(Hunk {
                a: head + ai..head + i,
                b: head + bj..head + j,
            });
        }
    };
    while i < n || j < m {
        if i < n && j < m && am[i] == bm[j] {
            close(&mut open, i, j, &mut hunks);
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j == m || (i < n && run[(i + 1) * (m + 1) + j] >= run[i * (m + 1) + j + 1]) {
            i += 1;
        } else {
            j += 1;
        }
    }
    close(&mut open, i, j, &mut hunks);
    hunks
}

/// A text's lines, as the editor holds them (`\n` between).
pub fn lines(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

/// The lines of `new` that `old` didn't have (changed or added), by index.
pub fn changed_lines(old: &str, new: &str) -> Vec<usize> {
    line_hunks(&lines(old), &lines(new))
        .into_iter()
        .flat_map(|h| h.b)
        .collect()
}

/// Where line `line` of `old` is in `new`, moved by the lines added or
/// removed above it (DOC-053). A line that changed stays at its place in
/// what replaced it; one that went, where it was.
pub fn moved_line(old: &str, new: &str, line: usize) -> usize {
    let mut shift = 0isize;
    for h in line_hunks(&lines(old), &lines(new)) {
        if h.a.end <= line {
            shift += h.b.len() as isize - h.a.len() as isize;
        } else if h.a.start <= line {
            return h.b.start + (line - h.a.start).min(h.b.len().saturating_sub(1));
        } else {
            break;
        }
    }
    (line as isize + shift).max(0) as usize
}

/// A three-way merge's text, and whether both sides changed the same lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    pub text: String,
    pub conflict: bool,
}

/// DOC-054: `ours` (the editor's) and `theirs` (the file's), both changed
/// from `base`, merged by lines. Lines only one side changed take that
/// side; where both changed the same lines differently, ours are kept.
pub fn merge3(base: &str, ours: &str, theirs: &str) -> Merged {
    let (b, o, t) = (lines(base), lines(ours), lines(theirs));
    let (ho, ht) = (line_hunks(&b, &o), line_hunks(&b, &t));
    let mut out: Vec<&str> = Vec::new();
    let mut conflict = false;
    let (mut io, mut it) = (0, 0);
    // How far each side's lines have moved from the base's so far.
    let (mut shift_o, mut shift_t) = (0isize, 0isize);
    let mut at = 0;
    while io < ho.len() || it < ht.len() {
        // The cluster starts with the earlier hunk (an insertion first on a
        // tie), then takes every hunk of either side that overlaps it.
        let take_ours = match (ho.get(io), ht.get(it)) {
            (Some(x), Some(y)) => (x.a.start, !x.a.is_empty()) <= (y.a.start, !y.a.is_empty()),
            (Some(_), None) => true,
            _ => false,
        };
        let first = if take_ours { &ho[io] } else { &ht[it] };
        let (start, mut end) = (first.a.start, first.a.end);
        let mut inserts_at_end = first.a.is_empty();
        let (o0, t0) = (io, it);
        loop {
            let mut grew = false;
            for (hunks, i) in [(&ho, &mut io), (&ht, &mut it)] {
                while let Some(h) = hunks.get(*i) {
                    let joins = h.a.start < end || (h.a.start == end && h.a.is_empty() && inserts_at_end);
                    if !joins {
                        break;
                    }
                    if h.a.end > end {
                        end = h.a.end;
                        inserts_at_end = false;
                    }
                    inserts_at_end |= h.a.is_empty() && h.a.end == end;
                    *i += 1;
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        out.extend_from_slice(&b[at..start]);
        // Where a side's lines for the cluster are, its hunks in it counted.
        let side = |hunks: &[Hunk], shift: &mut isize| {
            let s = (start as isize + *shift) as usize;
            for h in hunks {
                *shift += h.b.len() as isize - h.a.len() as isize;
            }
            s..(end as isize + *shift) as usize
        };
        let mine = (io > o0).then(|| &o[side(&ho[o0..io], &mut shift_o)]);
        let theirs = (it > t0).then(|| &t[side(&ht[t0..it], &mut shift_t)]);
        match (mine, theirs) {
            (Some(mine), Some(theirs)) => {
                conflict |= mine != theirs;
                out.extend_from_slice(mine);
            }
            (Some(one), None) | (None, Some(one)) => out.extend_from_slice(one),
            (None, None) => {}
        }
        at = end;
    }
    out.extend_from_slice(&b[at..]);
    Merged {
        text: out.join("\n"),
        conflict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunks(a: &str, b: &str) -> Vec<(Range<usize>, Range<usize>)> {
        line_hunks(&lines(a), &lines(b))
            .into_iter()
            .map(|h| (h.a, h.b))
            .collect()
    }

    #[test]
    fn finds_the_lines_that_changed() {
        assert_eq!(hunks("a\nb\nc", "a\nb\nc"), vec![]);
        assert_eq!(hunks("a\nb\nc", "a\nB\nc"), vec![(1..2, 1..2)]);
        assert_eq!(hunks("a\nc", "a\nb\nc"), vec![(1..1, 1..2)]);
        assert_eq!(hunks("a\nb\nc", "a\nc"), vec![(1..2, 1..1)]);
        assert_eq!(
            hunks("a\nb\nc\nd\ne", "a\nX\nc\nd\nY\ne"),
            vec![(1..2, 1..2), (4..4, 4..5)]
        );
        assert_eq!(hunks("", "x"), vec![(0..1, 0..1)]);
    }

    #[test]
    fn doc_053_glows_what_changed_and_keeps_the_carets_line() {
        assert_eq!(changed_lines("a\nb\nc", "a\nB\nc\nd"), vec![1, 3]);
        // Two lines added above: the caret's line moves down by two.
        assert_eq!(moved_line("a\nb\nc", "x\ny\na\nb\nc", 2), 4);
        // One removed above.
        assert_eq!(moved_line("a\nb\nc", "b\nc", 2), 1);
        // Below it, nothing moves.
        assert_eq!(moved_line("a\nb\nc", "a\nb\nc\nd", 1), 1);
        // Its own line changed: it stays there.
        assert_eq!(moved_line("a\nb\nc", "a\nB\nc", 1), 1);
        // A line inserted right at it pushes it down.
        assert_eq!(moved_line("a\nb\nc", "a\nnew\nb\nc", 1), 2);
    }

    fn merge(base: &str, ours: &str, theirs: &str) -> (String, bool) {
        let m = merge3(base, ours, theirs);
        (m.text, m.conflict)
    }

    #[test]
    fn doc_054_takes_each_sides_own_changes() {
        let base = "# Plan\n\none\ntwo\nthree";
        // Ours changed line 3, theirs line 5: both kept.
        assert_eq!(
            merge(base, "# Plan\n\nONE\ntwo\nthree", "# Plan\n\none\ntwo\nTHREE"),
            ("# Plan\n\nONE\ntwo\nTHREE".into(), false)
        );
        // Next-door lines don't clash.
        assert_eq!(
            merge(base, "# Plan\n\nONE\ntwo\nthree", "# Plan\n\none\nTWO\nthree"),
            ("# Plan\n\nONE\nTWO\nthree".into(), false)
        );
        // Lines added on each side, apart.
        assert_eq!(
            merge(
                base,
                "# Plan\nintro\n\none\ntwo\nthree",
                "# Plan\n\none\ntwo\nthree\nfour"
            ),
            ("# Plan\nintro\n\none\ntwo\nthree\nfour".into(), false)
        );
        // Only theirs changed.
        assert_eq!(merge(base, base, "x"), ("x".into(), false));
        // Only ours.
        assert_eq!(merge(base, "x", base), ("x".into(), false));
        // The same change on both sides isn't a clash.
        assert_eq!(
            merge(base, "# Plan\n\nONE\ntwo\nthree", "# Plan\n\nONE\ntwo\nthree"),
            ("# Plan\n\nONE\ntwo\nthree".into(), false)
        );
    }

    #[test]
    fn doc_054_keeps_the_editors_lines_where_both_changed_them() {
        let base = "a\nb\nc";
        assert_eq!(merge(base, "a\nmine\nc", "a\ntheirs\nc"), ("a\nmine\nc".into(), true));
        // Both added at the same place.
        assert_eq!(
            merge(base, "a\nb\nc\nmine", "a\nb\nc\ntheirs"),
            ("a\nb\nc\nmine".into(), true)
        );
        // A clash in one place doesn't stop a clean change elsewhere.
        assert_eq!(
            merge("a\nb\nc\nd\ne", "a\nmine\nc\nd\ne", "a\ntheirs\nc\nd\nE"),
            ("a\nmine\nc\nd\nE".into(), true)
        );
        // Ours removed a line theirs changed: ours, with the clash said.
        assert_eq!(merge(base, "a\nc", "a\nB\nc"), ("a\nc".into(), true));
    }
}
