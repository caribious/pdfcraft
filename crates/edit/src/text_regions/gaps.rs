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
    /// The words of `line`, when it has more than one and the page's boxes are theirs.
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
        if !readable || words.len() < 2 || words.len() != ink.len() || text.chars().any(|c| crate::bidi::is_rtl(c) || (c.is_whitespace() && c != ' '))
        {
            return None;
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

/// Where the text of a list item starts, right of its number or bullet.
pub(super) fn hanging_left(block: &TextBlock, lines: &[TextLine]) -> Option<f64> {
    let row = block.rows.first()?;
    let first = lines.get(*row.first()?).filter(|line| super::grouping::opens_with_marker(line.text.trim_start()))?;
    let second = block.rows.get(1).and_then(|row| super::grouping::row_rect(row, lines)).map(|rect| rect[0]);
    let text = || first.ink.get(1).or_else(|| lines.get(*row.get(1)?)?.ink.first()).map(|ink| ink[0]);
    second.or_else(text).filter(|left| *left >= block.rect[0])
}

/// The room between two lines of one row, when it is more than a space takes.
fn between(line: &TextLine, next: &TextLine) -> Option<f64> {
    let readable = [line, next].iter().all(|line| line.upright() && line.origin.state.render_mode != 3 && !line.visual_order);
    let room = next.ink.first()?[0] - line.ink.last()?[2];
    let size = line.shown_size().max(next.shown_size());
    (readable && room.is_finite() && room > size * 0.5 && !line.text.chars().chain(next.text.chars()).any(crate::bidi::is_rtl)).then_some(room)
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

/// Gives each space of `gaps` that is still in the draft its own line, `first` and on.
pub(super) fn mark(chars: &mut [StyledChar], lines: &[TextLine], gaps: &[OwnGap], first: usize) {
    let mut places: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, item) in chars.iter().enumerate() {
        places.entry(item.1).or_default().push(i);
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
        let source: Vec<char> = line.text.chars().collect();
        let now: Vec<char> = places.iter().filter_map(|i| chars.get(*i)).map(|item| item.0).collect();
        let Some(at) = line.text.get(..at).map(|before| before.chars().count()) else { continue };
        let same = source.iter().zip(&now).take_while(|(a, b)| a == b).count();
        let same_end = source.iter().rev().zip(now.iter().rev()).take_while(|(a, b)| a == b).count();
        let from_end = source.len() - at;
        let place = if at < same {
            Some(at)
        } else if from_end <= same_end {
            now.len().checked_sub(from_end)
        } else {
            None
        };
        if let Some(item) = place.and_then(|place| places.get(place)).and_then(|i| chars.get_mut(*i)).filter(|item| item.0 == ' ') {
            item.1 = first + number;
        }
    }
}
