//! The room between the words of a source line, as the page draws it.
//!
//! Justified text and the gap after a list's number are moves between words, not wider letters: a
//! rewrite keeps them as room, and the letters their own width.

use super::styled::StyledChar;
use super::{BlockStyle, HashMap, TextBlock, TextLine};

/// Of a line's words: the width they are drawn at, and the room one space between them takes.
pub(super) struct Words {
    pub(super) drawn: f64,
    pub(super) count: usize,
    /// The room a space between words usually takes. `None` when the one gap has room of its own:
    /// then the line shows no space, and one is as wide as the font has it.
    pub(super) space: Option<f64>,
    /// The byte of each space with room of its own, and how much.
    own: Vec<(usize, f64)>,
}

impl Words {
    /// The words of `line`, when the page's boxes are theirs.
    pub(super) fn of(line: &TextLine) -> Option<Self> {
        let text = line.text.as_str();
        let words: Vec<(usize, &str)> = text
            .split(' ')
            .scan(0, |at, word| Some((std::mem::replace(at, *at + word.len() + 1), word)))
            .filter(|(_, word)| !word.is_empty())
            .collect();
        // A word that changes font on the way is drawn in parts that touch.
        let size = line.shown_size();
        let mut ink: Vec<[f64; 4]> = Vec::with_capacity(words.len());
        for part in &line.ink {
            match ink.last_mut() {
                Some(word) if (part[0] - word[2]).abs() < size * 0.08 => word[2] = word[2].max(part[2]),
                _ => ink.push(*part),
            }
        }
        let readable = line.upright() && line.origin.state.render_mode != 3 && !line.actual_text && !line.visual_order;
        if !readable
            || words.is_empty()
            || words.len() != ink.len()
            || text.chars().any(|c| crate::bidi::is_rtl(c) || (c.is_whitespace() && c != ' '))
        {
            return None;
        }
        if let [ink] = ink.as_slice() {
            // The room after a word by itself is that before the next line (`between`).
            return Some(Self { drawn: ink[2] - ink[0], count: 1, space: None, own: Vec::new() });
        }
        // The byte of the last space before a word, how many there are, and the room they take.
        let mut gaps = Vec::new();
        for (pair, ink) in words.windows(2).zip(ink.windows(2)) {
            let ([(at, word), (next, _)], [a, b]) = (pair, ink) else { return None };
            let spaces = next.checked_sub(at + word.len()).filter(|n| *n > 0)?;
            let room = b[0] - a[2];
            if !room.is_finite() || room < 0.0 {
                return None;
            }
            gaps.push((next - 1, spaces, room));
        }
        let mut usual: Vec<f64> = gaps.iter().map(|(_, n, room)| room / *n as f64).collect();
        usual.sort_by(f64::total_cmp);
        // Of two gaps the narrow one is the space; a lone gap after a list's number is no space at all.
        let space = *usual.get((usual.len() - 1) / 2)?;
        let marker = super::grouping::opens_with_marker(text.trim_start());
        // One gap has no other to compare with: no font's space is this wide.
        let lone = gaps.len() == 1;
        let own: Vec<_> = gaps
            .iter()
            .enumerate()
            .filter(|(i, (_, n, room))| {
                (room / *n as f64 - space).abs() > size * 0.2
                    || (lone && room / *n as f64 > size)
                    || (marker && *i == 0 && (*room > size * 0.4 || room - space > size * 0.08))
            })
            .map(|(_, (at, n, room))| (*at, room - (*n as f64 - 1.0) * space))
            .take(64)
            .collect();
        let space = (!lone || own.is_empty()).then_some(space);
        Some(Self { drawn: ink.iter().map(|r| r[2] - r[0]).sum(), count: words.len(), space, own })
    }
}

/// Whether a gap of `line` is more than a space: the one after a list's number, or one between cells.
pub(crate) fn has_own_gap(line: &TextLine) -> bool {
    Words::of(line).is_some_and(|words| !words.own.is_empty())
}

/// Whether the page moves the words or letters of `line` from where `m`'s widths put them: justified
/// text, or kerning. Its own place for each is what the styled layout measures.
pub(crate) fn set_apart(doc: &super::Document, fonts: &super::Dict, m: &super::Metrics, line: &TextLine) -> bool {
    let Some(words) = Words::of(line) else { return false };
    let state = &line.origin.state;
    let Some(size) = state.font.as_ref().map(|(_, size)| *size) else { return false };
    let text = line.text.trim();
    let width = super::source_width(m, text, size, super::source_space(doc, fonts, m), state.char_spacing, state.word_spacing);
    let (Some(first), Some(last)) = (line.ink.first(), line.ink.last()) else { return false };
    let moved = (last[2] - first[0]) - (width - state.char_spacing) * state.scale * line.origin.k;
    words.count > 1 && super::source_encodes(m, text) && moved.is_finite() && moved.abs() > line.shown_size() * 0.05
}

/// Where the text of a list item starts, right of its number or bullet.
pub(super) fn hanging_left(block: &TextBlock, lines: &[TextLine]) -> Option<f64> {
    let row = block.rows.first()?;
    let first = lines.get(*row.first()?).filter(|line| super::grouping::opens_with_marker(line.text.trim_start()))?;
    let second = block.rows.get(1).and_then(|row| super::grouping::row_rect(row, lines)).map(|rect| rect[0]);
    let text = || first.ink.get(1).or_else(|| lines.get(*row.get(1)?)?.ink.first()).map(|ink| ink[0]);
    second.or_else(text).filter(|left| *left >= block.rect[0])
}

/// The room between two lines of one row, unless it is the space one of them ends or starts with.
fn between(line: &TextLine, next: &TextLine) -> Option<f64> {
    let readable = [line, next].iter().all(|line| line.upright() && line.origin.state.render_mode != 3 && !line.visual_order);
    let room = next.ink.first()?[0] - line.ink.last()?[2];
    let size = line.shown_size().max(next.shown_size());
    let spaced = line.text.ends_with(' ') || next.text.starts_with(' ');
    let own = room > size * 0.5 || (room > size * 0.05 && !(spaced && (next.rect[0] - line.rect[2]).abs() < size * 0.005));
    (readable && room.is_finite() && own && !line.text.chars().chain(next.text.chars()).any(crate::bidi::is_rtl)).then_some(room)
}

/// Where a space with room of its own is.
enum Place {
    /// At a byte of its line.
    At(usize),
    /// Before another line of the row.
    Before(usize),
}

impl OwnGap {
    /// Whether it is between words of one line, whose letters were measured with it.
    pub(super) fn inside(&self) -> bool {
        matches!(self.at, Place::At(_))
    }
}

/// A space with room of its own: the line it is in, where, and the room.
pub(super) struct OwnGap {
    pub(super) line: usize,
    at: Place,
    pub(super) room: f64,
}

/// The spaces of `used` lines with room of their own, unless the whole text is set otherwise.
pub(super) fn own_gaps(lines: &[TextLine], rows: &[Vec<usize>], used: impl Iterator<Item = usize>, style: &BlockStyle) -> Vec<OwnGap> {
    if style.size.is_some() || style.resource.is_some() || style.family.is_some() {
        return Vec::new();
    }
    let mut used: Vec<usize> = used.collect();
    used.sort_unstable();
    used.dedup();
    let inside = used
        .into_iter()
        .filter_map(|line| Some((line, Words::of(lines.get(line)?)?)))
        .flat_map(|(line, words)| words.own.into_iter().map(move |(at, room)| OwnGap { line, at: Place::At(at), room }));
    let parted = rows.iter().flat_map(|row| row.windows(2)).filter_map(|pair| {
        let room = between(lines.get(pair[0])?, lines.get(pair[1])?)?;
        Some(OwnGap { line: pair[0], at: Place::Before(pair[1]), room })
    });
    inside.chain(parted).collect()
}

/// Where each character of `source` is in `now`, when the edit left it alone.
pub(super) fn places_of(source: &str, now: &[char]) -> Vec<Option<usize>> {
    let source: Vec<char> = source.chars().collect();
    let same = source.iter().zip(now).take_while(|(a, b)| a == b).count();
    let (rest, now_rest) = (source.get(same..).unwrap_or_default(), now.get(same..).unwrap_or_default());
    let same_end = rest.iter().rev().zip(now_rest.iter().rev()).take_while(|(a, b)| a == b).count();
    let (old, new) = (rest.get(..rest.len() - same_end).unwrap_or_default(), now_rest.get(..now_rest.len() - same_end).unwrap_or_default());
    let mut out: Vec<Option<usize>> = (0..same).map(Some).collect();
    out.extend(kept_between(old, new).into_iter().map(|place| place.map(|at| same + at)));
    out.extend((now.len() - same_end..now.len()).map(Some));
    out
}

/// The longest run of characters `old` and `new` have in common, in order: where each of `old` is in
/// `new`. Texts too long to compare have none.
fn kept_between(old: &[char], new: &[char]) -> Vec<Option<usize>> {
    const MOST: usize = 1 << 20;
    let mut out = vec![None; old.len()];
    if old.is_empty() || new.is_empty() || old.len().saturating_mul(new.len()) > MOST {
        return out;
    }
    // How many characters are in common from `old[i]` and `new[j]` on.
    let width = new.len() + 1;
    let mut common = vec![0_u32; (old.len() + 1) * width];
    let get = |common: &[u32], i: usize, j: usize| common.get(i * width + j).copied().unwrap_or(0);
    for (i, a) in old.iter().enumerate().rev() {
        for (j, b) in new.iter().enumerate().rev() {
            let best = if a == b { get(&common, i + 1, j + 1) + 1 } else { get(&common, i + 1, j).max(get(&common, i, j + 1)) };
            if let Some(cell) = common.get_mut(i * width + j) {
                *cell = best;
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    while let (Some(a), Some(b)) = (old.get(i), new.get(j)) {
        if a == b {
            if let Some(place) = out.get_mut(i) {
                *place = Some(j);
            }
            (i, j) = (i + 1, j + 1);
        } else if get(&common, i + 1, j) >= get(&common, i, j + 1) {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// Gives each space of `gaps` that is still in the draft its own line, `first` and on.
/// `of` is the source line of each character.
pub(super) fn mark(chars: &mut [StyledChar], of: &[usize], lines: &[TextLine], gaps: &[OwnGap], first: usize) {
    let mut places: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, line) in of.iter().enumerate() {
        places.entry(*line).or_default().push(i);
    }
    for (number, gap) in gaps.iter().enumerate() {
        let at = match gap.at {
            Place::At(at) => at,
            Place::Before(next) => {
                // A formatted range gives its text a copy of the line it is from.
                let of = |item: &StyledChar, line: usize| lines.get(item.1).zip(lines.get(line)).is_some_and(|(a, b)| a.ops == b.ops);
                let space = (1..chars.len().saturating_sub(1)).find(|i| {
                    let (Some(before), Some(item), Some(after)) = (chars.get(i - 1), chars.get(*i), chars.get(i + 1)) else { return false };
                    item.0 == ' ' && before.0 != ' ' && after.0 != ' ' && of(before, gap.line) && of(after, next)
                });
                if let Some(item) = space.and_then(|i| chars.get_mut(i)) {
                    item.1 = first + number;
                }
                continue;
            }
        };
        let (Some(line), Some(places)) = (lines.get(gap.line), places.get(&gap.line)) else { continue };
        let now: Vec<char> = places.iter().filter_map(|i| chars.get(*i)).map(|item| item.0).collect();
        let Some(nth) = line.text.get(..at).map(|before| before.chars().count()) else { continue };
        if let Some(item) = places_of(&line.text, &now)
            .get(nth)
            .copied()
            .flatten()
            .and_then(|place| places.get(place))
            .and_then(|i| chars.get_mut(*i))
            .filter(|item| item.0 == ' ')
        {
            item.1 = first + number;
        }
    }
}
