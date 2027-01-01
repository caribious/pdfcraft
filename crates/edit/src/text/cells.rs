//! Text that grew in a table's cell: how much room the cell has, and how the text is set to fit.
//!
//! A row of text grows from the edge it is set from. What stands beside it on the page doesn't
//! move, so a longer description ran over the amount next to it. It is set narrower first, which
//! shows least, then smaller, down to the size that can still be read, and last narrower again.

use super::blocks::{BlockStyle, TextBlock};
use super::lines::page_dict;
use super::rewrite::right_anchored_row;
use super::{Document, TextLine, group_blocks, is_centred};

/// The narrowest text is set, of its full width.
const MIN_SCALE: f64 = 0.85;
/// The smallest it is set after that, in points: print as small as a receipt's.
const MIN_SIZE: f64 = 5.0;
/// The narrowest it is set when it is at its smallest and still too long.
const TIGHTEST: f64 = 0.55;
/// The room left before the next text, in line heights, when the page leaves more: more than the
/// narrowest gap that still parts two columns (`rules::MIN_COLUMN_GAP`).
const GAP: f64 = 0.75;
/// The room that keeps two texts apart, in sizes, where no column or line does: nearer than one and
/// a half they are one row of words, and the next edit would take both.
const APART: f64 = 1.55;
/// The room left before a drawn line, in points, when the page leaves more.
const RULE_GAP: f64 = 2.0;

/// How much of its width a row alone on its line is brought down to rather than going on in a second
/// row, over the text right under it. Longer text goes on.
const MIN_ROW: f64 = 0.72;

/// One row of text with other text beside it, on the side it grows to.
pub(super) struct Cell {
    /// How wide the text can be.
    room: f64,
    /// How wide it is now.
    width: f64,
    /// Its horizontal scale, 1 for none.
    scale: f64,
    /// Its size in points as it looks, when it has one size.
    size: Option<f64>,
    /// Nothing stands beside it: what it runs over is under it.
    alone: bool,
}

impl Cell {
    /// The cell of paragraph `block`, when only its text is changed and something stands beside it.
    /// A width, size or place that is asked for is kept as asked.
    pub(super) fn of(doc: &Document, page: usize, lines: &[TextLine], block: usize, text: Option<&str>, style: &BlockStyle) -> Option<Self> {
        let text = text?;
        let asked = style.width.is_some()
            || style.offset.is_some()
            || style.align.is_some()
            || style.size.is_some()
            || style.scale.is_some()
            || style.ranges.iter().any(|range| range.size.is_some() || range.scale.is_some());
        if asked || text.trim_end().contains(['\n', '\r']) || crate::bidi::rtl_base(text) {
            return None;
        }
        let blocks = group_blocks(lines);
        let b = blocks.get(block)?;
        let first = b.lines.first().and_then(|i| lines.get(*i))?;
        if b.rows.len() != 1 || b.invisible || !first.upright() || text == b.editor_text {
            return None;
        }
        let crop = page_dict(doc, page).ok()?.crop(doc);
        if is_centred(b, lines, (crop[0] + crop[2]) / 2.0, first.size) {
            return None;
        }
        let leftwards = right_anchored_row(b, lines, crop[2] - 36.0, crop[0] + 36.0);
        let width = b.rect[2] - b.rect[0];
        let members = || b.lines.iter().filter_map(|i| lines.get(*i));
        let one_size = members().all(|line| (line.shown_size() - first.shown_size()).abs() < 0.01);
        let limits = first.row_limits(crop);
        // A cell that cuts off what runs out of it, with no room for a second row.
        let height = b.rect[3] - b.rect[1];
        let cut = first.clip.filter(|clip| clip[1] > b.rect[1] - 0.8 * height);
        let cut = cut.map(|clip| if leftwards { b.rect[0] - clip[0] } else { clip[2] - b.rect[2] }).map(|room| room.max(0.0));
        let beside = match (beside(b, lines, leftwards), cut) {
            (Some(text), Some(cut)) => Some(text.min(cut)),
            (text, cut) => text.or(cut),
        };
        let room = match beside {
            Some(room) => width + room,
            // Up to the page's margin, where it would go on in a second row.
            None if !leftwards && closely_over(b, lines) => width.max(limits[1] - b.rect[0]),
            None => return None,
        };
        Some(Self { room, width, scale: first.origin.state.scale, size: one_size.then(|| first.shown_size()), alone: beside.is_none() })
    }

    /// `style` with the text set tighter, when at `width` it runs over what is beside it.
    pub(super) fn tightened(&self, width: f64, style: &BlockStyle) -> Option<BlockStyle> {
        let usable = self.room.is_finite() && width.is_finite() && self.scale.is_finite() && self.room > 0.0 && self.scale > 0.0;
        // Text that is no wider than it was takes no room it didn't have.
        if !usable || width <= self.room + 0.5 || width <= self.width + 0.5 {
            return None;
        }
        if self.alone && self.room < width * MIN_ROW {
            return None;
        }
        // Text already set narrower than the limit stays as narrow.
        let scale = (self.scale * self.room / width).max(MIN_SCALE.min(self.scale));
        let left = (self.room / width) * self.scale / scale;
        let least = self.size.map_or(1.0, |size| (MIN_SIZE / size).min(1.0));
        let size = self.size.filter(|_| left < 0.999).map(|size| size * left.max(least));
        // Narrower again, rather than over the amount beside it.
        let scale = if size.is_some() && left < least { (scale * left / least).max(TIGHTEST.min(scale)) } else { scale };
        Some(BlockStyle { scale: Some(scale * 100.0), size, ..style.clone() })
    }
}

/// Whether other text is so near under `b` that a second row would be written over it.
fn closely_over(b: &TextBlock, lines: &[TextLine]) -> bool {
    let height = b.rect[3] - b.rect[1];
    lines.iter().enumerate().any(|(i, line)| {
        let under = b.rect[1] - line.rect[3];
        let across = line.rect[2] > b.rect[0] && line.rect[0] < b.rect[2];
        !b.lines.contains(&i) && !line.text.trim().is_empty() && across && under > -0.5 * height && under < 0.8 * height
    })
}

/// The room beside `b` on its row, to the left or the right of it, that it can grow into and stay a
/// box of its own; `None` when nothing stands there.
fn beside(b: &TextBlock, lines: &[TextLine], leftwards: bool) -> Option<f64> {
    let height = b.rect[3] - b.rect[1];
    let own = |i: &usize| b.lines.contains(i);
    let level = |line: &TextLine| {
        let shared = line.rect[3].min(b.rect[3]) - line.rect[1].max(b.rect[1]);
        shared > 0.5 * height.min(line.rect[3] - line.rect[1])
    };
    // How far it is to each text on that side.
    let gap = |line: &TextLine| if leftwards { b.rect[0] - line.rect[2] } else { line.rect[0] - b.rect[2] };
    let near = lines
        .iter()
        .enumerate()
        .filter(|(i, line)| !own(i) && line.upright() && !line.text.trim().is_empty() && level(line) && gap(line) > -0.1 * height)
        .map(|(_, line)| (gap(line), line))
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    let (free, neighbour) = near;
    let room = free - (GAP * height).min(free);
    // A line drawn between the two is nearer than the text behind it.
    let later = if leftwards { b.lines.first().and_then(|i| lines.get(*i)) } else { Some(neighbour) };
    let to_rule = later
        .and_then(|line| line.rule)
        .map(|x| if leftwards { b.rect[0] - x } else { x - b.rect[2] })
        .filter(|d| *d >= 0.0 && *d <= free)
        .map(|d| d - RULE_GAP.min(d));
    if let Some(rule) = to_rule {
        return Some(rule.min(room));
    }
    let apart = APART * neighbour.size.max(b.size);
    let parted = later.is_some_and(|line| line.after_rule) || free < apart;
    Some(if parted { room } else { room.min(free - apart) })
}
