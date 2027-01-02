//! Where a table's cells end: at the upright lines a page draws, and at the gaps that stand at one
//! edge row after row.

use std::collections::{HashMap, HashSet};

use super::interp::{Pt, Shown};

/// How thick a filled bar can be and still be a line, in points.
const MAX_THICKNESS: f64 = 2.0;
/// How far a line can lean and still stand upright, in points.
const MAX_LEAN: f64 = 0.5;
/// The shortest line kept, in points: no text that is read is lower.
const MIN_HEIGHT: f64 = 3.0;
/// The most lines kept for a page. A drawing can have any number; a page of tables has far fewer.
const MAX_RULES: usize = 20_000;

/// An upright line: where it stands, and its bottom and top, in page space.
#[derive(Clone, Copy, Debug)]
struct Rule {
    x: f64,
    bottom: f64,
    top: f64,
}

/// The upright lines drawn so far.
#[derive(Clone, Debug, Default)]
pub(super) struct Rules(Vec<Rule>);

/// Each subpath of `points`: a rectangle's four corners, or the points from one `m` to the next.
fn subpaths(points: &[Pt]) -> impl Iterator<Item = &[Pt]> {
    let mut rest = points;
    std::iter::from_fn(move || {
        let first = rest.first()?;
        let len = if first.0 == b'r' { 4.min(rest.len()) } else { 1 + rest.iter().skip(1).take_while(|p| p.0 != b'm' && p.0 != b'r').count() };
        let (this, after) = rest.split_at(len);
        rest = after;
        Some(this)
    })
}

impl Rules {
    fn add(&mut self, x: f64, a: f64, b: f64) {
        if self.0.len() < MAX_RULES && (a - b).abs() >= MIN_HEIGHT && x.is_finite() {
            self.0.push(Rule { x, bottom: a.min(b), top: a.max(b) });
        }
    }

    /// The lines of a path that the operator `paint` ends.
    pub(super) fn painted(&mut self, paint: &[u8], points: &[Pt]) {
        if matches!(paint, b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*") {
            self.filled(points);
        }
        if matches!(paint, b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*") {
            self.stroked(points);
        }
    }

    /// The thin upright bars of a filled path.
    fn filled(&mut self, points: &[Pt]) {
        for path in subpaths(points).filter(|path| path.len() >= 3) {
            let over = |pick: fn(&Pt) -> f64| path.iter().map(pick).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let ((left, right), (bottom, top)) = (over(|p| p.1), over(|p| p.2));
            if right - left <= MAX_THICKNESS {
                self.add(left.midpoint(right), bottom, top);
            }
        }
    }

    /// The upright straight sides of a stroked path.
    fn stroked(&mut self, points: &[Pt]) {
        for path in subpaths(points) {
            // A rectangle closes itself.
            let closing = path.last().filter(|p| p.0 == b'r').into_iter().chain(path.first());
            let sides = path.iter().zip(path.iter().skip(1)).chain(closing.clone().zip(closing.skip(1)));
            for (a, b) in sides.filter(|(_, b)| matches!(b.0, b'l' | b'r')) {
                if (a.1 - b.1).abs() <= MAX_LEAN {
                    self.add(a.1.midpoint(b.1), a.2, b.2);
                }
            }
        }
    }

    /// In order from left to right, for [`Self::between`].
    pub(super) fn sorted(mut self) -> Self {
        self.0.sort_by(|a, b| a.x.total_cmp(&b.x));
        self
    }

    /// Where the first of these lines ([`Self::sorted`]) stands that is between the boxes `left` and
    /// `right` and as high as both, give or take the room above and below their letters.
    pub(super) fn between(&self, left: &[f64; 4], right: &[f64; 4]) -> Option<f64> {
        // A box ends at its last letter's advance, which can reach a little over the line.
        let slack = 0.1 * (left[3] - left[1]).min(right[3] - right[1]);
        let (from, to) = (left[2] - slack, right[0] + slack);
        let start = self.0.partition_point(|rule| rule.x < from);
        let high = |rule: &Rule, text: &[f64; 4]| {
            let room = 0.25 * (text[3] - text[1]);
            rule.bottom <= text[1] + room && rule.top >= text[3] - room
        };
        self.0.iter().skip(start).take_while(|rule| rule.x <= to).find(|rule| high(rule, left) && high(rule, right)).map(|rule| rule.x)
    }
}

/// The narrowest gap between two columns, in line heights, on most of their rows. A word space is
/// about a third of this.
const MIN_COLUMN_GAP: f64 = 0.7;
/// The narrowest on any of them: a long amount leaves less room before it.
const MIN_CELL_GAP: f64 = 0.35;
/// The place in [`Gap::edges`] of where the amount after a gap ends.
const AMOUNTS_END: usize = 2;
/// The rows a gap has to stand on to be a column's.
const MIN_COLUMN_ROWS: usize = 3;

/// The text of a row up to a gap: where it starts and ends along the row, and its first run.
#[derive(Default)]
struct Cell {
    text: String,
    start: f64,
    end: f64,
    first: usize,
}

/// A gap between two cells that may be a column's.
struct Gap {
    /// The run after it.
    before: usize,
    /// The edges that tell a column: where the text before the gap ends and the text after it
    /// starts, and where an amount on either side ends or starts that isn't at the gap.
    edges: [Option<i64>; 4],
    /// Where the text after it ends, when that is no amount: a heading ends where the amounts under it do.
    heads: Option<i64>,
    /// Where the text before it starts.
    from: i64,
    row: i64,
    wide: bool,
}

/// Which of `shown` start a column of a table that draws no lines: the gap before them is at one
/// edge on several rows, or is before amounts that end at one. A list item's text stays with its
/// number or bullet.
pub(super) fn column_starts(shown: &[Shown]) -> HashSet<usize> {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-3;
    let mut gaps: Vec<Gap> = Vec::new();
    let mut edges = CellEdges::default();
    // The cells of the row so far, and the row's direction and offset across.
    let mut cells: Vec<Cell> = Vec::new();
    let mut line: Option<((f64, f64), f64, f64)> = None;
    for (i, s) in shown.iter().enumerate().filter(|(_, s)| !s.text.trim().is_empty() && s.state.render_mode != 3) {
        let height = s.frame[3] - s.frame[1];
        let (dir, mut start, mut end, across) = s.span();
        // Spaces at either end are part of the gap, however the file moves over them. One is a
        // word's.
        if near(dir.0, 1.0)
            && let (Some(first), Some(last)) = (s.ink.first(), s.ink.last())
        {
            if s.text.starts_with("  ") {
                start = first[0].max(start);
            }
            if s.text.ends_with("  ") {
                end = last[2].min(end);
            }
        }
        let gap = line
            .filter(|(was, offset, _)| near(was.0, dir.0) && near(was.1, dir.1) && (offset - across).abs() < height * 0.1)
            .and_then(|_| cells.last())
            .map(|cell| start - cell.end)
            .filter(|gap| *gap > -height);
        if gap.is_none() {
            row_gaps(&cells, line, &mut gaps, &mut edges);
            cells.clear();
        }
        match (gap, cells.last_mut()) {
            (Some(gap), Some(cell)) if gap < height * MIN_CELL_GAP => {
                if gap > height * 0.15 && !cell.text.ends_with(' ') && !s.text.starts_with(' ') {
                    cell.text.push(' ');
                }
                cell.text.push_str(&s.text);
                cell.end = end;
            }
            _ => cells.push(Cell { text: s.text.clone(), start, end, first: i }),
        }
        line = Some((dir, across, height));
    }
    row_gaps(&cells, line, &mut gaps, &mut edges);

    // The rows each edge is on, and how many of them have a wide gap there. Its neighbours are
    // counted in: 100.1 and 100.15 are one edge.
    let mut rows: HashMap<(usize, i64), HashMap<i64, bool>> = HashMap::new();
    for gap in &gaps {
        for (kind, edge) in gap.edges.iter().enumerate().filter_map(|(kind, edge)| edge.map(|edge| (kind, edge))) {
            for near in [edge.saturating_sub(1), edge, edge.saturating_add(1)] {
                *rows.entry((kind, near)).or_default().entry(gap.row).or_default() |= gap.wide;
            }
        }
    }
    let stands = |gap: &Gap| {
        let edges = gap.edges.iter().enumerate().map(|(kind, edge)| (kind, *edge)).chain([(AMOUNTS_END, gap.heads)]);
        edges.filter_map(|(kind, edge)| rows.get(&(kind, edge?))).any(|on| {
            let wide = on.values().filter(|wide| **wide).count();
            on.len() >= MIN_COLUMN_ROWS && wide.saturating_mul(2) > on.len()
        })
    };
    // One row is enough where both its cells keep to a heading: an amount that ends where one does,
    // after text that starts where one does.
    let under_headings = |gap: &Gap| {
        let amount = gap.edges.get(AMOUNTS_END).copied().flatten();
        gap.wide && amount.is_some_and(|end| edges.ends.elsewhere(end, gap.row) && edges.starts.elsewhere(gap.from, gap.row))
    };
    gaps.iter().filter(|gap| stands(gap) || under_headings(gap)).map(|gap| gap.before).collect()
}

/// Which of `shown` come after a gap that other text of the page stands in: a form draws the boxes
/// to tick in one go and the words beside them in another. What is either side of it is no line.
pub(super) fn past_other_text(shown: &[Shown]) -> HashSet<usize> {
    let visible = |s: &Shown| !s.text.trim().is_empty() && s.state.render_mode != 3;
    // Where each run starts and ends, by its offset across. Upright text only.
    let spans = shown.iter().enumerate().filter(|(_, s)| visible(s)).filter_map(|(i, s)| {
        let (dir, start, end, across) = s.span();
        let sane = (dir.0 - 1.0).abs() < 1e-3 && [start, end, across].iter().all(|v| v.is_finite());
        sane.then_some((i, start, end, across, s.frame[3] - s.frame[1]))
    });
    let spans: Vec<_> = spans.collect();
    // The words, which one run may draw with the boxes' room between them.
    let words = spans.iter().filter_map(|(i, _, _, across, _)| Some((*across, shown.get(*i)?)));
    let mut rows: Vec<(f64, f64, f64)> = words.flat_map(|(across, s)| s.ink.iter().map(move |ink| (across, ink[0], ink[2]))).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let after = spans.iter().zip(spans.iter().skip(1)).filter(|(was, now)| {
        let (height, from, to) = (now.4, was.2, now.1);
        let near = height * 0.1;
        if to - from < height * MIN_COLUMN_GAP || (was.3 - now.3).abs() >= near {
            return false;
        }
        let low = rows.partition_point(|row| row.0 < now.3 - near);
        rows.iter().skip(low).take_while(|row| row.0 <= now.3 + near).take(512).any(|(_, start, end)| {
            let middle = (start + end) / 2.0;
            from < middle && middle < to && end - start > height * 0.2
        })
    });
    after.map(|(_, now)| now.0).collect()
}

/// Which of `shown` come after the one wide gap of a justified line, whose few words were moved to
/// both margins: the line before it runs from the same edge to the same edge without a gap.
pub(super) fn spread_to_the_margin(shown: &[Shown]) -> HashSet<usize> {
    /// A row of text: its offset across, where its first letter starts and its last one ends, and
    /// the run after its one wide gap, if it has any.
    struct Row {
        across: f64,
        from: f64,
        to: f64,
        height: f64,
        gaps: usize,
        after: usize,
    }
    let mut rows: Vec<Row> = Vec::new();
    for (i, s) in shown.iter().enumerate().filter(|(_, s)| !s.text.trim().is_empty() && s.state.render_mode != 3) {
        let (dir, _, _, across) = s.span();
        let (Some(first), Some(last)) = (s.ink.first(), s.ink.last()) else { continue };
        let height = s.frame[3] - s.frame[1];
        let sane = (dir.0 - 1.0).abs() < 1e-3 && [first[0], last[2], across, height].iter().all(|v| v.is_finite());
        match rows.last_mut().filter(|row| sane && (row.across - across).abs() < height * 0.1 && first[0] > row.to - height) {
            Some(row) => {
                if first[0] - row.to > height {
                    row.gaps += 1;
                    row.after = i;
                }
                row.to = last[2];
            }
            None => rows.push(Row { across, from: first[0], to: last[2], height, gaps: 0, after: i }),
        }
    }
    let spread = rows.iter().zip(rows.iter().skip(1)).filter(|(above, row)| {
        let (height, step) = (row.height, above.across - row.across);
        let full = above.gaps == 0 && above.to - above.from > height * 12.0;
        let same = (above.from - row.from).abs() < height * 0.1 && (above.to - row.to).abs() < height * 0.25;
        row.gaps == 1 && full && same && step > 0.0 && step < height * 2.0 && (above.height - height).abs() < height * 0.1
    });
    spread.map(|(_, row)| row.after).collect()
}

/// The rows something is at, by quarter point along them: the first and the last one.
#[derive(Default)]
struct Edges(HashMap<i64, (i64, i64)>);

impl Edges {
    fn add(&mut self, edge: i64, row: i64) {
        let rows = self.0.entry(edge).or_insert((row, row));
        *rows = (rows.0.min(row), rows.1.max(row));
    }

    /// Whether a row other than `row` has something at `edge`, give or take a quarter point.
    fn elsewhere(&self, edge: i64, row: i64) -> bool {
        [edge.saturating_sub(1), edge, edge.saturating_add(1)].iter().filter_map(|near| self.0.get(near)).any(|rows| *rows != (row, row))
    }
}

/// Where the cells of the page start and end.
#[derive(Default)]
struct CellEdges {
    starts: Edges,
    ends: Edges,
}

/// Adds the gaps between the `cells` of one row, whose offset across and height `line` has, and
/// where its cells start and end.
fn row_gaps(cells: &[Cell], line: Option<((f64, f64), f64, f64)>, gaps: &mut Vec<Gap>, edges: &mut CellEdges) {
    let Some((_, across, height)) = line else { return };
    // Quarter points: a producer rounds its positions, and a column's edge is the same on each row.
    let edge = |v: f64| (v * 4.0).round() as i64;
    for cell in cells {
        edges.starts.add(edge(cell.start), edge(across));
        edges.ends.add(edge(cell.end), edge(across));
    }
    let amount = |cell: &Cell| super::rewrite::is_amount(&cell.text);
    for (at, (left, right)) in cells.iter().zip(cells.iter().skip(1)).enumerate() {
        let marker = left.text.trim();
        // What a bracket opens goes on after it.
        if marker.ends_with(['(', '[']) {
            continue;
        }
        if at == 0 && super::regions::opens_with_marker(marker) && !marker.contains(char::is_whitespace) {
            continue;
        }
        gaps.push(Gap {
            before: right.first,
            edges: [Some(edge(left.end)), Some(edge(right.start)), amount(right).then(|| edge(right.end)), amount(left).then(|| edge(left.start))],
            heads: (!amount(right)).then(|| edge(right.end)),
            from: edge(left.start),
            row: edge(across),
            // Two numbers side by side are two columns with less between them, too.
            wide: right.start - left.end >= height * MIN_COLUMN_GAP || (amount(left) && amount(right)),
        });
    }
}
