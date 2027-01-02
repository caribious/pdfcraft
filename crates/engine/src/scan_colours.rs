//! Edit text on a scanned page: an OCR word is invisible text over the scan, so rewriting it must
//! also hide the scanned word. The paper colour around the word becomes the cover drawn over it
//! ([`pdfcraft_edit::BlockStyle::cover`]) and the colour of its ink becomes the new text's.

use std::sync::Arc;

use pdfcraft_edit::{Family, TextBlock};
use pdfcraft_render::{PageInfo, PageRenderer, RenderConfig, RenderRequest, Tile};

/// Device pixels per point the word's surroundings are read at.
const SCALE: f32 = 3.0;
/// The most pixels read for one paragraph; a larger area is read at a lower resolution.
const MAX_PIXELS: f32 = 4_000_000.0;
/// How far around the word (points) the paper is read.
const RING: f32 = 4.0;
/// How far from the darkest pixel towards the paper (a share of the way) a stroke's core reaches.
const CORE: f64 = 0.25;

/// What the scan shows where a paragraph's words are.
pub(crate) struct Scan {
    /// The paper's and the ink's colour (RGB 0–1).
    pub(crate) paper: [f64; 3],
    pub(crate) ink: [f64; 3],
    /// The type the words are printed in: with serifs or without, bold or not. `None` when the text
    /// layer says it itself (one set in a standard face), or the scan doesn't tell.
    pub(crate) face: Option<(Family, bool, bool)>,
    /// How thick the strokes of the changed words are printed (points), and how thick they are in the face the new
    /// ones are set in (em).
    pub(crate) print: Option<[f64; 2]>,
}

/// Device pixels per point the type is read at: 300 dpi, where a serif's foot is still a few pixels.
const TYPE_SCALE: f32 = 300.0 / 72.0;
/// From this share of feet among the ends of the strokes, type has serifs. At 300 dpi serif pages
/// measured 0.48-0.69 and sans ones up to 0.10; one line alone can be far off, so the lines round
/// it count too, until there are [`ENOUGH_ENDS`].
const SERIF_FROM: f64 = 0.3;
const ENOUGH_ENDS: usize = 150;
/// Fewer ends than this, and the scan doesn't tell.
const LEAST_ENDS: usize = 16;
/// How far from the paragraph (points) the lines may be that tell its type.
const TYPE_REACH: f32 = 90.0;

/// The box `rect` (user space) in view space (points, y down), when it has an area.
fn view_box(info: &PageInfo, rect: [f64; 4]) -> Option<[f32; 4]> {
    let corners =
        [[rect[0], rect[1]], [rect[2], rect[1]], [rect[0], rect[3]], [rect[2], rect[3]]].map(|[x, y]| info.user_to_view(x as f32, y as f32));
    let (x0, x1) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, z), c| (a.min(c[0]), z.max(c[0])));
    let (y0, y1) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, z), c| (a.min(c[1]), z.max(c[1])));
    let found = [x0, y0, x1, y1];
    (found.iter().all(|v| v.is_finite()) && x1 > x0 && y1 > y0).then_some(found)
}

/// The paper's colour, of `ring` (sorted by `luma`): the shade most of it has, so a table rule or a
/// neighbouring letter in it doesn't count. Its median did between lines of small print set tight,
/// where more than half of it is ink and the blur around it: a grey box came over the white page.
fn commonest(ring: &[[f64; 3]], luma: impl Fn(&[f64; 3]) -> f64) -> Option<[f64; 3]> {
    const WIDE: f64 = 0.08;
    let shades: Vec<f64> = ring.iter().map(&luma).collect();
    let end = |from: f64| shades.partition_point(|v| *v <= from + WIDE);
    let (start, stop) = (0..shades.len()).map(|i| (i, end(shades.get(i).copied().unwrap_or(0.0)))).max_by_key(|(i, e)| e - i)?;
    ring.get(start + (stop - start) / 2).copied()
}

/// The type the one-row paragraph `b` is printed in, told from its strokes and, for serifs, those of
/// the lines of `blocks` round it; and whether those had enough letters to go by.
fn face(renderer: &mut PageRenderer, info: &PageInfo, page: usize, b: &TextBlock, blocks: &[TextBlock]) -> Option<((Family, bool, bool), bool)> {
    use pdfcraft_ocr::ink;
    let word = view_box(info, b.rect)?;
    let apart = |r: &[f32; 4]| (r[1] - word[3]).max(word[1] - r[3]).max(0.0);
    let mut near: Vec<(f32, &str, [f32; 4])> = blocks
        .iter()
        .filter(|other| other.invisible && other.rows.len() == 1 && other.rect != b.rect)
        .filter_map(|other| Some((other.text.as_str(), view_box(info, other.rect)?)))
        .map(|(text, r)| (apart(&r), text, r))
        .filter(|(d, ..)| *d <= TYPE_REACH)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let area = near.iter().fold(word, |a, (_, _, r)| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])]);
    let at = |v: f32, max: f32| (v * TYPE_SCALE).clamp(0.0, max * TYPE_SCALE);
    let (x, y) = (at(area[0] - RING, info.width).floor() as u32, at(area[1] - RING, info.height).floor() as u32);
    let (right, bottom) = (at(area[2] + RING, info.width).floor() as u32, at(area[3] + RING, info.height).floor() as u32);
    let (w, h) = (right.checked_sub(x).filter(|w| *w > 0)?, bottom.checked_sub(y).filter(|h| *h > 0)?);
    if w as f32 * h as f32 > MAX_PIXELS {
        return None;
    }
    let shot = renderer.render(RenderRequest { page, scale: TYPE_SCALE, tile: Some(Tile { x, y, w, h }), ..Default::default() });
    let image = pdfcraft_ocr::OcrImage::new(shot.width, shot.height, shot.rgba.to_vec()).ok().filter(|_| shot.error.is_none())?;
    let measure = |r: [f32; 4]| {
        let (x, y) = (x as f32, y as f32);
        ink::measure(&image, [r[0] * TYPE_SCALE - x, r[1] * TYPE_SCALE - y, r[2] * TYPE_SCALE - x, r[3] * TYPE_SCALE - y])
    };
    let own = measure(word)?;
    let bold = ink::is_bold(b.text.trim(), &own);
    // A bold stroke is about as wide as its foot, so bold lines tell little: they only count where
    // no others do. A bold heading follows the text round it. So do figures: those of a sans face have feet of
    // their own (1, 2, 4, 7).
    let (mut regular, mut heavy) = ((0, 0), (0, 0));
    let lines = std::iter::once((b.text.as_str(), word)).chain(near.iter().map(|(_, text, r)| (*text, *r)));
    for (text, r) in lines {
        if regular.0 + regular.1 >= ENOUGH_ENDS {
            break;
        }
        if let Some(found) = measure(r) {
            let (feet, plain) = ink::stroke_ends(&image, &found);
            let tells = text.contains(char::is_alphabetic) && !ink::is_bold(text.trim(), &found);
            let count = if !tells { &mut heavy } else { &mut regular };
            *count = (count.0 + feet, count.1 + plain);
        }
    }
    let sure = regular.0 + regular.1 >= LEAST_ENDS;
    let (feet, plain) = if sure { regular } else { heavy };
    let ends = feet + plain;
    let serif = ends >= LEAST_ENDS && feet as f64 >= ends as f64 * SERIF_FROM;
    let family = if serif { Family::Times } else { Family::Helvetica };
    Some(((family, bold, false), sure))
}

/// Whether `b` is set in type with letters all of one width: by its own letters, or where those don't tell, by the line
/// nearest to it that does.
fn typewritten(renderer: &mut PageRenderer, info: &PageInfo, page: usize, b: &TextBlock, blocks: &[TextBlock]) -> bool {
    let Some(word) = view_box(info, b.rect) else { return false };
    let apart = |r: &[f32; 4]| (r[1] - word[3]).max(word[1] - r[3]).max(0.0) + (r[0] - word[2]).max(word[0] - r[2]).max(0.0);
    let mut near: Vec<(f32, &str, [f32; 4])> = blocks
        .iter()
        .filter(|other| other.invisible && other.rows.len() == 1 && other.rect != b.rect && (other.size / b.size - 1.0).abs() < 0.25)
        .filter_map(|other| Some((other.text.as_str(), view_box(info, other.rect)?)))
        .map(|(text, r)| (apart(&r), text, r))
        .filter(|(away, ..)| *away <= b.size as f32 * 2.0)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    std::iter::once((0.0, b.text.as_str(), word)).chain(near.into_iter().take(4)).find_map(|(_, text, r)| {
        let at = |v: f32, max: f32| (v * TYPE_SCALE).clamp(0.0, max * TYPE_SCALE).floor() as u32;
        let (x, y) = (at(r[0] - 2.0, info.width), at(r[1] - 2.0, info.height));
        let (w, h) = (at(r[2] + 2.0, info.width).checked_sub(x)?, at(r[3] + 2.0, info.height).checked_sub(y)?);
        if w == 0 || h == 0 || w as f32 * h as f32 > MAX_PIXELS {
            return None;
        }
        let shot = renderer.render(RenderRequest { page, scale: TYPE_SCALE, tile: Some(Tile { x, y, w, h }), ..Default::default() });
        let image = pdfcraft_ocr::OcrImage::new(shot.width, shot.height, shot.rgba.to_vec()).ok().filter(|_| shot.error.is_none())?;
        let ink = pdfcraft_ocr::ink::measure(&image, [0.0, 0.0, shot.width as f32, shot.height as f32])?;
        one_width(&image, ink.rect, text)
    }) == Some(true)
}

/// Whether the standard face called `name` leans.
fn leans(name: &str) -> bool {
    name.contains("Oblique") || name.contains("Italic")
}

/// How thick the strokes of `text` are in a standard face, in em, measured as the scan's are ([`stroke`]): figures have
/// more lying strokes than letters, and one number for all made every figure come out bold.
fn own_stroke(text: &str, family: Family, bold: bool, italic: bool) -> Option<f64> {
    let (image, rect) = drawn(text, family.base_font(bold, italic))?;
    Some(f64::from(pdfcraft_ocr::ink::measure(&image, rect)?.stroke / DRAWN_SIZE))
}

/// The size (pixels) [`drawn`] draws at.
const DRAWN_SIZE: f32 = 160.0;

/// `text` drawn in the standard face `name`, and the box of its ink.
fn drawn(text: &str, name: &str) -> Option<(pdfcraft_ocr::OcrImage, [f32; 4])> {
    const SIZE: f32 = DRAWN_SIZE;
    let text: String = text.chars().filter(|c| c.is_ascii() && !c.is_ascii_control()).take(60).collect();
    let shown: String = text.chars().flat_map(|c| ['(', ')', '\\'].contains(&c).then_some('\\').into_iter().chain([c])).collect();
    let (w, h) = ((text.chars().count() as f32 + 1.0) * SIZE * 1.1, SIZE * 1.6);
    let content = format!("BT /F {SIZE} Tf 20 {} Td ({shown}) Tj ET", SIZE * 0.5);
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents 4 0 R /Resources << /Font << /F 5 0 R >> >> >>"),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>"),
    ];
    let (mut pdf, mut offsets) = (b"%PDF-1.4\n".to_vec(), Vec::new());
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    offsets.iter().for_each(|at| pdf.extend(format!("{at:010} 00000 n \n").as_bytes()));
    pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    let shot = PageRenderer::new(Arc::new(pdf), RenderConfig::default()).render(RenderRequest { page: 0, scale: 1.0, ..Default::default() });
    let image = pdfcraft_ocr::OcrImage::new(shot.width, shot.height, shot.rgba.to_vec()).ok().filter(|_| shot.error.is_none())?;
    // Only the letters: a box much taller than them is taken for something else.
    let wide = shot.width as usize;
    let dark = || shot.rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, c)| c[0] < 128).map(|(i, _)| (i % wide, i / wide));
    let (left, right) = (dark().map(|(x, _)| x).min()?, dark().map(|(x, _)| x).max()? + 1);
    let (top, bottom) = (dark().map(|(_, y)| y).min()?, dark().map(|(_, y)| y).max()? + 1);
    Some((image, [left, top, right, bottom].map(|v| v as f32)))
}

/// How much ink there is in each of `N` equal parts of the width of `rect`, less what there is on average.
fn profile(image: &pdfcraft_ocr::OcrImage, rect: [f32; 4]) -> Vec<f64> {
    const N: usize = 240;
    let [left, top, right, bottom] = rect.map(|v| v.max(0.0));
    let ink = |x: f32| (top as i64..bottom as i64).map(|y| 255.0 - f64::from(image.gray(x as i64, y).unwrap_or(255))).sum::<f64>();
    let raw: Vec<f64> = (0..N).map(|n| ink(left + (right - left) * (n as f32 + 0.5) / N as f32)).collect();
    // A letter a little beside where it was drawn is still that letter.
    let soft: Vec<f64> = (0..N).map(|n| raw[n.saturating_sub(2)..(n + 3).min(N)].iter().sum::<f64>()).collect();
    let mean = soft.iter().sum::<f64>() / N as f64;
    soft.iter().map(|v| v - mean).collect()
}

/// How alike two [`profile`]s are: 1 when they are the same.
fn alike(a: &[f64], b: &[f64]) -> f64 {
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let size = (dot(a, a) * dot(b, b)).sqrt();
    if size > 0.0 { dot(a, b) / size } else { 0.0 }
}

/// Whether the word `text` in `rect` of `image` is set in type with letters all of one width, as a typewriter's: where its
/// ink lies fits Courier and no other face. `None` when they fit it about as well as each other.
fn one_width(image: &pdfcraft_ocr::OcrImage, rect: [f32; 4], text: &str) -> Option<bool> {
    const CLEARLY: f64 = 0.15;
    if text.chars().filter(|c| c.is_alphabetic()).count() < 3 {
        return None;
    }
    let seen = profile(image, rect);
    let fits = |name: &str| drawn(text, name).map(|(image, rect)| alike(&seen, &profile(&image, rect)));
    let (typed, other) = (fits("Courier")?, fits("Helvetica")?.max(fits("Times-Roman")?));
    ((typed - other).abs() >= CLEARLY).then_some(typed > other && typed > 0.5)
}

/// `rgba` with its darkest shade made black and its commonest white. The soft edge of a printed stroke counts as ink up to
/// halfway then: on a clean scan every stroke was measured a pixel too thick, and the new word drawn heavier than the old.
fn halfway(mut rgba: Vec<u8>) -> Vec<u8> {
    let mut shades = [0usize; 256];
    rgba.as_chunks::<4>().0.iter().for_each(|c| shades[usize::from(c[1])] += 1);
    let speck = rgba.len() / 4 / 200;
    let mut below = 0;
    let dark = shades.iter().position(|n| {
        below += n;
        below > speck
    });
    let paper = (0..256).max_by_key(|&v| shades[v]);
    if let (Some(dark), Some(paper)) = (dark, paper)
        && paper > dark + 40
    {
        // `ink::measure` takes what is darker than 140 for ink.
        let level = |v: u8| (f64::from(v) - dark as f64) / (paper - dark) as f64 * 280.0;
        for c in rgba.as_chunks_mut::<4>().0 {
            let v = level(c[1]).clamp(0.0, 255.0) as u8;
            *c = [v, v, v, 255];
        }
    }
    rgba
}

/// How many pixels high type is at least where its strokes are measured.
const STROKE_SIZE: f32 = 160.0;

/// How thick the strokes of `b` are printed, in points, across the way it reads.
fn stroke(renderer: &mut PageRenderer, info: &PageInfo, page: usize, b: &TextBlock) -> Option<f64> {
    let word = view_box(info, b.rect)?;
    // Small print is looked at closer: a stroke of four pixels is measured a quarter off.
    let scale = (STROKE_SIZE / b.size.max(1.0) as f32).clamp(TYPE_SCALE, 4.0 * TYPE_SCALE);
    let at = |v: f32, max: f32| (v * scale).clamp(0.0, max * scale).floor() as u32;
    let (x, y) = (at(word[0] - 2.0, info.width), at(word[1] - 2.0, info.height));
    let (w, h) = (at(word[2] + 2.0, info.width).checked_sub(x)?, at(word[3] + 2.0, info.height).checked_sub(y)?);
    if w == 0 || h == 0 || w as f32 * h as f32 > MAX_PIXELS {
        return None;
    }
    let shot = renderer.render(RenderRequest { page, scale, tile: Some(Tile { x, y, w, h }), ..Default::default() });
    if shot.error.is_some() {
        return None;
    }
    let (rise, run) = b.rotation.to_radians().sin_cos();
    let centre = [(b.rect[0] + b.rect[2]) / 2.0, (b.rect[1] + b.rect[3]) / 2.0];
    let [from, to] = [centre, [centre[0] + run, centre[1] + rise]].map(|[x, y]| info.user_to_view_f64(x, y));
    // Runs of ink are measured along a row of pixels: text that runs down is laid on its side.
    let down = (to[1] - from[1]).abs() > (to[0] - from[0]).abs();
    let (wide, high) = (shot.width as usize, shot.height as usize);
    let (w, h, rgba) = if down {
        let pixels = (0..wide).flat_map(|x| (0..high).map(move |y| (y * wide + x) * 4));
        (shot.height, shot.width, pixels.filter_map(|i| shot.rgba.get(i..i + 4)).flatten().copied().collect())
    } else {
        (shot.width, shot.height, shot.rgba.to_vec())
    };
    let image = pdfcraft_ocr::OcrImage::new(w, h, halfway(rgba)).ok()?;
    let found = pdfcraft_ocr::ink::measure(&image, [0.0, 0.0, w as f32, h as f32])?;
    Some(f64::from(found.stroke / scale))
}

/// `b` cut down to the words of it `draft` doesn't have: a blue link at the end of a black line is changed in its own
/// colour. All of it when they can't be told apart.
fn changed_part(cos: &pdfcraft_cos::Document, page: usize, b: &TextBlock, draft: &str) -> TextBlock {
    let kept: std::collections::HashSet<&str> = draft.split_whitespace().collect();
    let lines = pdfcraft_edit::text_lines(cos, page).unwrap_or_default();
    let words: Vec<_> = b.lines.iter().filter_map(|i| lines.get(*i)).filter(|l| l.text.split_whitespace().any(|word| !kept.contains(word))).collect();
    let rect = words.iter().map(|l| l.rect).reduce(|a, r| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])]);
    let (Some(rect), Some(first)) = (rect, words.first()) else { return b.clone() };
    let text = words.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join(" ");
    TextBlock { rect, text, base_font: first.base_font.clone(), size: first.size, ..b.clone() }
}

/// The working file as it is: written out only if the document holds unsaved changes, which
/// it doesn't between edits (each one reopens the file it wrote).
fn bytes_of(cos: &pdfcraft_cos::Document) -> Option<Arc<Vec<u8>>> {
    if cos.is_modified() {
        return Some(Arc::new(pdfcraft_cos::write_incremental(cos, &pdfcraft_cos::SaveOptions::default()).ok()?));
    }
    Some(cos.bytes().clone())
}

/// The ink of invisible paragraph `b` on `page`, lifted off the scan under it at the scan's own
/// resolution. `Some(None)` when no ink shows there; `None` when the page can't be read.
pub(crate) fn lift(cos: &pdfcraft_cos::Document, info: &PageInfo, page: usize, b: &TextBlock) -> Option<Option<crate::edit::LiftedPictures>> {
    let word = view_box(info, b.rect)?;
    // Pixels per point of the scan the word is on: read at that, each pixel is one of the scan's.
    let centre = [(b.rect[0] + b.rect[2]) / 2.0, (b.rect[1] + b.rect[3]) / 2.0];
    let on = |r: [f64; 4]| r[0] <= centre[0] && centre[0] <= r[2] && r[1] <= centre[1] && centre[1] <= r[3];
    let own = pdfcraft_edit::page_images(cos, page).ok()?.iter().rev().find(|i| !i.is_form && i.width > 0 && on(i.rect)).map(|i| {
        let [a, b, ..] = i.matrix;
        f64::from(i.width) / a.hypot(b)
    });
    let scale = own.filter(|s| s.is_finite()).map_or(TYPE_SCALE, |s| s as f32).clamp(0.5, 600.0 / 72.0);
    // The way it reads, clockwise from left to right, as the page is seen.
    let (rise, run) = b.rotation.to_radians().sin_cos();
    let [from, to] = [centre, [centre[0] + run, centre[1] + rise]].map(|[x, y]| info.user_to_view_f64(x, y));
    let turn = (to[1] - from[1]).atan2(to[0] - from[0]).to_degrees() as f32;
    // A signature's loops reach past the box its letters were read in.
    let margin = if crate::scan_ink::runs_down(turn) { word[2] - word[0] } else { word[3] - word[1] } * 0.75;
    let area = [word[0] - margin, word[1] - margin, word[2] + margin, word[3] + margin];
    let pixels = (area[2] - area[0]) * (area[3] - area[1]) * scale * scale;
    let scale = if pixels > MAX_PIXELS { scale * (MAX_PIXELS / pixels).sqrt() } else { scale };
    let at = |v: f32, max: f32| (v * scale).clamp(0.0, max * scale).floor() as u32;
    let (x, y) = (at(area[0], info.width), at(area[1], info.height));
    let (w, h) = (at(area[2], info.width).checked_sub(x).filter(|w| *w > 0)?, at(area[3], info.height).checked_sub(y).filter(|h| *h > 0)?);
    let config = RenderConfig { hide_comments: true, ..RenderConfig::default() };
    let shot = PageRenderer::new(bytes_of(cos)?, config).render(RenderRequest { page, scale, tile: Some(Tile { x, y, w, h }), ..Default::default() });
    if shot.error.is_some() {
        return None;
    }
    let inner = |v: f32, from: u32| (v * scale - from as f32).round().max(0.0) as usize;
    let boxed = |r: [f32; 4]| [inner(r[0], x), inner(r[1], y), inner(r[2], x), inner(r[3], y)];
    // Each word of a scan's text layer has a box of its own.
    let lines = pdfcraft_edit::text_lines(cos, page).unwrap_or_default();
    let words: Vec<_> = b
        .lines
        .iter()
        .filter_map(|i| lines.get(*i))
        .filter(|l| !l.text.trim().is_empty())
        .filter_map(|l| Some(boxed(view_box(info, l.rect)?)))
        .collect();
    let found = crate::scan_ink::lift(&shot.rgba, shot.width as usize, shot.height as usize, scale, turn, boxed(word), &words);
    let Some(found) = found else { return Some(None) };
    let [x0, y0, x1, y1] = found.area;
    let (wide, high) = (u32::try_from(x1 - x0).ok()?, u32::try_from(y1 - y0).ok()?);
    let png = |rgba: &[u8]| crate::export::encode_png(wide, high, rgba).ok().map(Arc::new);
    let user = |px: usize, py: usize| {
        let at = |v: usize, from: u32| (v as f64 + f64::from(from)) / f64::from(scale);
        info.view_to_user_f64(at(px, x), at(py, y))
    };
    let (o, right, up) = (user(x0, y1), user(x1, y1), user(x0, y0));
    let place = [right[0] - o[0], right[1] - o[1], up[0] - o[0], up[1] - o[1], o[0], o[1]];
    Some(Some(crate::edit::LiftedPictures { ink: png(&found.ink)?, cover: png(&found.cover)?, place }))
}

/// The colours and type of invisible paragraph `b` on `page`, or `None` when the paragraph is
/// visible text or the page can't be read.
pub(crate) fn sample(cos: &pdfcraft_cos::Document, info: &PageInfo, page: usize, b: &TextBlock, blocks: &[TextBlock], draft: &str) -> Option<Scan> {
    if !b.invisible {
        return None;
    }
    let whole = b;
    let b = &changed_part(cos, page, b, draft);
    // The word's box in view space (points, y down).
    let [x0, y0, x1, y1] = view_box(info, b.rect)?;
    let area = [x0 - RING, y0 - RING, x1 + RING, y1 + RING];
    let pixels = (area[2] - area[0]) * (area[3] - area[1]) * SCALE * SCALE;
    let scale = if pixels > MAX_PIXELS { SCALE * (MAX_PIXELS / pixels).sqrt() } else { SCALE };
    let (page_w, page_h) = (info.width * scale, info.height * scale);
    let clamp = |v: f32, max: f32| v.clamp(0.0, max.max(0.0)).floor() as u32;
    let (tx0, ty0) = (clamp(area[0] * scale, page_w), clamp(area[1] * scale, page_h));
    let (tx1, ty1) = (clamp(area[2] * scale, page_w), clamp(area[3] * scale, page_h));
    if tx1 <= tx0 || ty1 <= ty0 {
        return None;
    }
    let tile = Tile { x: tx0, y: ty0, w: tx1 - tx0, h: ty1 - ty0 };
    let bytes = bytes_of(cos)?;
    // The document's true colours, whatever the reading colours are set to.
    let mut renderer = PageRenderer::new(bytes, RenderConfig::default());
    let shot = renderer.render(RenderRequest { page, scale, tile: Some(tile), ..Default::default() });
    if shot.error.is_some() {
        return None;
    }
    let pad = ((y1 - y0) * 0.1).clamp(0.5, 2.0);
    let (mut paper, mut ink) = (Vec::new(), Vec::new());
    for (i, px) in shot.rgba.as_chunks::<4>().0.iter().enumerate() {
        let (col, row) = (i % shot.width.max(1) as usize, i / shot.width.max(1) as usize);
        let x = (tx0 as f32 + col as f32 + 0.5) / scale;
        let y = (ty0 as f32 + row as f32 + 0.5) / scale;
        let rgb = [px[0], px[1], px[2]].map(|c| f64::from(c) / 255.0);
        if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
            ink.push(rgb);
        } else if x < x0 - pad || x > x1 + pad || y < y0 - pad || y > y1 + pad {
            paper.push(rgb);
        }
    }
    let luma = |c: &[f64; 3]| 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
    let by_luma = |a: &[f64; 3], b: &[f64; 3]| luma(a).total_cmp(&luma(b));
    paper.sort_by(by_luma);
    ink.sort_by(by_luma);
    let paper = commonest(&paper, luma).unwrap_or([1.0; 3]);
    // The ink is the colour of the strokes' core: the pixels within a quarter of the way from the
    // darkest (all but a speck's worth) to the paper. A fixed share of the box's darkest pixels
    // took in the letters' soft edges wherever they fill little of it (thin, spaced capitals),
    // and the new word came out lighter than the old. A box without any is printed in black.
    let darkest = ink.get(ink.len() / 200).map_or(0.0, luma);
    let core_to = darkest + (luma(&paper) - darkest) * CORE;
    let core: Vec<&[f64; 3]> = ink.iter().take_while(|c| luma(c) <= core_to).collect();
    let ink = if core.is_empty() {
        [0.0; 3]
    } else {
        let sum = core.iter().fold([0.0; 3], |s, c| [s[0] + c[0], s[1] + c[1], s[2] + c[2]]);
        sum.map(|v| v / core.len() as f64)
    };
    let ink = if luma(&paper) - luma(&ink) < 0.25 { [0.0; 3] } else { ink };
    let standard = ["Helvetica", "Times", "Courier"].iter().any(|name| b.base_font.starts_with(name));
    // A scanner's own layer puts a line of figures in Times among lines it has in Helvetica: of those the
    // scan is asked as well, as far as the letters round them tell.
    let figures =
        b.text.contains(char::is_numeric) && !b.text.contains(char::is_alphabetic) && ["Helvetica", "Times-Roman"].contains(&b.base_font.as_str());
    let face = if (standard && !figures) || b.rows.len() != 1 {
        None
    } else {
        face(&mut renderer, info, page, whole, blocks).filter(|(_, sure)| *sure || !standard).map(|(face, _)| face)
    };
    let face = if !b.base_font.starts_with("Courier") && b.rotation.abs() < 1.0 && typewritten(&mut renderer, info, page, b, blocks) {
        Some((Family::Courier, face.map_or(false, |(_, bold, _)| bold), false))
    } else {
        face
    };
    let printed = stroke(&mut renderer, info, page, b);
    let layer = (if b.base_font.starts_with("Times") { Family::Times } else { Family::Helvetica }, b.base_font.contains("Bold"), leans(&b.base_font));
    let own = |(family, bold, italic)| own_stroke(&b.text, family, bold, italic);
    let (mut face, mut print) = (face, None);
    if let Some(printed) = printed.filter(|_| !b.base_font.starts_with("Courier")) {
        let (family, bold, italic) = face.unwrap_or(layer);
        // A word of few letters tells its weight badly: among others in the other weight it is as they are, when its
        // strokes are nearer to those.
        let set = own((family, bold, italic));
        if let Some((set, other)) = set.zip(own((family, !bold, italic)))
            && whole.bold != bold
            && (printed - other * b.size).abs() < (printed - set * b.size).abs()
        {
            face = Some((family, !bold, italic));
            print = Some([printed, other]);
        } else {
            print = set.map(|set| [printed, set]);
        }
    }
    Some(Scan { paper, ink, face, print })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Between lines of small print more of what is round a word is ink and blur than paper.
    #[test]
    fn the_paper_is_the_commonest_shade_round_a_word() {
        let grey = |v: f64| [v; 3];
        let mut ring: Vec<[f64; 3]> = (0..60).map(|n| grey(f64::from(n) / 62.0)).collect();
        ring.extend([grey(1.0); 40]);
        assert_eq!(commonest(&ring, |c| c[0]), Some(grey(1.0)), "the median is a grey");
        let mut dark = vec![grey(0.1); 40];
        dark.extend((0..60).map(|n| grey(0.2 + f64::from(n) / 80.0)));
        assert_eq!(commonest(&dark, |c| c[0]), Some(grey(0.1)), "white letters on dark paper");
        assert_eq!(commonest(&[], |c| c[0]), None);
    }
}
