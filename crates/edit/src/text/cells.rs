//! Text that grew in a table's cell: how much room the cell has, and how the text is set to fit.
//!
//! A row of text grows from the edge it is set from. What stands beside it on the page doesn't
//! move, so a longer description ran over the amount next to it. It is set narrower first, which
//! shows least, then smaller, down to the size that can still be read, and last narrower again.

use std::collections::HashSet;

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
/// row, over the text right under it. Longer text goes on, in rows half as high.
const MIN_ROW: f64 = 0.5;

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

/// A box of several rows with text under it, which a row more would be written over.
pub(super) struct Rows {
    /// The boxes of the text that stays.
    stay: Vec<[f64; 4]>,
    /// What stays, to tell it from what is written.
    known: HashSet<(String, [i64; 4])>,
    /// How wide the rows can be, when that is more than they are.
    wide: Option<f64>,
    scale: f64,
    /// Its size in points as it looks, when it has one size.
    size: Option<f64>,
}

impl Rows {
    fn key(line: &TextLine) -> (String, [i64; 4]) {
        (line.text.clone(), line.rect.map(|v| (v * 10.0).round() as i64))
    }

    /// The rows of paragraph `block`, when only its text is changed.
    pub(super) fn of(doc: &Document, page: usize, lines: &[TextLine], block: usize, text: Option<&str>, style: &BlockStyle) -> Option<Self> {
        let blocks = group_blocks(lines);
        let b = blocks.get(block)?;
        let members = || b.lines.iter().filter_map(|i| lines.get(*i));
        let scale = members().next()?.origin.state.scale;
        let even = members().all(|line| line.upright() && (line.origin.state.scale - scale).abs() < 0.001);
        if asked(style)
            || style.line_spacing.is_some()
            || text.is_none_or(|text| text == b.editor_text)
            || b.rows.len() < 2
            || b.invisible
            || !even
            || scale <= MIN_SCALE
        {
            return None;
        }
        let size = members().next()?.shown_size();
        let size = members().all(|line| (line.shown_size() - size).abs() < 0.01).then_some(size);
        let crop = page_dict(doc, page).ok()?.crop(doc);
        let wide = if crate::bidi::rtl_base(&b.editor_text) { None } else { free_width(doc, page, b, lines, crop) };
        let stay = || lines.iter().enumerate().filter(|(i, line)| !b.lines.contains(i) && !line.struck_again).map(|(_, line)| line);
        let rows = Self { stay: stay().map(|line| line.rect).collect(), known: stay().map(Self::key).collect(), wide, scale, size };
        // Text that stood over other text already can't tell.
        (!members().any(|line| rows.over(line.rect))).then_some(rows)
    }

    /// Whether text in `rect` is written over what stays.
    fn over(&self, rect: [f64; 4]) -> bool {
        self.stay.iter().any(|other| {
            let across = rect[2].min(other[2]) - rect[0].max(other[0]);
            let shared = rect[3].min(other[3]) - rect[1].max(other[1]);
            across > 1.0 && shared > 0.3 * (rect[3] - rect[1]).min(other[3] - other[1])
        })
    }

    /// Whether what was written on `page` runs over what stays.
    pub(super) fn run_over(&self, doc: &Document, page: usize) -> bool {
        let written = super::text_lines(doc, page).unwrap_or_default();
        written.iter().any(|line| !line.struck_again && !self.known.contains(&Self::key(line)) && self.over(line.rect))
    }

    /// `style` set as wide as there is room, then narrower a step at a time, then smaller.
    pub(super) fn narrower<'a>(&'a self, style: &'a BlockStyle) -> impl Iterator<Item = BlockStyle> + 'a {
        let steps = [0.97, 0.94, 0.91, 0.88, MIN_SCALE].map(|share| (share, None));
        let smaller = [0.93, 0.86, 0.8].into_iter().filter_map(|share| self.size.map(|size| size * share)).filter(|size| *size >= MIN_SIZE);
        let wide = self.wide.map(|width| BlockStyle { width: Some(width), ..style.clone() });
        wide.into_iter().chain(steps.into_iter().chain(smaller.map(|size| (MIN_SCALE, Some(size)))).map(|(share, size)| BlockStyle {
            scale: Some((self.scale * share).max(MIN_SCALE) * 100.0),
            size,
            ..style.clone()
        }))
    }
}

/// The narrowest column, in sizes, whose rows are taken for running text: in a narrower one they
/// may as well be lines of their own.
const RUNNING: f64 = 18.0;

/// The draft of a paragraph of running text in which a row grew too long, with that row and the
/// ones after it joined, so they are broken anew as a word processor does; and the style to write
/// it in, justified when the paragraph is. `None` when there is nothing to break anew.
pub(super) fn run_on(
    doc: &Document,
    page: usize,
    lines: &[TextLine],
    block: usize,
    text: Option<&str>,
    style: &BlockStyle,
) -> Option<(String, BlockStyle)> {
    let draft = text?;
    let blocks = group_blocks(lines);
    let b = blocks.get(block)?;
    let (old, new): (Vec<&str>, Vec<&str>) = (b.editor_text.split('\n').collect(), draft.split('\n').collect());
    let wide = b.rect[2] - b.rect[0];
    let plain = !asked(style) && style.ranges.is_empty() && !b.invisible && !crate::bidi::rtl_base(draft);
    if !plain || old.len() != new.len() || old.len() != b.rows.len() || old.len() < 2 || wide < RUNNING * b.shown_size() {
        return None;
    }
    let first = b.lines.first().and_then(|i| lines.get(*i))?;
    let crop = page_dict(doc, page).ok()?.crop(doc);
    let upright = b.lines.iter().filter_map(|i| lines.get(*i)).all(TextLine::upright);
    if !upright || is_centred(b, lines, (crop[0] + crop[2]) / 2.0, first.size) {
        return None;
    }
    let rects: Vec<[f64; 4]> =
        b.rows.iter().map(|row| row.iter().filter_map(|i| lines.get(*i)).map(|line| line.rect).reduce(super::union)).collect::<Option<_>>()?;
    if rects.iter().skip(1).any(|rect| (rect[0] - b.rect[0]).abs() > 0.3 * b.shown_size()) {
        return None;
    }
    // Whether row `i` goes on in the next: the next one's first word had no room left on it.
    let goes_on = |i: usize| {
        let (Some(this), Some(next), Some(text)) = (rects.get(i), rects.get(i + 1), old.get(i + 1)) else { return false };
        let hard = b.rows.get(i + 1).and_then(|row| row.first()).and_then(|i| lines.get(*i)).is_some_and(|line| line.hard_break);
        let hyphen = old.get(i).is_some_and(|row| row.trim_end().ends_with('-'));
        !hard && !hyphen && !super::regions::opens_with_marker(text) && b.rect[2] - this[2] < first_word(*next, text) + 0.5 * b.shown_size()
    };
    let too_long = |i: usize| {
        let (Some(rect), Some(was), Some(is)) = (rects.get(i), old.get(i), new.get(i)) else { return false };
        let share = is.trim().chars().count() as f64 / was.trim().chars().count().max(1) as f64;
        was != is && share > 1.0 && (rect[2] - rect[0]) * share > wide
    };
    let mut joined = String::new();
    let (mut flowing, mut any) = (false, false);
    for (i, row) in new.iter().enumerate() {
        flowing |= too_long(i);
        joined.push_str(row);
        if i + 1 == new.len() {
            break;
        }
        if flowing && goes_on(i) {
            any = true;
            if !joined.ends_with(char::is_whitespace) {
                joined.push(' ');
            }
        } else {
            flowing = false;
            joined.push('\n');
        }
    }
    let full: Vec<f64> = (0..rects.len()).filter(|i| goes_on(*i)).filter_map(|i| rects.get(i)).map(|rect| rect[2]).collect();
    let even = full.len() >= 2 && full.iter().all(|right| (right - b.rect[2]).abs() < 0.5);
    let align = even.then_some(crate::added::Align::Justify);
    any.then(|| (joined, BlockStyle { align, ..style.clone() }))
}

/// How wide the first word of `text`, a row in `rect`, is.
fn first_word(rect: [f64; 4], text: &str) -> f64 {
    let word = text.split_whitespace().next().map_or(0, |word| word.chars().count());
    (rect[2] - rect[0]) * word as f64 / text.trim().chars().count().max(1) as f64
}

/// Whether a width, size or place is asked for, which is kept as asked.
fn asked(style: &BlockStyle) -> bool {
    style.width.is_some()
        || style.offset.is_some()
        || style.align.is_some()
        || style.size.is_some()
        || style.scale.is_some()
        || style.ranges.iter().any(|range| range.size.is_some() || range.scale.is_some())
}

impl Cell {
    /// The cell of paragraph `block`, when only its text is changed and something stands beside it.
    /// A width, size or place that is asked for is kept as asked.
    pub(super) fn of(doc: &Document, page: usize, lines: &[TextLine], block: usize, text: Option<&str>, style: &BlockStyle) -> Option<Self> {
        let text = text?;
        if asked(style) || text.trim_end().contains(['\n', '\r']) || crate::bidi::rtl_base(text) {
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
        // Text already set narrower than the limit stays as narrow.
        let share = (self.room / width).max(if self.alone { MIN_ROW } else { 0.0 });
        let scale = (self.scale * share).max(MIN_SCALE.min(self.scale));
        let left = share * self.scale / scale;
        let least = self.size.map_or(1.0, |size| (MIN_SIZE / size).min(1.0));
        let size = self.size.filter(|_| left < 0.999).map(|size| size * left.max(least));
        // Narrower again, rather than over the amount beside it.
        let scale = if size.is_some() && left < least { (scale * left / least).max(TIGHTEST.min(scale)) } else { scale };
        Some(BlockStyle { scale: Some(scale * 100.0), size, ..style.clone() })
    }
}

/// How wide the rows of `b` can be, when they are lines of their own, as an address has: each ends
/// though the next one's first word still fitted. Up to what stands beside them, a line drawn
/// there, or the page's margin. `None` for text that runs on from row to row, which keeps its width,
/// or a draft that doesn't keep them apart.
pub(crate) fn rows_room(
    doc: &Document,
    page: usize,
    b: &TextBlock,
    lines: &[TextLine],
    crop: [f64; 4],
    (text, style): (Option<&str>, &BlockStyle),
) -> Option<f64> {
    let first = b.lines.first().and_then(|i| lines.get(*i))?;
    let of = |row: &Vec<usize>| -> Vec<&TextLine> { row.iter().filter_map(|i| lines.get(*i)).collect() };
    let rows: Vec<([f64; 4], String)> = b
        .rows
        .iter()
        .filter_map(|row| {
            let rect = of(row).iter().map(|line| line.rect).reduce(super::union)?;
            Some((rect, of(row).iter().map(|line| line.text.as_str()).collect()))
        })
        .collect();
    let apart = text.is_some_and(|text| text.matches('\n').count() + 1 >= b.rows.len());
    let plain = apart && style.align.is_none_or(|align| align == crate::added::Align::Left) && style.width.is_none();
    let members = || b.lines.iter().filter_map(|i| lines.get(*i));
    if rows.len() < 2 || rows.len() != b.rows.len() || !plain || b.invisible || crate::bidi::rtl_base(&b.editor_text) {
        return None;
    }
    if members().any(|line| !line.upright() || line.soft_break) {
        return None;
    }
    let ended = rows.windows(2).filter(|pair| {
        let [(this, _), (next, text)] = pair else { return false };
        b.rect[2] - this[2] > first_word(*next, text) + 0.5 * b.shown_size()
    });
    // The row after the widest can't tell.
    if ended.count() < (rows.len() - 2).max(1) {
        return None;
    }
    free_width(doc, page, b, lines, crop)
}

/// How wide the rows of `b`, which start at one edge, can be at most; `None` when that is no more
/// than they are.
fn free_width(doc: &Document, page: usize, b: &TextBlock, lines: &[TextLine], crop: [f64; 4]) -> Option<f64> {
    let first = b.lines.first().and_then(|i| lines.get(*i))?;
    let mut right = first.row_limits(crop)[1];
    for row in &b.rows {
        let rect = row.iter().filter_map(|i| lines.get(*i)).map(|line| line.rect).reduce(super::union)?;
        if (rect[0] - b.rect[0]).abs() > 0.3 * b.shown_size() {
            return None;
        }
        let alone = TextBlock { rect, lines: row.clone(), rows: vec![row.clone()], ..b.clone() };
        if let Some(room) = beside(&alone, lines, false) {
            right = right.min(rect[2] + room);
        }
    }
    let (rules, panels) = crate::rules::rules_and_panels(doc, page).ok()?;
    for rule in rules {
        let upright = rule[3] - rule[1] > rule[2] - rule[0];
        if upright && rule[0] >= b.rect[2] && rule[1] < b.rect[3] && rule[3] > b.rect[1] {
            right = right.min(rule[0] - RULE_GAP);
        }
    }
    // White letters don't show past the panel they stand on.
    let light = b.color.iter().all(|c| *c > 0.6);
    for panel in panels.into_iter().filter(|_| light) {
        let middle = (b.rect[1] + b.rect[3]) / 2.0;
        if panel[0] <= b.rect[0] && panel[2] > (b.rect[0] + b.rect[2]) / 2.0 && panel[1] <= middle && middle <= panel[3] {
            right = right.min(panel[2] - (b.rect[0] - panel[0]).min(0.5 * b.shown_size()));
        }
    }
    Some(right - b.rect[0]).filter(|width| width.is_finite() && *width > b.rect[2] - b.rect[0])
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
