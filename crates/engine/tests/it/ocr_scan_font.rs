//! The look of a replaced word on a scan: an OCR layer knows the words and whether they are bold,
//! not their typeface or how far apart their letters stand. A sign is drawn as a PDF (a letter-
//! spaced serif name and a plain sans word), rendered at 300 dpi into a scan, read by the OCR
//! models and edited as the app edits it. A replacement takes a serif face where the scan's letters
//! have serifs, and the scan's letter spacing rather than letters stretched to the old width.
//! Needs the OCR models; skipped without them. Synthetic sign only.

use pdfcraft_engine::ocr::{Models, OcrSettings};
use pdfcraft_engine::{Edit, Session, export};
use pdfcraft_render::{PageRenderer, RenderRequest};

const W: f64 = 420.0;
const H: f64 = 120.0;
const SCALE: f64 = 300.0 / 72.0;
/// The name's paint: a dark teal, as on the hull.
const NAME_INK: [f64; 3] = [0.03, 0.18, 0.19];
/// The name: Times-Roman, letter-spaced (Tc) as on a boat's hull.
const NAME: &str = "TOUCAN";
const NAME_SIZE: f64 = 20.0;
const NAME_SPACING: f64 = 6.0;
/// The plain word: Helvetica, no extra spacing.
const WORD: &str = "HOLDER";

fn sign_pdf() -> Vec<u8> {
    let content = format!(
        "BT {r} {g} {b} rg /T {NAME_SIZE} Tf {NAME_SPACING} Tc 40 70 Td ({NAME}) Tj ET\n0 g\n\
         BT /H 20 Tf 0 Tc 40 25 Td ({WORD}) Tj ET\n",
        r = NAME_INK[0],
        g = NAME_INK[1],
        b = NAME_INK[2],
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Contents 4 0 R /Resources << /Font << /T 5 0 R /H 6 0 R >> >> >>"),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman /Encoding /WinAnsiEncoding >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_owned(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for at in offsets {
        pdf.extend(format!("{at:010} 00000 n \n").as_bytes());
    }
    pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    pdf
}

/// The sign as a 300 dpi scan with its OCR text layer, or `None` without the OCR models.
fn scanned_sign() -> Option<(Session, pdfcraft_engine::DocId)> {
    if Models::find().is_none() {
        eprintln!("skipped: OCR models not installed");
        return None;
    }
    let mut viewer = Session::new();
    let sign = viewer.open("sign.pdf", None, std::sync::Arc::new(sign_pdf()), None).unwrap();
    let drawn = PageRenderer::new(viewer.get(sign).unwrap().bytes.clone(), Default::default()).render(RenderRequest {
        page: 0,
        scale: SCALE as f32,
        ..Default::default()
    });
    assert!(drawn.error.is_none(), "{:?}", drawn.error);
    let look = super::ocr_scan_edit::scanned_look(drawn.width, drawn.height, &drawn.rgba);
    let png = export::encode_png(drawn.width, drawn.height, &look).unwrap();
    let mut s = Session::new();
    let scan = s.create_from_images(&[("sign.png".into(), png)]).unwrap();
    let id = s.open("scan.pdf", None, scan, None).unwrap();
    s.recognize_text(id, &[], OcrSettings { dpi: 300.0, ..Default::default() }).unwrap();
    Some((s, id))
}

fn block(s: &Session, id: pdfcraft_engine::DocId, text: &str) -> usize {
    let blocks = s.get(id).unwrap().text_blocks(0);
    blocks.iter().position(|b| b.text == text).unwrap_or_else(|| panic!("{text} not read: {:?}", blocks.iter().map(|b| &b.text).collect::<Vec<_>>()))
}

/// The drawn line holding `text`: its font, its box in the sign's points and its size in points.
fn drawn(s: &Session, id: pdfcraft_engine::DocId, text: &str) -> (String, [f64; 4], f64) {
    let line = s.get(id).unwrap().text_lines(0).into_iter().find(|l| l.text.contains(text)).unwrap_or_else(|| panic!("{text} is not drawn"));
    (line.base_font.clone(), line.rect.map(|v| v / SCALE), line.size / SCALE)
}

#[test]
fn a_serif_name_is_replaced_in_a_serif_face_with_its_letter_spacing() {
    let Some((mut s, id)) = scanned_sign() else { return };
    let b = block(&s, id, NAME);
    let old = s.get(id).unwrap().text_blocks(0)[b].rect.map(|v| v / SCALE);
    s.apply(id, Edit::EditTextBlock { page: 0, block: b, text: "TOUSAN".into(), style: Default::default() }).unwrap();
    let (font, rect, size) = drawn(&s, id, "TOUSAN");
    if let Ok(dir) = std::env::var("OCR_FONT_DUMP") {
        std::fs::write(format!("{dir}/after.pdf"), s.get(id).unwrap().bytes.as_ref()).unwrap();
        std::fs::write(format!("{dir}/sign.pdf"), sign_pdf()).unwrap();
    }
    assert!(font.contains("Times"), "the scan's letters have serifs, so the new word does too: {font}");
    // Spaced, not stretched: the letters keep Times's proportions at the scan's size, so the word
    // is as wide as the name only with the space between them.
    assert!((size - NAME_SIZE).abs() < NAME_SIZE * 0.1, "the scan's size: {size}");
    let plain = pdfcraft_fonts::Std14::TimesRoman.text_width("TOUSAN", size);
    let (w_old, w_new) = (old[2] - old[0], rect[2] - rect[0]);
    assert!((w_new - w_old).abs() < w_old * 0.12, "as wide as the name it replaces: {w_new} vs {w_old}");
    assert!(w_new > plain * 1.2, "with the scan's spacing: {w_new} vs {plain} set close");
}

/// The replacement takes the colour of the letters' strokes, not of their soft edges: thin,
/// spaced letters fill little of their box, and an average over its darkest eighth took in the
/// blur around them, so the new word came out lighter than the name (a boat's dark teal as grey).
#[test]
fn a_thin_spaced_name_keeps_its_ink_colour() {
    let Some((mut s, id)) = scanned_sign() else { return };
    let b = block(&s, id, NAME);
    s.apply(id, Edit::EditTextBlock { page: 0, block: b, text: "TOUSAN".into(), style: Default::default() }).unwrap();
    let line = s.get(id).unwrap().text_lines(0).into_iter().find(|l| l.text.contains("TOUSAN")).unwrap();
    // The scan is grey (`scanned_look` averages the channels and dims by 0.98) and blurred: the
    // strokes' core keeps the paint's grey.
    let grey = NAME_INK.iter().sum::<f64>() / 3.0 * 0.98;
    let off = line.color.iter().map(|c| (c - grey).abs()).fold(0.0, f64::max);
    assert!(off < 0.08, "the name's ink is grey {grey:.3}, drawn in {:?}", line.color);
}

#[test]
fn a_sans_word_stays_in_a_sans_face() {
    let Some((mut s, id)) = scanned_sign() else { return };
    let b = block(&s, id, WORD);
    s.apply(id, Edit::EditTextBlock { page: 0, block: b, text: "HOLDEN".into(), style: Default::default() }).unwrap();
    let (font, rect, size) = drawn(&s, id, "HOLDEN");
    assert!(font.contains("Helvetica"), "{font}");
    let plain = pdfcraft_fonts::Std14::Helvetica.text_width("HOLDEN", size);
    assert!((rect[2] - rect[0] - plain).abs() < plain * 0.1, "set close, as on the scan: {} vs {plain}", rect[2] - rect[0]);
}

/// Words of every kind of letter in the four faces of the text layer, scanned at 300 and 150 dpi:
/// none in Helvetica reads as serif type. Nearly every regular one did (the bottoms of a d and an e
/// passed for feet), so an edit of a plain form came back in Times. A word in Times whose feet the
/// blur leaves unclear is set in Helvetica, as before; a good share is known.
#[test]
fn sans_words_have_no_serifs_and_serif_words_do() {
    use pdfcraft_ocr::{OcrImage, ink};
    let words = [
        "Holder",
        "Policy",
        "holder",
        "City",
        "address",
        "included",
        "Bonaire",
        "Vessel",
        "Premium",
        "deductible",
        "geboren",
        "Nederland",
        "HOLDER",
        "COMPANY",
        "DIVING",
        "TOUCAN",
        "ALUMINIUM",
        "Insured",
        "vehicle",
        "Amount",
    ];
    let (mut wrong_sans, mut missed_serif, mut serif_words) = (Vec::new(), Vec::new(), 0);
    for (font, serif) in [("Helvetica", false), ("Helvetica-Bold", false), ("Times-Roman", true), ("Times-Bold", true)] {
        for (size, dpi) in [(11.0, 300.0), (12.0, 200.0), (24.0, 150.0)] {
            for word in words {
                let content = format!("BT /F {size} Tf 20 20 Td ({word}) Tj ET");
                let pdf = one_font_pdf(font, &content);
                let page = PageRenderer::new(std::sync::Arc::new(pdf), Default::default()).render(RenderRequest {
                    page: 0,
                    scale: (dpi / 72.0) as f32,
                    ..Default::default()
                });
                let scan = super::ocr_scan_edit::scanned_look(page.width, page.height, &page.rgba);
                let image = OcrImage::new(page.width, page.height, scan).unwrap();
                // The word's box, a little padded, as the detector gives it.
                let dark = |x: u32, y: u32| image.gray(i64::from(x), i64::from(y)).is_some_and(|g| g < 140);
                let ys: Vec<u32> = (0..page.height).filter(|&y| (0..page.width).any(|x| dark(x, y))).collect();
                let xs: Vec<u32> = (0..page.width).filter(|&x| (0..page.height).any(|y| dark(x, y))).collect();
                let boxed = [xs[0] as f32 - 3.0, ys[0] as f32 - 3.0, xs[xs.len() - 1] as f32 + 4.0, ys[ys.len() - 1] as f32 + 4.0];
                let found = ink::measure(&image, boxed).unwrap_or_else(|| panic!("{word} not found"));
                let read = ink::is_serif(&image, &found);
                if serif {
                    serif_words += 1;
                }
                if read && !serif {
                    wrong_sans.push(format!("{word} {font} {size}@{dpi}"));
                }
                if !read && serif {
                    missed_serif.push(format!("{word} {font} {size}@{dpi}"));
                }
            }
        }
    }
    eprintln!("sans read as serif: {wrong_sans:?}\nserif missed ({} of {serif_words}): {missed_serif:?}", missed_serif.len());
    assert!(wrong_sans.is_empty(), "sans words read as serif: {wrong_sans:?}");
    assert!(missed_serif.len() * 10 <= serif_words * 6, "serif words missed: {} of {serif_words}: {missed_serif:?}", missed_serif.len());
}

/// Words in the upright and the leaning faces, scanned: no upright one reads as italics, most leaning ones do.
#[test]
fn leaning_words_are_italics_and_upright_ones_are_not() {
    use pdfcraft_ocr::{OcrImage, ink};
    let words = ["Lantern", "meadow", "HARBOUR", "Number", "village", "Winter", "AVENUE", "quarter", "Yellow", "million"];
    let (mut wrong, mut missed, mut leaning) = (Vec::new(), Vec::new(), 0);
    for (font, italic) in [
        ("Helvetica", false),
        ("Helvetica-Bold", false),
        ("Times-Roman", false),
        ("Times-Bold", false),
        ("Helvetica-Oblique", true),
        ("Helvetica-BoldOblique", true),
        ("Times-Italic", true),
        ("Times-BoldItalic", true),
    ] {
        for (size, dpi) in [(11.0, 300.0), (24.0, 150.0)] {
            for word in words {
                let pdf = one_font_pdf(font, &format!("BT /F {size} Tf 20 20 Td ({word}) Tj ET"));
                let request = RenderRequest { page: 0, scale: (dpi / 72.0) as f32, ..Default::default() };
                let page = PageRenderer::new(std::sync::Arc::new(pdf), Default::default()).render(request);
                let scan = super::ocr_scan_edit::scanned_look(page.width, page.height, &page.rgba);
                let image = OcrImage::new(page.width, page.height, scan).unwrap();
                let dark = |x: u32, y: u32| image.gray(i64::from(x), i64::from(y)).is_some_and(|g| g < 140);
                let ys: Vec<u32> = (0..page.height).filter(|&y| (0..page.width).any(|x| dark(x, y))).collect();
                let xs: Vec<u32> = (0..page.width).filter(|&x| (0..page.height).any(|y| dark(x, y))).collect();
                let boxed = [xs[0] as f32 - 3.0, ys[0] as f32 - 3.0, xs[xs.len() - 1] as f32 + 4.0, ys[ys.len() - 1] as f32 + 4.0];
                let found = ink::measure(&image, boxed).unwrap_or_else(|| panic!("{word} not found"));
                leaning += usize::from(italic);
                if ink::italics(&image, &[(found, word)]) != [italic] {
                    if italic { &mut missed } else { &mut wrong }.push(format!("{word} {font} {size}@{dpi}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "upright words read as italics: {wrong:?}");
    assert!(missed.len() * 5 <= leaning, "italics missed, {} of {leaning}: {missed:?}", missed.len());
}

/// One line of text in the standard font `font` on a small page.
fn one_font_pdf(font: &str, content: &str) -> Vec<u8> {
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 260 60] /Contents 4 0 R /Resources << /Font << /F 5 0 R >> >> >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>"),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for at in offsets {
        pdf.extend(format!("{at:010} 00000 n \n").as_bytes());
    }
    pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    pdf
}
