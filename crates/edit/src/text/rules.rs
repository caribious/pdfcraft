//! The upright lines a page draws: the sides of a table's cells, which part the words either side.

use super::interp::Pt;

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

    /// The thin upright bars of a filled path.
    pub(super) fn filled(&mut self, points: &[Pt]) {
        for path in subpaths(points).filter(|path| path.len() >= 3) {
            let over = |pick: fn(&Pt) -> f64| path.iter().map(pick).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
            let ((left, right), (bottom, top)) = (over(|p| p.1), over(|p| p.2));
            if right - left <= MAX_THICKNESS {
                self.add(left.midpoint(right), bottom, top);
            }
        }
    }

    /// The upright straight sides of a stroked path.
    pub(super) fn stroked(&mut self, points: &[Pt]) {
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

    /// Whether one of these lines ([`Self::sorted`]) stands between the boxes `left` and `right`
    /// and is as high as both, give or take the room above and below their letters.
    pub(super) fn between(&self, left: &[f64; 4], right: &[f64; 4]) -> bool {
        // A box ends at its last letter's advance, which can reach a little over the line.
        let slack = 0.1 * (left[3] - left[1]).min(right[3] - right[1]);
        let (from, to) = (left[2] - slack, right[0] + slack);
        let start = self.0.partition_point(|rule| rule.x < from);
        let high = |rule: &Rule, text: &[f64; 4]| {
            let room = 0.25 * (text[3] - text[1]);
            rule.bottom <= text[1] + room && rule.top >= text[3] - room
        };
        self.0.iter().skip(start).take_while(|rule| rule.x <= to).any(|rule| high(rule, left) && high(rule, right))
    }
}
