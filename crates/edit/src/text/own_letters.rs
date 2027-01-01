//! Letters a document's font lacks, drawn to go with the ones it has.
//!
//! A PDF carries only the letters its text uses: `boeking` has an `e`, but no `é`. The accent is
//! then set on the document's own `e`, so the word keeps one look in any font. A letter that isn't
//! there in any form comes from a plain face of the same kind, with or without serifs, at the
//! height of the document's own letters.

use super::{Dict, Document, GlyphOutline, HashSet, TextBlock, TextLine, needs_type3, source_family};
use pdfcraft_fonts::EmbeddedFace;
use pdfcraft_fonts::program_glyph;

/// The letters of one font of the document, and the faces that fill them up.
pub(crate) struct OwnLetters {
    program: Vec<u8>,
    faces: Vec<&'static EmbeddedFace>,
    /// The advance of a space, in em.
    space: f64,
    /// The advance every letter has, in a typewriter's font.
    pitch: Option<f64>,
}

impl OwnLetters {
    /// The letters of `line`'s font, when its program can be read.
    pub(crate) fn of(doc: &Document, fonts: &Dict, line: &TextLine, space: f64) -> Option<Self> {
        let font = fonts.get(line.font.as_bytes()).and_then(|f| doc.resolve(f).as_dict().cloned())?;
        let program = pdfcraft_fonts::pdf::embedded_sfnt(doc, &font)?;
        let family = source_family(&line.base_font);
        // A typewriter's letters have serifs too.
        let typed = family == crate::added::Family::Courier;
        let serif = typed || family == crate::added::Family::Times;
        let mut faces = vec![pdfcraft_fonts::standard_face(serif, line.bold, line.italic)];
        faces.extend(pdfcraft_fonts::document_latin_fonts(line.bold));
        let mut own = Self { program, faces, space, pitch: None };
        if typed {
            own.pitch = "enaiortsdlu0123456789".chars().find_map(|ch| own.own(ch)).map(|glyph| glyph.width);
        }
        Some(own)
    }

    /// Whether the document's letters are most of `text`: of a font that has only a few of them, a
    /// mix would look worse than the whole text in one other face.
    pub(crate) fn most_of(&self, text: &str, has: impl Fn(char) -> bool) -> bool {
        let letters: HashSet<char> = text.chars().filter(|ch| ch.is_alphanumeric()).collect();
        let own = letters.iter().filter(|ch| has(**ch) && self.own(**ch).is_some()).count();
        let drawn = letters.iter().filter(|ch| !has(**ch)).all(|ch| self.glyph(*ch).is_some());
        drawn && own > 0 && own.saturating_mul(2) >= letters.len()
    }

    /// `ch` as it goes with the document's letters; `None` for a character no Latin face has.
    pub(crate) fn glyph(&self, ch: char) -> Option<GlyphOutline> {
        if ch == ' ' {
            return Some(GlyphOutline { contours: Vec::new(), width: self.space, bbox: [0.0, 0.0, self.space, 0.0] });
        }
        self.accented(ch).or_else(|| self.stand_in(ch))
    }

    /// The document's own glyph, when it has ink.
    fn own(&self, ch: char) -> Option<GlyphOutline> {
        program_glyph(&self.program, ch).ok().filter(|glyph| !glyph.contours.is_empty())
    }

    /// The document's own letter with the accent of another face on it, or under it.
    fn accented(&self, ch: char) -> Option<GlyphOutline> {
        let base = base_letter(ch)?;
        let own = self.own(base)?;
        let letter = without_dot(base, &own.contours);
        let ours = ink(&letter)?;
        let (donor, accent, above) = self.faces.iter().find_map(|face| {
            let whole = program_glyph(face.bytes, ch).ok()?;
            let plain = without_dot(base, &program_glyph(face.bytes, base).ok()?.contours);
            let plain = ink(&plain)?;
            let pick = |keep: &dyn Fn([f64; 4]) -> bool| -> Vec<Vec<[f64; 2]>> {
                whole.contours.iter().filter(|c| ink(std::slice::from_ref(c)).is_some_and(keep)).cloned().collect()
            };
            let above = pick(&|b| b[1] > plain[3] - 0.02);
            if !above.is_empty() {
                return Some((plain, above, true));
            }
            let below = pick(&|b| b[3] < plain[1] + 0.06);
            (!below.is_empty()).then_some((plain, below, false))
        })?;
        let scale = ((ours[3] - ours[1]) / (donor[3] - donor[1])).clamp(0.75, 1.33);
        if !scale.is_finite() {
            return None;
        }
        let middle = |b: [f64; 4]| (b[0] + b[2]) / 2.0;
        // Above, it keeps its distance to the letter's top; below, to its foot.
        let (from, to) = if above { (donor[3], ours[3]) } else { (donor[1], ours[1]) };
        let placed = accent
            .iter()
            .map(|contour| contour.iter().map(|p| [middle(ours) + (p[0] - middle(donor)) * scale, to + (p[1] - from) * scale]).collect());
        let contours: Vec<Vec<[f64; 2]>> = letter.iter().cloned().chain(placed).collect();
        Some(GlyphOutline { bbox: ink(&contours)?, contours, width: own.width })
    }

    /// The letter from the face of the same kind, as high as the document's own.
    fn stand_in(&self, ch: char) -> Option<GlyphOutline> {
        let (face, glyph) = self.faces.iter().find_map(|face| Some((face, program_glyph(face.bytes, ch).ok()?)))?;
        let height = |glyph: &GlyphOutline| glyph.bbox[3] - glyph.bbox[1];
        // Letters of both faces that reach the same height: small ones, else capitals and figures.
        let scale = "xzvwnuraeosHETILN1".chars().find_map(|at| {
            let (ours, theirs) = (self.own(at)?, program_glyph(face.bytes, at).ok()?);
            let scale = height(&ours) / height(&theirs);
            scale.is_finite().then(|| scale.clamp(0.85, 1.2))
        });
        let scale = scale.unwrap_or(1.0);
        if let Some(pitch) = self.pitch {
            // In the middle of its place, and no wider than that.
            let ink = glyph.bbox[2] - glyph.bbox[0];
            let across = scale.min(pitch * 0.92 / ink);
            let left = (pitch - ink * across) / 2.0;
            let at = |p: [f64; 2]| [left + (p[0] - glyph.bbox[0]) * across, p[1] * scale];
            let contours: Vec<Vec<[f64; 2]>> = glyph.contours.iter().map(|c| c.iter().map(|p| at(*p)).collect()).collect();
            return Some(GlyphOutline { bbox: self::ink(&contours)?, contours, width: pitch });
        }
        Some(GlyphOutline {
            contours: glyph.contours.iter().map(|c| c.iter().map(|p| [p[0] * scale, p[1] * scale]).collect()).collect(),
            width: glyph.width * scale,
            bbox: glyph.bbox.map(|v| v * scale),
        })
    }
}

/// Letters an earlier edit filled up are in a font of their own. They are the document's text all
/// the same, so the next edit starts from the font of the letters beside them.
pub(super) fn take_source_font(block: &mut TextBlock, lines: &mut [TextLine]) {
    let filled = |line: &TextLine| line.font.starts_with("PCLat");
    let Some(source) = block.lines.iter().filter_map(|i| lines.get(*i)).find(|line| !filled(line)).cloned() else { return };
    let first = block.lines.first().copied();
    for &at in &block.lines {
        let Some(line) = lines.get_mut(at).filter(|line| filled(line) && (line.size - source.size).abs() < 0.01) else { continue };
        line.font.clone_from(&source.font);
        line.base_font.clone_from(&source.base_font);
        line.font_id.clone_from(&source.font_id);
        line.face.clone_from(&source.face);
        (line.bold, line.italic, line.slanted) = (source.bold, source.italic, source.slanted);
        line.origin.state.font.clone_from(&source.origin.state.font);
        if first == Some(at) {
            block.base_font.clone_from(&source.base_font);
            (block.bold, block.italic) = (source.bold, source.italic);
        }
    }
}

/// The letter `ch` is with one accent taken off.
fn base_letter(ch: char) -> Option<char> {
    let mut parts = Vec::new();
    unicode_normalization::char::decompose_canonical(ch, |c| parts.push(c));
    match parts.as_slice() {
        [base, mark] if base.is_ascii_alphabetic() && unicode_normalization::char::is_combining_mark(*mark) => Some(*base),
        _ => None,
    }
}

/// The outline of `base`, an `i` or `j` without its dot: the accent takes its place.
fn without_dot(base: char, contours: &[Vec<[f64; 2]>]) -> Vec<Vec<[f64; 2]>> {
    let on_the_line = |c: &&Vec<[f64; 2]>| !matches!(base, 'i' | 'j') || ink(std::slice::from_ref(*c)).is_some_and(|b| b[1] < 0.2);
    contours.iter().filter(on_the_line).cloned().collect()
}

/// The box around the ink of `contours`.
fn ink(contours: &[Vec<[f64; 2]>]) -> Option<[f64; 4]> {
    contours.iter().flatten().map(|p| [p[0], p[1], p[0], p[1]]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// Whether a text with these characters can be filled up letter by letter: Latin text, whose
/// letters stand side by side.
pub(crate) fn letter_by_letter(text: &str) -> bool {
    text.chars().all(|ch| !needs_type3(ch.encode_utf8(&mut [0; 4])) || matches!(u32::from(ch), 0xA0..=0x24F | 0x1E00..=0x1EFF | 0x2000..=0x20CF))
}
