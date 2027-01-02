//! What a source line moves two letters of a word together or apart, over their own widths.
//!
//! A `TJ` kerns letter by letter. Spread over the line it would move every word a little: a pair of
//! letters an edit leaves alone keeps its own.

use super::styled::StyledChar;
use super::{HashMap, Op, TextLine};

/// What the kerning of `line` adds to its width, in text space at `size`.
pub(super) fn width(line: &TextLine, size: f64) -> f64 {
    line.kerns.iter().map(|(_, em)| em).sum::<f64>() * size
}

/// Gives each letter of `chars` the kerning to the next one, when both are still beside each other.
/// `of` is the source line of each character, `changed` whether a line is set in another face.
pub(super) fn mark(chars: &mut [StyledChar], of: &[usize], lines: &[TextLine], changed: impl Fn(usize) -> bool) {
    let mut places: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, line) in of.iter().enumerate() {
        places.entry(*line).or_default().push(i);
    }
    for (index, places) in places {
        let Some(line) = lines.get(index).filter(|line| !line.kerns.is_empty() && line.upright() && !changed(index)) else { continue };
        if line.visual_order || line.actual_text || line.text.chars().any(crate::bidi::is_rtl) {
            continue;
        }
        let now: Vec<char> = places.iter().filter_map(|i| chars.get(*i)).map(|item| item.0).collect();
        let kept = super::gaps::places_of(&line.text, &now);
        let place = |nth: usize| kept.get(nth).copied().flatten().and_then(|place| places.get(place)).copied();
        let mut kerns = line.kerns.iter().peekable();
        for (nth, (at, _)) in line.text.char_indices().enumerate() {
            while kerns.next_if(|(kern, _)| *kern < at).is_some() {}
            let Some((_, em)) = kerns.next_if(|(kern, _)| *kern == at) else { continue };
            let (Some(before), Some(after)) = (nth.checked_sub(1).and_then(place), place(nth)) else { continue };
            // A letter in a font of its own (`other_forms`, a fallback) is drawn by itself.
            let together = before + 1 == after && chars.get(before).zip(chars.get(after)).is_some_and(|(a, b)| a.1 == b.1 && a.2 == b.2);
            if let Some(item) = chars.get_mut(before).filter(|item| together && item.1 == index) {
                item.3 = *em;
            }
        }
    }
}

/// `text` cut after each letter that is kerned to the next, and by how much.
pub(super) fn parts<'a>(text: &'a str, letters: &[StyledChar]) -> Vec<(&'a str, f64)> {
    let mut out = Vec::new();
    let mut start = 0;
    for ((at, ch), item) in text.char_indices().zip(letters) {
        let end = at + ch.len_utf8();
        if item.3 != 0.0 && end < text.len() {
            out.extend(text.get(start..end).map(|part| (part, item.3)));
            start = end;
        }
    }
    out.extend(text.get(start..).filter(|rest| !rest.is_empty()).map(|rest| (rest, 0.0)));
    out
}

/// The show operators of `ops` beside each other as one `TJ`, so a kerned word is one string.
pub(super) fn joined(ops: Vec<Op>) -> Vec<Op> {
    let mut out: Vec<Op> = Vec::with_capacity(ops.len());
    for op in ops {
        let items = match op.operands.first() {
            Some(super::Object::Array(items)) if op.is("TJ") => items.clone(),
            Some(shown) if op.is("Tj") => vec![shown.clone()],
            _ => {
                out.push(op);
                continue;
            }
        };
        match out.last_mut().filter(|last| last.is("TJ")).and_then(|last| last.operands.first_mut()) {
            Some(super::Object::Array(all)) => all.extend(items),
            _ => out.push(Op::new("TJ", vec![super::Object::Array(items)])),
        }
    }
    out
}
