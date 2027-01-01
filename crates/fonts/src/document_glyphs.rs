//! The letters a document draws with a font program that is not an sfnt: a bare CFF or Type 1
//! program, as typesetting programs embed, or the drawings of a Type 3 font, as browsers write for
//! a face they may not embed.

use std::collections::HashMap;

use pdfcraft_cos::{DecodeBudget, Dict, Document, Object};
use skrifa::GlyphId;
use skrifa::raw::ps::cff::CffFontRef;
use skrifa::raw::ps::string::Sid;
use skrifa::raw::ps::type1::Type1Font;

use crate::pdf::{Metrics, glyph_unicode};
use crate::script::{Flatten, GlyphOutline, finished_outline};

/// The largest program read.
const MAX_PROGRAM: usize = 8 << 20;
/// The largest drawing of one Type 3 glyph read.
const MAX_DRAWING: usize = 64 << 10;

/// The Latin letters, figures and marks `font` draws, in em units. `None` when its program is
/// missing or of another kind, or draws by other means than filled outlines.
pub fn document_glyphs(doc: &Document, font: &Dict) -> Option<HashMap<char, GlyphOutline>> {
    let metrics = Metrics::from_dict(doc, font);
    // Glyphs drawn in other units than the em don't fit beside letters that are.
    if metrics.type3_em().is_some() {
        return None;
    }
    let names = differences(doc, font);
    let mut budget = DecodeBudget::new(MAX_PROGRAM, 0);
    let codes: Vec<(char, u32)> = ('!'..='\u{24F}')
        .filter_map(|ch| {
            let bytes = metrics.encode(ch.encode_utf8(&mut [0; 4]))?;
            let [(code, _)] = metrics.codes(&bytes).as_slice().try_into().ok()?;
            (metrics.text_of(code)?.chars().eq([ch])).then_some((ch, code))
        })
        .collect();
    let width = |code: u32| Some(metrics.width(code)).filter(|w| w.is_finite() && *w > 0.0 && *w <= 2.0);
    let found: HashMap<char, GlyphOutline> = if font.name(b"Subtype") == Some(b"Type3") {
        let procs = resolved_dict(doc, font.get(b"CharProcs"))?;
        let matrix = matrix(doc, font)?;
        codes
            .iter()
            .filter_map(|(ch, code)| {
                let Object::Stream(stream) = &*doc.resolve(procs.get(names.get(code)?.as_bytes())?) else { return None };
                let data = budget.decode_stages_within(doc, stream, MAX_DRAWING).ok()?;
                Some((*ch, drawn(&data, matrix, width(*code)?)?))
            })
            .collect()
    } else {
        let descendant = doc.resolve(font.get(b"DescendantFonts").unwrap_or(&Object::Null)).as_array().and_then(|a| resolved_dict(doc, a.first()));
        let descriptor = resolved_dict(doc, descendant.as_ref().unwrap_or(font).get(b"FontDescriptor"))?;
        let program = [b"FontFile3".as_slice(), b"FontFile"].iter().find_map(|key| {
            let Object::Stream(stream) = &*doc.resolve(descriptor.get(key)?) else { return None };
            budget.decode_stages_within(doc, stream, MAX_PROGRAM).ok()
        })?;
        // The glyph of a code goes by its name in the PDF, else by the usual name of its character,
        // else by the program's own encoding.
        if let Ok(face) = CffFontRef::new_cff(&program, 0, None) {
            let charset = face.charset()?;
            let by_name: HashMap<&[u8], GlyphId> =
                if face.is_cid() { HashMap::new() } else { charset.iter().filter_map(|(gid, sid)| Some((face.string(sid)?, gid))).collect() };
            let by_char: HashMap<char, GlyphId> =
                by_name.iter().filter_map(|(name, gid)| Some((glyph_unicode(std::str::from_utf8(name).ok()?)?, *gid))).collect();
            let encoding = face.encoding();
            let scale = 1.0 / f64::from(face.upem().max(1));
            codes
                .iter()
                .filter_map(|(ch, code)| {
                    let gid = if descendant.is_some() {
                        let cid = metrics.cid(*code);
                        if face.is_cid() { charset.glyph_id(Sid::new(u16::try_from(cid).ok()?)).ok()? } else { GlyphId::new(cid) }
                    } else {
                        let named = names.get(code).and_then(|name| by_name.get(name.as_bytes()));
                        named.or_else(|| by_char.get(ch)).copied().or_else(|| encoding.as_ref()?.map(u8::try_from(*code).ok()?))?
                    };
                    let subfont = face.subfont(face.subfont_index(gid)?, &[]).ok()?;
                    let mut pen = Flatten::new(scale);
                    face.draw(&subfont, gid, &[], None, &mut pen).ok()?;
                    Some((*ch, finished_outline(pen, width(*code)?).ok()?))
                })
                .collect()
        } else {
            let face = Type1Font::new(&program).ok()?;
            let by_name: HashMap<&str, GlyphId> = face.glyph_names().map(|(gid, name)| (name, gid)).collect();
            let by_char: HashMap<char, GlyphId> = by_name.iter().filter_map(|(name, gid)| Some((glyph_unicode(name)?, *gid))).collect();
            let encoding = face.encoding();
            let scale = 1.0 / f64::from(face.upem().max(1));
            codes
                .iter()
                .filter_map(|(ch, code)| {
                    let named = names.get(code).and_then(|name| by_name.get(name.as_str()));
                    let gid = named.or_else(|| by_char.get(ch)).copied().or_else(|| encoding.as_ref()?.map(u8::try_from(*code).ok()?))?;
                    let mut pen = Flatten::new(scale);
                    face.draw(gid, None, &mut pen).ok()?;
                    Some((*ch, finished_outline(pen, width(*code)?).ok()?))
                })
                .collect()
        }
    };
    (!found.is_empty()).then_some(found)
}

fn resolved_dict(doc: &Document, object: Option<&Object>) -> Option<Dict> {
    doc.resolve(object?).as_dict().cloned()
}

/// The glyph names `/Differences` gives the codes.
fn differences(doc: &Document, font: &Dict) -> HashMap<u32, String> {
    let mut names = HashMap::new();
    let Some(encoding) = resolved_dict(doc, font.get(b"Encoding")) else { return names };
    let Some(list) = encoding.get(b"Differences").map(|d| doc.resolve(d)) else { return names };
    let mut code = 0u32;
    for entry in list.as_array().into_iter().flatten() {
        match &*doc.resolve(entry) {
            Object::Int(n) => code = u32::try_from(*n).unwrap_or(0),
            other => {
                if let Some(name) = other.as_name() {
                    names.insert(code, String::from_utf8_lossy(name).into_owned());
                }
                code = code.saturating_add(1);
            }
        }
    }
    names
}

fn matrix(doc: &Document, font: &Dict) -> Option<[f64; 6]> {
    let list = doc.resolve(font.get(b"FontMatrix")?);
    let values: Vec<f64> = list.as_array()?.iter().filter_map(|v| doc.resolve(v).as_f64()).filter(|v| v.is_finite()).collect();
    values.try_into().ok()
}

/// The outline a Type 3 glyph description fills; `None` when it does anything else.
fn drawn(data: &[u8], m: [f64; 6], width: f64) -> Option<GlyphOutline> {
    use skrifa::outline::OutlinePen as _;
    let mut pen = Flatten::new(1.0);
    let mut stack: Vec<f64> = Vec::new();
    let mut last = [0.0; 2];
    let mut filled = false;
    let mut lexer = pdfcraft_cos::Lexer::new(data, 0);
    loop {
        lexer.skip_ws();
        let token = lexer.token();
        if token.is_empty() {
            break;
        }
        let word = std::str::from_utf8(token).ok()?;
        if let Some(number) = word.parse::<f64>().ok().filter(|v| v.is_finite()) {
            if stack.len() == 6 {
                return None;
            }
            stack.push(number);
            continue;
        }
        // Nothing is drawn after the one fill.
        if filled && !matches!(word, "Q" | "n") {
            return None;
        }
        let at = |x: f64, y: f64| ((m[0] * x + m[2] * y + m[4]) as f32, (m[1] * x + m[3] * y + m[5]) as f32);
        match (word, stack.as_slice()) {
            ("d0", [_, _]) | ("d1", [_, _, _, _, _, _]) | ("q" | "Q" | "n", []) => {}
            ("m", &[x, y]) => {
                let p = at(x, y);
                pen.move_to(p.0, p.1);
                last = [x, y];
            }
            ("l", &[x, y]) => {
                let p = at(x, y);
                pen.line_to(p.0, p.1);
                last = [x, y];
            }
            ("c" | "v" | "y", points) => {
                let [a, b, c, d, x, y] = match (word, points) {
                    ("c", &[a, b, c, d, x, y]) => [a, b, c, d, x, y],
                    ("v", &[c, d, x, y]) => [last[0], last[1], c, d, x, y],
                    ("y", &[a, b, x, y]) => [a, b, x, y, x, y],
                    _ => return None,
                };
                let (p, q, r) = (at(a, b), at(c, d), at(x, y));
                pen.curve_to(p.0, p.1, q.0, q.1, r.0, r.1);
                last = [x, y];
            }
            ("re", &[x, y, w, h]) => {
                let corners = [at(x, y), at(x + w, y), at(x + w, y + h), at(x, y + h)];
                pen.move_to(corners[0].0, corners[0].1);
                for p in &corners[1..] {
                    pen.line_to(p.0, p.1);
                }
                pen.close();
                last = [x, y];
            }
            ("h", []) => pen.close(),
            ("f" | "F", []) => filled = true,
            _ => return None,
        }
        stack.clear();
    }
    filled.then(|| finished_outline(pen, width).ok()).flatten()
}
