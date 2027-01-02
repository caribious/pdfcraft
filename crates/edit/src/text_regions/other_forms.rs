//! Glyphs that are another form of their character than the font is asked for by default.
//!
//! A font can have a wide `1` for a list's numbers and a narrow one for its text, and a PDF reads
//! both as `1`. What an edit leaves alone keeps the form the page draws it in. So does a glyph the PDF
//! gives no character at all, such as the `fi` of a subset font: the text has [`UNREAD`] there.

use super::super::interp::UNREAD;
use super::styled::StyledChar;
use super::{BlockStyle, HashMap, TextLine};
use pdfcraft_fonts::pdf::Metrics;
use std::collections::{BTreeMap, HashSet};

/// A form of a character, of one source line: in the draft it is a line of its own.
pub(super) struct Form {
    pub(super) line: usize,
    font: String,
    /// The character, when no glyph of the line shows it: a digit typed among the line's own.
    typed: Option<char>,
    /// `None` until the font is read, and for a digit it has no such form of.
    pub(super) code: Option<u32>,
}

/// The most forms told apart in one paragraph. Past it they are written as the font's usual ones.
const MOST: usize = 512;

/// The forms the `used` lines draw, unless the whole text is set otherwise.
pub(super) fn of(lines: &[TextLine], used: impl Iterator<Item = usize>, style: &BlockStyle, changed_faces: &HashSet<usize>) -> Vec<Form> {
    let whole = style.resource.is_some() || style.family.is_some() || style.bold.is_some();
    let mut used: Vec<usize> = used.collect();
    used.sort_unstable();
    used.dedup();
    let mut out: Vec<Form> = Vec::new();
    for index in used {
        let Some(line) = lines.get(index).filter(|line| has_other_form(line)) else { continue };
        let first = out.len();
        // In another face only what can't be written in it stays as it is.
        let changed = whole || changed_faces.contains(&index);
        for form in line.forms.iter().filter(|form| !changed || unread(line, form.at)) {
            if !out.iter().skip(first).any(|known| known.code == Some(form.code) && known.font == form.font) {
                out.push(Form { line: index, font: form.font.clone(), typed: None, code: Some(form.code) });
            }
        }
        let digit =
            line.forms.iter().find(|form| !changed && line.text.get(form.at..).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())));
        if let Some(form) = digit {
            out.extend(('0'..='9').map(|ch| Form { line: index, font: form.font.clone(), typed: Some(ch), code: None }));
        }
        if out.len() > MOST {
            out.truncate(first);
            break;
        }
    }
    out
}

/// Whether the glyph at byte `at` of `line` is one the PDF gives no character.
fn unread(line: &TextLine, at: usize) -> bool {
    line.text.get(at..).is_some_and(|rest| rest.starts_with(UNREAD))
}

/// Whether `line` has glyphs the PDF gives no character.
pub(crate) fn has_unread(line: &TextLine) -> bool {
    line.text.contains(UNREAD)
}

/// Whether an edit has to keep a form of `line`.
pub(crate) fn has_other_form(line: &TextLine) -> bool {
    !line.forms.is_empty() && line.upright() && !line.visual_order && !line.actual_text && !line.text.chars().any(crate::bidi::is_rtl)
}

/// Gives each character of `chars` that keeps a form its own line, `first` and on. `of` is the
/// source line of each character.
pub(super) fn mark(
    chars: &mut [StyledChar],
    of: &[usize],
    lines: &[TextLine],
    forms: &mut [Form],
    first: usize,
    metrics: &BTreeMap<String, Metrics>,
) {
    if forms.is_empty() || pdfcraft_fonts::source_shaping::required(&chars.iter().map(|item| item.0).collect::<String>()) {
        return;
    }
    let mut places: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, line) in of.iter().enumerate() {
        places.entry(*line).or_default().push(i);
    }
    let mut by_line: HashMap<usize, Vec<usize>> = HashMap::new();
    for (number, form) in forms.iter().enumerate() {
        by_line.entry(form.line).or_default().push(number);
    }
    for (index, numbers) in by_line {
        let (Some(line), Some(places)) = (lines.get(index), places.get(&index)) else { continue };
        let now: Vec<char> = places.iter().filter_map(|i| chars.get(*i)).map(|item| item.0).collect();
        let kept = super::gaps::places_of(&line.text, &now);
        let mut digits_as = None;
        for glyph in &line.forms {
            let number = numbers.iter().copied().find(|n| forms.get(*n).is_some_and(|form| form.code == Some(glyph.code) && form.font == glyph.font));
            let (Some(number), Some(m)) = (number, metrics.get(&glyph.font)) else { continue };
            let Some(ch) = line.text.get(glyph.at..).and_then(|rest| rest.chars().next()) else { continue };
            // The line's text can have been put into another order since its glyphs were read.
            if m.text_of(glyph.code).map_or(ch != UNREAD, |text| !text.chars().eq(std::iter::once(ch))) {
                continue;
            }
            if ch.is_ascii_digit() {
                digits_as = digits_as.or(Some((m, m.width(glyph.code))));
            }
            let nth = line.text.get(..glyph.at).map_or(0, |before| before.chars().count());
            let place = kept.get(nth).copied().flatten().and_then(|place| places.get(place));
            if let Some(item) = place.and_then(|i| chars.get_mut(*i)).filter(|item| item.0 == ch) {
                (item.1, item.2) = (first + number, glyph.font.clone());
            }
        }
        // A digit typed beside one of these takes the same form.
        let Some((m, width)) = digits_as else { continue };
        for number in &numbers {
            if let Some(form) = forms.get_mut(*number)
                && let Some(ch) = form.typed
            {
                form.code = m.form_as_wide(ch, width);
            }
        }
        let mut beside = |i: usize, neighbour: usize| {
            let wide = |item: &StyledChar| item.0.is_ascii_digit() && item.1 >= first;
            if !chars.get(neighbour).is_some_and(wide) || chars.get(i).is_none_or(|item| item.1 != index) {
                return;
            }
            let typed = |ch: char| numbers.iter().copied().find(|n| forms.get(*n).is_some_and(|form| form.typed == Some(ch) && form.code.is_some()));
            if let Some(item) = chars.get_mut(i)
                && let Some(number) = typed(item.0)
                && let Some(form) = forms.get(number)
            {
                (item.1, item.2) = (first + number, form.font.clone());
            }
        };
        for pair in places.windows(2).filter(|pair| pair[0] + 1 == pair[1]) {
            beside(pair[1], pair[0]);
        }
        for pair in places.windows(2).rev().filter(|pair| pair[0] + 1 == pair[1]) {
            beside(pair[0], pair[1]);
        }
    }
    place_moved(chars, lines, forms, first);
}

/// Gives a glyph without a character that the edit moved or copied the one it was between the same
/// letters. Where that leaves more than one glyph it could be, it gets none.
fn place_moved(chars: &mut [StyledChar], lines: &[TextLine], forms: &[Form], first: usize) {
    let beside = |before: Option<char>, after: Option<char>, of: (Option<char>, Option<char>)| {
        usize::from(before.is_some() && before == of.0) + usize::from(after.is_some() && after == of.1)
    };
    let moved: Vec<usize> = (0..chars.len()).filter(|i| chars.get(*i).is_some_and(|item| item.0 == UNREAD && item.1 < first)).collect();
    for i in moved {
        let at = |i: Option<usize>| i.and_then(|i| chars.get(i)).map(|item| item.0);
        let (before, after) = (at(i.checked_sub(1)), at(i.checked_add(1)));
        let mut best: Option<(usize, usize, bool)> = None;
        for (number, form) in forms.iter().enumerate() {
            let Some(line) = lines.get(form.line).filter(|_| form.typed.is_none()) else { continue };
            for glyph in line.forms.iter().filter(|glyph| form.code == Some(glyph.code) && form.font == glyph.font && unread(line, glyph.at)) {
                let of = (
                    line.text.get(..glyph.at).and_then(|text| text.chars().next_back()),
                    line.text.get(glyph.at..).and_then(|text| text.chars().nth(1)),
                );
                let score = beside(before, after, of);
                let same = |known: usize| forms.get(known).is_some_and(|known| known.code == form.code && known.font == form.font);
                best = match best {
                    Some((most, known, alone)) if most == score => Some((most, known, alone && same(known))),
                    Some((most, ..)) if most > score => best,
                    _ => Some((score, number, true)),
                };
            }
        }
        if let Some((_, number, true)) = best
            && let (Some(item), Some(form)) = (chars.get_mut(i), forms.get(number))
        {
            (item.1, item.2) = (first + number, form.font.clone());
        }
    }
}

/// What the forms of `line` are wider than the characters an edit would write, in text space.
pub(super) fn wider(line: &TextLine, metrics: &BTreeMap<String, Metrics>, size: f64, char_spacing: f64) -> f64 {
    if !has_other_form(line) {
        return 0.0;
    }
    let more = line.forms.iter().filter_map(|form| {
        let m = metrics.get(&form.font)?;
        let Some(text) = m.text_of(form.code) else { return Some(m.width(form.code) * size + char_spacing) };
        let usual = m.encode(&text)?;
        Some((m.width(form.code) - m.codes(&usual).iter().map(|(code, _)| m.width(*code)).sum::<f64>()) * size)
    });
    more.sum()
}
