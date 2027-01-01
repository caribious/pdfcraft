//! Letters a document's font lacks, drawn to go with the ones it has.
//!
//! A PDF carries only the letters its text uses: `boeking` has an `e`, but no `é`. The accent is
//! then set on the document's own `e`, so the word keeps one look in any font. A letter that isn't
//! there in any form comes from a plain face of the same kind, with or without serifs, at the
//! height of the document's own letters.

use super::{Dict, Document, GlyphOutline, HashMap, HashSet, Metrics, TextBlock, TextLine, needs_type3, source_family};
use pdfcraft_fonts::EmbeddedFace;
use pdfcraft_fonts::program_glyph;

/// Where the document's letters are read from.
enum Program {
    Sfnt(Vec<u8>),
    /// Read beforehand, from a program of another kind.
    Drawn(HashMap<char, GlyphOutline>),
}

/// The letters of one font of the document, and the faces that fill them up.
pub(crate) struct OwnLetters {
    /// Of this font, and then of the document's others of the same name.
    programs: Vec<Program>,
    faces: Vec<&'static EmbeddedFace>,
    serif: bool,
    /// The advance of a space, in em.
    space: f64,
    /// The advance every letter has, in a typewriter's font.
    pitch: Option<f64>,
}

impl OwnLetters {
    /// The letters of `line`'s font, when its program can be read.
    pub(crate) fn of(doc: &Document, fonts: &Dict, line: &TextLine, space: f64) -> Option<Self> {
        let font = fonts.get(line.font.as_bytes()).and_then(|f| doc.resolve(f).as_dict().cloned())?;
        let program = |font: &Dict| match pdfcraft_fonts::pdf::embedded_sfnt(doc, font) {
            Some(bytes) => Some(Program::Sfnt(bytes)),
            None => pdfcraft_fonts::document_glyphs(doc, font).map(Program::Drawn),
        };
        let mut programs = vec![program(&font)?];
        // A browser writes one face as several fonts of the same name when its glyphs need more codes than one has.
        let subset = |name: &str| name.as_bytes().get(6) == Some(&b'+');
        // Its regular and its bold have one name too, and differ in weight alone.
        let style = |font: &Dict| {
            let metrics = Metrics::from_dict(doc, font);
            (metrics.bold, metrics.italic)
        };
        let own_style = style(&font);
        for (name, other) in fonts.iter().filter(|(name, _)| *name != line.font.as_bytes() && subset(&line.base_font)) {
            let Some(other) = doc.resolve(other).as_dict().cloned() else { continue };
            if !name.starts_with(b"PC")
                && pdfcraft_fonts::pdf::base_font_name(doc, &other) == line.base_font
                && programs.len() < 8
                && style(&other) == own_style
            {
                programs.extend(program(&other));
            }
        }
        let family = source_family(&line.base_font);
        // A typewriter's letters have serifs too.
        let typed = family == crate::added::Family::Courier;
        let serif = typed || family == crate::added::Family::Times;
        let mut faces = vec![pdfcraft_fonts::standard_face(serif, line.bold, line.italic)];
        faces.extend(pdfcraft_fonts::document_latin_fonts(line.bold));
        let mut own = Self { programs, faces, serif, space, pitch: None };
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
        self.own(ch).or_else(|| self.accented(ch)).or_else(|| self.stand_in(ch))
    }

    /// The document's own glyph, when it has ink.
    fn own(&self, ch: char) -> Option<GlyphOutline> {
        self.programs.iter().find_map(|program| {
            let glyph = match program {
                Program::Sfnt(bytes) => program_glyph(bytes, ch).ok(),
                Program::Drawn(glyphs) => glyphs.get(&ch).cloned(),
            };
            glyph.filter(|glyph| !glyph.contours.is_empty())
        })
    }

    /// The document's own letter with the accent of another face on it, or under it.
    fn accented(&self, ch: char) -> Option<GlyphOutline> {
        let base = base_letter(ch)?;
        // Without the letter itself the plain face draws it, and its accent when it has none of its own.
        let plain_has = || self.faces.first().is_some_and(|face| program_glyph(face.bytes, ch).is_ok());
        let own = self.own(base).or_else(|| if plain_has() { None } else { self.stand_in(base) })?;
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
        let mut placed: Vec<Vec<[f64; 2]>> = placed.collect();
        // Outlines turn one way or the other by the kind of font: where a mark touches the letter,
        // two ways would leave a hole.
        if turn(&letter) * turn(&placed) < 0.0 {
            placed.iter_mut().for_each(|contour| contour.reverse());
        }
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
        let glyph = self.as_heavy(face, glyph, scale);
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

    /// `glyph` of `face` with stems as thick as the document's, once it is set at `scale`.
    fn as_heavy(&self, face: &EmbeddedFace, glyph: GlyphOutline, scale: f64) -> GlyphOutline {
        let more = "lihnmrtdbpkuILTEHNDBPRK1".chars().find_map(|at| {
            let (ours, theirs) = (stem(&self.own(at)?)?, stem(&program_glyph(face.bytes, at).ok()?)?);
            Some((ours / scale - theirs, theirs))
        });
        // A face with serifs has thin strokes, which would go.
        let Some((more, theirs)) = more else { return glyph };
        let more = more.clamp(if self.serif { -0.012 } else { -0.4 * theirs }, 0.06);
        if !more.is_finite() || more.abs() < 0.004 {
            return glyph;
        }
        let contours = thickened(&glyph.contours, more);
        let Some(bbox) = ink(&contours) else { return glyph };
        GlyphOutline { bbox, contours, width: glyph.width + more }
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

/// How thick the first stroke is across the middle of `glyph`.
fn stem(glyph: &GlyphOutline) -> Option<f64> {
    let y = (glyph.bbox[1] + glyph.bbox[3]) / 2.0 + 0.0007;
    let mut across: Vec<f64> = Vec::new();
    for contour in &glyph.contours {
        for (a, b) in contour.iter().zip(contour.iter().cycle().skip(1)) {
            if (a[1] > y) != (b[1] > y) {
                across.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
            }
        }
    }
    across.sort_by(f64::total_cmp);
    let (left, right) = (across.first()?, across.get(1)?);
    Some(right - left).filter(|w| *w > 0.01 && *w < 0.35)
}

/// `contours` with every stroke `more` thicker, thinner when negative. Up and down it changes
/// less, so the letter keeps its height.
fn thickened(contours: &[Vec<[f64; 2]>], more: f64) -> Vec<Vec<[f64; 2]>> {
    let out = more / 2.0 * turn(contours).signum();
    let moved = |contour: &Vec<[f64; 2]>| {
        let mut points = contour.clone();
        points.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-5);
        if points.len() > 1 && points.first().zip(points.last()).is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-5) {
            points.pop();
        }
        let normal = |a: &[f64; 2], b: &[f64; 2]| {
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            [(b[1] - a[1]) / length, (a[0] - b[0]) / length]
        };
        let before = points.iter().cycle().skip(points.len().saturating_sub(1));
        let after = points.iter().cycle().skip(1);
        let shifted = points.iter().zip(before).zip(after).map(|((p, before), after)| {
            let (n, m) = (normal(before, p), normal(p, after));
            let reach = (1.0 + n[0] * m[0] + n[1] * m[1]).max(0.5);
            [p[0] + out * (n[0] + m[0]) / reach, p[1] + 0.4 * out * (n[1] + m[1]) / reach]
        });
        shifted.collect()
    };
    contours.iter().map(moved).collect()
}

/// Twice the area inside `contours`, negative when they run clockwise.
fn turn(contours: &[Vec<[f64; 2]>]) -> f64 {
    let area = |c: &Vec<[f64; 2]>| -> f64 { c.iter().zip(c.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum() };
    contours.iter().map(area).sum()
}

/// The box around the ink of `contours`.
fn ink(contours: &[Vec<[f64; 2]>]) -> Option<[f64; 4]> {
    contours.iter().flatten().map(|p| [p[0], p[1], p[0], p[1]]).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// Whether a text with these characters can be filled up letter by letter: Latin text, whose
/// letters stand side by side.
pub(crate) fn letter_by_letter(text: &str) -> bool {
    // A row break or a tab is a move; arrows and box lines stand side by side as letters do.
    let moves = |ch: char| matches!(ch, '\n' | '\r' | '\t');
    text.chars()
        .all(|ch| moves(ch) || !needs_type3(ch.encode_utf8(&mut [0; 4])) || matches!(u32::from(ch), 0xA0..=0x24F | 0x1E00..=0x1EFF | 0x2000..=0x2BFF))
}
