//! Replacing words on a real scan, end to end: a form is drawn as a PDF, rendered at 300 dpi into
//! a scan, read by the OCR models and edited as the app edits it (`Edit::EditTextBlock` with its
//! default style, which covers the scanned words in the paper's colour). What must hold after an
//! edit: the table's rules are whole, no ink of a replaced word is left, bold stays bold, and the
//! words after a much shorter replacement close up. Needs the OCR models (`cargo xtask models`);
//! skipped without them. Synthetic form only: no real document goes into these tests.

use pdfcraft_engine::ocr::{Models, OcrSettings};
use pdfcraft_engine::{Edit, Session, export};
use pdfcraft_render::{PageRenderer, RenderRequest};

/// Page size in points.
const W: f64 = 420.0;
const H: f64 = 160.0;
/// The form's value row: its baseline, the rule under it and the column rule beside it (points,
/// y up). The rule sits 3.5 pt under the capitals, the column rule 2 pt after the last word.
const ROW: f64 = 112.0;
const RULE_Y: f64 = 108.5;
const VALUE_X: f64 = 120.0;
const VALUE: &str = "NORTHWIND TRADING COMPANY B.V.";
const VALUE_SIZE: f64 = 12.0;
/// The scan's resolution, 300 dpi, in pixels per point of the form. The scan's page is as many
/// points wide as the image has pixels, so a point of the scan's page is a pixel of the scan, and
/// a position on the form is `SCALE` times as far on the scan.
const SCALE: f64 = 300.0 / 72.0;

/// The width of `text` in Helvetica-Bold at `size`.
fn bold_width(text: &str, size: f64) -> f64 {
    pdfcraft_fonts::Std14::HelveticaBold.text_width(text, size)
}

/// Where the column rule stands: 2 pt after the value.
fn column_x() -> f64 {
    VALUE_X + bold_width(VALUE, VALUE_SIZE) + 2.0
}

/// A one-page PDF of the form, written by hand: a frame, a rule under the value row, a column rule
/// beside it, a regular label and a bold value, and a second row below.
fn form_pdf() -> Vec<u8> {
    let col = column_x();
    let content = format!(
        "1.2 w 10 10 {fw} {fh} re S\n\
         10 {RULE_Y} m {right} {RULE_Y} l S\n\
         {col} 10 m {col} 150 l S\n\
         BT /R 11 Tf 20 {ROW} Td (Holder) Tj ET\n\
         BT /B {VALUE_SIZE} Tf {VALUE_X} {ROW} Td ({VALUE}) Tj ET\n\
         BT /R 11 Tf 20 88 Td (City) Tj ET\n\
         BT /B {VALUE_SIZE} Tf {VALUE_X} 88 Td (SPRINGFIELD) Tj ET\n",
        fw = W - 20.0,
        fh = H - 20.0,
        right = W - 10.0,
    );
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Contents 4 0 R \
             /Resources << /Font << /R 5 0 R /B 6 0 R >> >> >>"
        ),
        format!("<< /Length {} >>\nstream\n{content}endstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_owned(),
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

/// `rgba` as a scanner gives it back: a little soft (a 3 × 3 blur) and speckled (a fixed noise, so
/// every run reads the same scan), as the letters' edges are on a real scan.
pub(crate) fn scanned_look(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let grey: Vec<f32> = rgba.chunks(4).map(|p| (f32::from(p[0]) + f32::from(p[1]) + f32::from(p[2])) / 3.0).collect();
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for (dx, dy) in [(-1i64, -1i64), (0, -1), (1, -1), (-1, 0), (0, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (sx, sy) = ((x as i64 + dx).clamp(0, w as i64 - 1) as usize, (y as i64 + dy).clamp(0, h as i64 - 1) as usize);
                sum += grey[sy * w + sx];
            }
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let noise = if seed.is_multiple_of(500) { -40.0 } else { 0.0 };
            let v = (sum / 9.0 * 0.98 + noise).clamp(0.0, 255.0) as u8;
            out.extend([v, v, v, 255]);
        }
    }
    out
}

/// The form as a 300 dpi scan with its OCR text layer, or `None` without the OCR models.
fn scanned_form() -> Option<(Session, pdfcraft_engine::DocId)> {
    if Models::find().is_none() {
        eprintln!("skipped: OCR models not installed");
        return None;
    }
    let mut viewer = Session::new();
    let form = viewer.open("form.pdf", None, std::sync::Arc::new(form_pdf()), None).unwrap();
    let drawn = PageRenderer::new(viewer.get(form).unwrap().bytes.clone(), Default::default()).render(RenderRequest {
        page: 0,
        scale: SCALE as f32,
        ..Default::default()
    });
    assert!(drawn.error.is_none(), "{:?}", drawn.error);
    let png = export::encode_png(drawn.width, drawn.height, &scanned_look(drawn.width, drawn.height, &drawn.rgba)).unwrap();
    let mut s = Session::new();
    let scan = s.create_from_images(&[("form.png".into(), png)]).unwrap();
    let id = s.open("scan.pdf", None, scan, None).unwrap();
    // Reads the scan and adds its text layer.
    s.recognize_text(id, &[], OcrSettings { dpi: 300.0, ..Default::default() }).unwrap();
    Some((s, id))
}

/// The scan's page at its own resolution (a pixel per point of the scan): width, height and RGBA.
fn render(s: &Session, id: pdfcraft_engine::DocId) -> (u32, u32, Vec<u8>) {
    let out =
        PageRenderer::new(s.get(id).unwrap().bytes.clone(), Default::default()).render(RenderRequest { page: 0, scale: 1.0, ..Default::default() });
    assert!(out.error.is_none(), "{:?}", out.error);
    assert_eq!(out.width, (W * SCALE).round() as u32, "the scan's page is its pixels");
    (out.width, out.height, out.rgba.to_vec())
}

/// The text lines on the scan's page, with their boxes in the form's points.
fn lines(s: &Session, id: pdfcraft_engine::DocId) -> Vec<(String, String, [f64; 4])> {
    s.get(id).unwrap().text_lines(0).into_iter().map(|l| (l.text, l.base_font, l.rect.map(|v| v / SCALE))).collect()
}

/// How many pixels in the box `[x0, y0, x1, y1]` (points, y up) are dark.
fn dark(page: &(u32, u32, Vec<u8>), [x0, y0, x1, y1]: [f64; 4]) -> usize {
    let (w, h, rgba) = page;
    let px = |v: f64| (v * SCALE).round().max(0.0) as u32;
    let (left, right) = (px(x0), px(x1).min(*w));
    let (top, bottom) = (px(H - y1), px(H - y0).min(*h));
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let i = ((y * w + x) * 4) as usize;
            rgba[i..i + 3].iter().all(|v| *v < 110)
        })
        .count()
}

/// The paragraph whose text starts with `start`.
fn block_starting(s: &Session, id: pdfcraft_engine::DocId, start: &str) -> usize {
    let blocks = s.get(id).unwrap().text_blocks(0);
    blocks
        .iter()
        .position(|b| b.text.starts_with(start))
        .unwrap_or_else(|| panic!("no paragraph starts with {start:?}: {:?}", blocks.iter().map(|b| &b.text).collect::<Vec<_>>()))
}

/// The rule under the value row and the column rule beside it, as boxes to count ink in.
fn rules() -> [[f64; 4]; 2] {
    let col = column_x();
    [[VALUE_X, RULE_Y - 0.6, col - 1.0, RULE_Y + 0.6], [col - 0.6, RULE_Y + 2.0, col + 0.6, ROW + 12.0]]
}

#[test]
fn a_rule_beside_a_word_is_no_word() {
    let Some((s, id)) = scanned_form() else { return };
    let text = &s.get(id).unwrap().text_blocks(0)[block_starting(&s, id, "NORTHWIND")].text;
    assert_eq!(text.trim(), VALUE, "the column rule is not read into the phrase");
}

#[test]
fn a_much_shorter_name_closes_up_and_leaves_the_rules_whole() {
    let Some((mut s, id)) = scanned_form() else { return };
    let before = render(&s, id);
    let rule_ink = rules().map(|r| dark(&before, r));
    assert!(rule_ink.iter().all(|n| *n > 20), "the rules show on the scan: {rule_ink:?}");

    let block = block_starting(&s, id, "NORTHWIND");
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: "ACME B.V.".into(), style: Default::default() }).unwrap();
    let after = render(&s, id);

    assert_eq!(rules().map(|r| dark(&after, r)), rule_ink, "the rules are as whole as before");
    // The new text is set bold and ends well before where the long name ended; after it, up to the
    // column rule, nothing of the scanned words is left.
    let lines = lines(&s, id);
    let acme = lines.iter().find(|l| l.0.contains("ACME")).expect("ACME is drawn");
    assert_eq!(acme.1, "Helvetica-Bold", "bold stays bold");
    let end = lines.iter().filter(|l| l.0.contains("ACME") || l.0.contains("B.V.")).map(|l| l.2[2]).fold(0.0, f64::max);
    assert!(end < VALUE_X + bold_width("ACME B.V.", VALUE_SIZE) + 15.0, "B.V. closes up after ACME: the line ends at {end}");
    let left_over = dark(&after, [end + 2.0, ROW - 1.0, column_x() - 2.0, ROW + 10.0]);
    assert_eq!(left_over, 0, "no ink of the replaced words is left after the new text");
}

#[test]
fn a_replaced_word_leaves_no_trace_of_its_first_letter() {
    let Some((mut s, id)) = scanned_form() else { return };
    let block = block_starting(&s, id, "NORTHWIND");
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: "SOUTHWIND TRADING COMPANY B.V.".into(), style: Default::default() }).unwrap();
    let after = render(&s, id);
    // The scanned N's stem stood in the first point of the value; the new S starts there too, so
    // only the strip just before the value is checked: it held the N's left edge and nothing else.
    assert_eq!(dark(&after, [VALUE_X - 2.5, ROW - 1.0, VALUE_X - 0.3, ROW + 10.0]), 0, "no stem of the old N is left");
    let lines = lines(&s, id);
    let south = lines.iter().find(|l| l.0.contains("SOUTHWIND")).expect("SOUTHWIND is drawn");
    assert_eq!(south.1, "Helvetica-Bold");
    assert!(lines.iter().any(|l| l.0.contains("TRADING")), "the words it doesn't change stay");
}

#[test]
fn a_word_a_letter_shorter_keeps_the_words_after_it_in_place() {
    let Some((mut s, id)) = scanned_form() else { return };
    let block = block_starting(&s, id, "NORTHWIND");
    let company = |s: &Session| lines(s, id).iter().find(|l| l.0.contains("COMPANY")).map(|l| l.2[0]).expect("COMPANY is there");
    let was = company(&s);
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: "NORTHWIND TRADIN COMPANY B.V.".into(), style: Default::default() }).unwrap();
    assert!((company(&s) - was).abs() < 0.5, "COMPANY stays where the scan has it: {was} → {}", company(&s));
}

#[test]
fn a_word_three_letters_shorter_takes_the_words_after_it_along() {
    let Some((mut s, id)) = scanned_form() else { return };
    let block = block_starting(&s, id, "NORTHWIND");
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: "NORTHWIND TRADE COMPANY B.V.".into(), style: Default::default() }).unwrap();
    let lines = lines(&s, id);
    let at = |word: &str| lines.iter().find(|l| l.0.contains(word)).map(|l| l.2).unwrap_or_else(|| panic!("{word} is there: {lines:?}"));
    let (trade, company) = (at("TRADE"), at("COMPANY"));
    assert!(company[0] - trade[2] < VALUE_SIZE * 0.6, "COMPANY follows TRADE at a word's space: {trade:?} {company:?}");
    let after = render(&s, id);
    assert!(rules().map(|r| dark(&after, r)).iter().all(|n| *n > 20), "the rules stay");
    let end = lines.iter().filter(|l| ["TRADE", "COMPANY", "B.V."].iter().any(|w| l.0.contains(w))).map(|l| l.2[2]).fold(0.0, f64::max);
    assert_eq!(dark(&after, [end + 2.0, ROW - 1.0, column_x() - 2.0, ROW + 10.0]), 0, "nothing is left where the line used to end");
}

#[test]
fn one_word_for_the_whole_name_is_set_bold_at_its_own_width() {
    let Some((mut s, id)) = scanned_form() else { return };
    let block = block_starting(&s, id, "NORTHWIND");
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: "CONTOSO".into(), style: Default::default() }).unwrap();
    let after = render(&s, id);
    let lines = lines(&s, id);
    let word = lines.iter().find(|l| l.0.contains("CONTOSO")).expect("CONTOSO is drawn");
    assert_eq!(word.1, "Helvetica-Bold", "bold stays bold");
    let w = word.2[2] - word.2[0];
    let want = bold_width("CONTOSO", VALUE_SIZE);
    assert!((w - want).abs() < want * 0.1, "CONTOSO is set at its own width: {w} vs {want}");
    let left_over = dark(&after, [word.2[2] + 2.0, ROW - 1.0, column_x() - 2.0, ROW + 10.0]);
    assert_eq!(left_over, 0, "no ink of the old name is left after the new word");
}

#[test]
#[ignore = "schrijft proefbestanden voor handmatig testen"]
fn zz_write_proefscan() {
    let Some((s, id)) = scanned_form() else { return };
    let dir = std::env::var("PROEF_DIR").unwrap();
    let mut viewer = Session::new();
    let form = viewer.open("form.pdf", None, std::sync::Arc::new(form_pdf()), None).unwrap();
    let drawn = PageRenderer::new(viewer.get(form).unwrap().bytes.clone(), Default::default()).render(RenderRequest {
        page: 0,
        scale: SCALE as f32,
        ..Default::default()
    });
    let png = export::encode_png(drawn.width, drawn.height, &scanned_look(drawn.width, drawn.height, &drawn.rgba)).unwrap();
    let scan = Session::new().create_from_images(&[("form.png".into(), png)]).unwrap();
    std::fs::write(format!("{dir}/proefscan.pdf"), &*scan).unwrap();
    std::fs::write(format!("{dir}/proefscan-ocr.pdf"), &*s.save_full_bytes(id).unwrap()).unwrap();
}

#[test]
fn a_moved_scanned_word_leaves_its_place_and_shows_where_it_went() {
    let Some((mut s, id)) = scanned_form() else { return };
    let before = render(&s, id);
    let block = block_starting(&s, id, "Holder");
    let old = lines(&s, id).into_iter().find(|l| l.0.contains("Holder")).expect("Holder is read").2;
    let ink_before = dark(&before, old);
    assert!(ink_before > 20, "the scan shows Holder: {ink_before}");
    // 40 points down on the form; the scan page has a unit per pixel.
    let offset = [0.0, -40.0];
    let in_user = [offset[0] * SCALE, offset[1] * SCALE];
    s.apply(
        id,
        Edit::MoveObjects {
            page: 0,
            objects: vec![pdfcraft_edit::ObjectTarget { kind: pdfcraft_engine::ObjectKind::Text, index: block }],
            offset: in_user,
        },
    )
    .unwrap();
    let after = render(&s, id);
    // The row's rule runs just under the word; above it nothing of Holder is left.
    assert_eq!(dark(&after, [old[0], old[1] + 1.5, old[2], old[3]]), 0, "nothing of Holder is left where it was");
    let new = [old[0] + offset[0], old[1] + offset[1], old[2] + offset[0], old[3] + offset[1]];
    assert!(dark(&after, new) > ink_before / 3, "Holder shows where it was moved to");
    let moved = lines(&s, id).into_iter().find(|l| l.0.contains("Holder")).expect("Holder is still text");
    assert!((moved.2[1] - new[1]).abs() < 3.0, "the text moved along: {:?} vs {new:?}", moved.2);
}

#[test]
fn two_scanned_words_moved_together_both_go() {
    let Some((mut s, id)) = scanned_form() else { return };
    let text = pdfcraft_engine::ObjectKind::Text;
    let holder = block_starting(&s, id, "Holder");
    let city = block_starting(&s, id, "City");
    let at = |s: &Session, w: &str| lines(s, id).into_iter().find(|l| l.0.contains(w)).unwrap().2;
    let (h0, c0) = (at(&s, "Holder"), at(&s, "City"));
    let objects = vec![pdfcraft_edit::ObjectTarget { kind: text, index: holder }, pdfcraft_edit::ObjectTarget { kind: text, index: city }];
    s.apply(id, Edit::MoveObjects { page: 0, objects, offset: [30.0 * SCALE, 0.0] }).unwrap();
    let after = render(&s, id);
    for (word, was) in [("Holder", h0), ("City", c0)] {
        let now = at(&s, word);
        assert!((now[0] - (was[0] + 30.0)).abs() < 1.0, "{word} moved 30 points right: {was:?} → {now:?}");
        assert_eq!(dark(&after, [was[0], was[1] + 1.5, (was[2]).min(was[0] + 28.0), was[3] - 0.5]), 0, "nothing of {word} is left");
    }
}

/// After one scanned word was replaced, another still moves and leaves nothing behind.
#[test]
fn a_scanned_word_still_moves_after_another_was_replaced() {
    let Some((mut s, id)) = scanned_form() else { return };
    let name = block_starting(&s, id, "NORTHWIND");
    s.apply(id, Edit::EditTextBlock { page: 0, block: name, text: "CONTOSO".into(), style: Default::default() }).unwrap();
    let before = render(&s, id);
    let old = lines(&s, id).into_iter().find(|l| l.0.contains("Holder")).expect("Holder is read").2;
    let ink_before = dark(&before, old);
    let block = block_starting(&s, id, "Holder");
    let offset = [0.0, -40.0];
    s.apply(
        id,
        Edit::MoveObjects {
            page: 0,
            objects: vec![pdfcraft_edit::ObjectTarget { kind: pdfcraft_engine::ObjectKind::Text, index: block }],
            offset: [offset[0] * SCALE, offset[1] * SCALE],
        },
    )
    .unwrap();
    let after = render(&s, id);
    assert_eq!(dark(&after, [old[0], old[1] + 1.5, old[2], old[3]]), 0, "nothing of Holder is left where it was");
    let new = [old[0] + offset[0], old[1] + offset[1], old[2] + offset[0], old[3] + offset[1]];
    assert!(dark(&after, new) > ink_before / 3, "Holder shows where it was moved to");
}

/// A page of `lines` in `face`, the first in `bold`, scanned, with the text layer another scanner makes: invisible text
/// in a font without letters, which says nothing of the type on the page.
fn foreign_scan(face: &str, bold: &str, lines: &[&str]) -> Vec<u8> {
    foreign_scan_in(face, bold, lines, "GlyphLessFont")
}

/// [`foreign_scan`] with its text layer in `layer_face`.
fn foreign_scan_in(face: &str, bold: &str, lines: &[&str], layer_face: &str) -> Vec<u8> {
    let pdf = |objects: &[Vec<u8>]| {
        let mut pdf = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, body) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend(format!("{} 0 obj\n", i + 1).as_bytes());
            pdf.extend(body);
            pdf.extend(b"\nendobj\n");
        }
        let xref = pdf.len();
        pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        offsets.iter().for_each(|at| pdf.extend(format!("{at:010} 00000 n \n").as_bytes()));
        pdf.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
        pdf
    };
    let text = |mode: u32| {
        let rows = lines
            .iter()
            .enumerate()
            .map(|(i, line)| format!("BT {mode} Tr /{} 12 Tf 20 {} Td ({line}) Tj ET\n", if i == 0 { "B" } else { "F" }, 130 - 18 * i));
        rows.collect::<String>()
    };
    let objects = |content: Vec<u8>, fonts: [&str; 2], image: Option<Vec<u8>>| {
        let picture = if image.is_some() { "/XObject << /I 7 0 R >>" } else { "" };
        let mut all = vec![
            b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {W} {H}] /Contents 4 0 R /Resources << /Font << /F 5 0 R /B 6 0 R >> {picture} >> >>"
            )
            .into_bytes(),
            [format!("<< /Length {} >>\nstream\n", content.len()).as_bytes(), &content, b"\nendstream"].concat(),
        ];
        all.extend(fonts.map(|font| format!("<< /Type /Font /Subtype /Type1 /BaseFont /{font} /Encoding /WinAnsiEncoding >>").into_bytes()));
        all.extend(image);
        all
    };
    let drawn = PageRenderer::new(std::sync::Arc::new(pdf(&objects(text(0).into_bytes(), [face, bold], None))), Default::default())
        .render(RenderRequest { page: 0, scale: SCALE as f32, ..Default::default() });
    assert!(drawn.error.is_none(), "{:?}", drawn.error);
    let grey: Vec<u8> = scanned_look(drawn.width, drawn.height, &drawn.rgba).chunks(4).map(|p| p[0]).collect();
    let (w, h, len) = (drawn.width, drawn.height, grey.len());
    let dict =
        format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {len} >>\nstream\n");
    let image = [dict.as_bytes(), &grey, b"\nendstream"].concat();
    let layer = format!("q {W} 0 0 {H} 0 0 cm /I Do Q\n{}", text(3));
    pdf(&objects(layer.into_bytes(), [layer_face; 2], Some(image)))
}

/// A word changed on a page another scanner read is set in the type the page is printed in: with
/// serifs or without, and bold on a bold line. It came out in Helvetica, whatever the page had.
#[test]
fn a_word_on_a_foreign_scan_keeps_the_type_of_the_page() {
    let lines = ["Report of the meeting in the main building", "Present are the chairman and the minister", "After that the hall is opened", "tegen"];
    for (face, bold) in [("Times-Roman", "Times-Bold"), ("Helvetica", "Helvetica-Bold")] {
        // The last line alone has too few letters to tell, and a bold one tells little: the others do.
        for (from, to, want) in [("meeting", "session", bold), ("chairman", "director", face), ("tegen", "naast", face)] {
            let mut s = Session::new();
            let id = s.open("scan.pdf", None, std::sync::Arc::new(foreign_scan(face, bold, &lines)), None).unwrap();
            let blocks = s.get(id).unwrap().text_blocks(0);
            let (block, text) =
                blocks.iter().enumerate().find(|(_, b)| b.text.contains(from)).map(|(i, b)| (i, b.editor_text.replace(from, to))).unwrap();
            s.apply(id, Edit::EditTextBlock { page: 0, block, text, style: Default::default() }).unwrap();
            let fonts: Vec<_> = s.get(id).unwrap().text_lines(0).into_iter().filter(|l| l.text.contains(to)).map(|l| l.base_font).collect();
            assert_eq!(fonts, [want], "{face}: {from}");
        }
    }
}

/// A scanner's layer that has a line of figures in Times on a page without serifs: the letters round it tell better.
#[test]
fn figures_a_scanner_put_in_another_face_follow_the_letters_round_them() {
    let lines =
        ["Report of the meeting in the main building", "Present are the chairman and the minister", "After that the hall is opened", "1427 4171"];
    for (face, bold, layer) in [("Helvetica", "Helvetica-Bold", "Times-Roman"), ("Times-Roman", "Times-Bold", "Helvetica")] {
        let mut s = Session::new();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(foreign_scan_in(face, bold, &lines, layer)), None).unwrap();
        let block = s.get(id).unwrap().text_blocks(0).iter().position(|b| b.text.contains("4171")).unwrap();
        s.apply(id, Edit::EditTextBlock { page: 0, block, text: "1427 4178".into(), style: Default::default() }).unwrap();
        let fonts: Vec<_> = s.get(id).unwrap().text_lines(0).into_iter().filter(|l| l.text.contains("4178")).map(|l| l.base_font).collect();
        assert_eq!(fonts, [face], "the layer said {layer}");
    }
}

/// The share of the box of the line with `text` that is dark.
fn ink_share(s: &Session, id: pdfcraft_engine::DocId, text: &str) -> f64 {
    let line = s.get(id).unwrap().text_lines(0).into_iter().find(|l| l.text.contains(text)).unwrap();
    let [x0, y0, x1, y1] = line.rect;
    let page =
        PageRenderer::new(s.get(id).unwrap().bytes.clone(), Default::default()).render(RenderRequest { page: 0, scale: 6.0, ..Default::default() });
    let (mut on, mut all) = (0usize, 0usize);
    for y in ((H - y1) * 6.0) as usize..((H - y0) * 6.0) as usize {
        for x in (x0 * 6.0) as usize..(x1 * 6.0) as usize {
            all += 1;
            on += usize::from(page.rgba[(y * page.width as usize + x) * 4] < 128);
        }
    }
    on as f64 / all as f64
}

/// The ink of print spreads: a word changed in heavy bold came out thinner than the words beside it, though in bold.
/// It is drawn as heavy, keeps to that when it is changed again, and its line takes the colour it is given.
#[test]
fn a_word_among_heavy_print_is_as_heavy() {
    let lines = ["Report of the meeting in the main building", "Present are the chairman and the minister"];
    let share = |heavy: bool, again: Option<[f64; 3]>| {
        let mut s = Session::new();
        let plain = foreign_scan_in("Helvetica", "Helvetica-Bold", &lines, "Helvetica-Bold");
        let id = s.open("scan.pdf", None, std::sync::Arc::new(if heavy { spread(&plain) } else { plain }), None).unwrap();
        let change = |s: &mut Session, from: &str, to: &str, color| {
            let (block, text) = s
                .get(id)
                .unwrap()
                .text_blocks(0)
                .iter()
                .enumerate()
                .find(|(_, b)| b.text.contains(from))
                .map(|(i, b)| (i, b.editor_text.replace(from, to)))
                .unwrap();
            s.apply(id, Edit::EditTextBlock { page: 0, block, text, style: pdfcraft_engine::BlockStyle { color, ..Default::default() } }).unwrap();
        };
        change(&mut s, "meeting", "holding", None);
        if again.is_some() {
            change(&mut s, "holding", "holdong", again);
        }
        ink_share(&s, id, "hold")
    };
    let (plain, heavy, again) = (share(false, None), share(true, None), share(true, Some([0.0; 3])));
    assert!(heavy > plain * 1.12, "as heavy as the print round it: {heavy} vs {plain}");
    assert_eq!(share(true, Some([1.0, 0.0, 0.0])), 0.0, "all of it in the new colour");
    assert!((again - heavy).abs() < heavy * 0.08, "and still so when changed again: {again} vs {heavy}");
}

/// The reader has no typewriter's face: a word changed in such a line stood there in Times.
#[test]
fn a_word_changed_in_typewritten_text_stays_so() {
    let lines = ["COURT OF THE ISLAND", "SITTING HILL", "WILLIAM MILLIS", "TILL"];
    for (printed, from, to, face) in [
        ("Courier", "HILL", "MILL", "Courier"),
        ("Courier", "TILL", "WILL", "Courier"),
        ("Times-Roman", "HILL", "MILL", "Times-Roman"),
        ("Helvetica", "HILL", "MILL", "Helvetica"),
    ] {
        let layer = if printed == "Helvetica" { "Helvetica" } else { "Times-Roman" };
        let mut s = Session::new();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(foreign_scan_in(printed, printed, &lines, layer)), None).unwrap();
        let blocks = s.get(id).unwrap().text_blocks(0);
        let (block, text) =
            blocks.iter().enumerate().find(|(_, b)| b.text.contains(from)).map(|(i, b)| (i, b.editor_text.replace(from, to))).unwrap();
        s.apply(id, Edit::EditTextBlock { page: 0, block, text, style: Default::default() }).unwrap();
        let lines = s.get(id).unwrap().text_lines(0);
        let line = lines.iter().find(|l| l.text.contains(to) && !l.text.contains("MILLIS")).unwrap();
        assert_eq!(line.base_font, face, "{from} printed in {printed}");
    }
}

/// Figures have more lying strokes than letters: measured against one thickness for all, a changed number on a clean
/// page was drawn bold.
#[test]
fn a_changed_number_is_no_heavier_than_it_was() {
    let lines = ["Report of the meeting in the main building", "8288", "Present are the chairman and the minister"];
    for (from, to) in [("8288", "8282"), ("chairman", "director")] {
        let mut s = Session::new();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(foreign_scan_in("Helvetica", "Helvetica-Bold", &lines, "Helvetica")), None).unwrap();
        let blocks = s.get(id).unwrap().text_blocks(0);
        let (block, text) =
            blocks.iter().enumerate().find(|(_, b)| b.text.contains(from)).map(|(i, b)| (i, b.editor_text.replace(from, to))).unwrap();
        s.apply(id, Edit::EditTextBlock { page: 0, block, text, style: Default::default() }).unwrap();
        let heavy = ink_share(&s, id, to);
        let line = s.get(id).unwrap().text_lines(0).into_iter().find(|l| l.text.contains(to)).unwrap();
        assert_eq!(line.base_font, "Helvetica");
        // The same word drawn plainly.
        let mut plain = Session::new();
        let drawn = foreign_scan_in("Helvetica", "Helvetica-Bold", &lines.map(|l| l.replace(from, to)).each_ref().map(String::as_str), "Helvetica");
        let id = plain.open("scan.pdf", None, std::sync::Arc::new(drawn), None).unwrap();
        let clean = ink_share(&plain, id, to);
        assert!((heavy - clean).abs() < clean * 0.1, "{to}: {heavy} vs {clean}");
    }
}

/// The scan `pdf` of [`foreign_scan_in`] with every dark spot a pixel wider on all sides.
fn spread(pdf: &[u8]) -> Vec<u8> {
    let (w, h) = ((W * SCALE).round() as usize, (H * SCALE).round() as usize);
    let at = |needle: &[u8], from: usize| pdf[from..].windows(needle.len()).position(|p| p == needle).unwrap() + from;
    let start = at(b"stream\n", at(b"/Subtype /Image", 0)) + 7;
    let mut out = pdf.to_vec();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            out[start + y * w + x] = (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).map(move |x| y * w + x)).map(|i| pdf[start + i]).min().unwrap();
        }
    }
    out
}

/// How many pixels of the page differ between the box `from` of `a` and the box `shift` points away in `b`.
fn unlike(a: &(u32, u32, Vec<u8>), b: &(u32, u32, Vec<u8>), from: [f64; 4], shift: [f64; 2]) -> usize {
    let px = |v: f64| (v * SCALE).round() as i64;
    let at = |p: &(u32, u32, Vec<u8>), x: i64, y: i64| i32::from(p.2[((y * i64::from(p.0) + x) * 4) as usize]);
    let (dx, dy) = (px(shift[0]), -px(shift[1]));
    (px(H - from[3])..px(H - from[1]))
        .flat_map(|y| (px(from[0])..px(from[2])).map(move |x| (x, y)))
        .filter(|(x, y)| (at(a, *x, *y) - at(b, x + dx, y + dy)).abs() > 60)
        .count()
}

/// A scanned word that moves stays the picture it is: it was typed anew in a standard face, which made
/// other writing of a signature or a logo. Moved again, edited and deleted it goes without a trace.
#[test]
fn a_moved_scanned_word_keeps_its_own_ink() {
    let mut s = Session::new();
    let id = s.open("scan.pdf", None, std::sync::Arc::new(foreign_scan("Times-Roman", "Times-Bold", &["Mill", "meadow"])), None).unwrap();
    let page = |s: &Session| {
        let out = PageRenderer::new(s.get(id).unwrap().bytes.clone(), Default::default()).render(RenderRequest {
            page: 0,
            scale: SCALE as f32,
            ..Default::default()
        });
        (out.width, out.height, out.rgba.to_vec())
    };
    let word = |s: &Session| {
        let blocks = s.get(id).unwrap().text_blocks(0);
        blocks.iter().enumerate().find(|(_, b)| b.text.contains("meadow")).map(|(i, b)| (i, b.rect)).unwrap()
    };
    let move_by = |s: &mut Session, offset: [f64; 2]| {
        let objects = vec![pdfcraft_edit::ObjectTarget { kind: pdfcraft_engine::ObjectKind::Text, index: word(s).0 }];
        s.apply(id, Edit::MoveObjects { page: 0, objects, offset }).unwrap();
    };
    let before = page(&s);
    let (_, was) = word(&s);
    let ink = dark(&before, was);
    assert!(ink > 100, "{ink}");
    // Whole pixels of the scan, so each can be compared.
    let step = 25.0 / SCALE;
    move_by(&mut s, [step * 4.0, -step * 5.0]);
    let after = page(&s);
    assert_eq!(unlike(&before, &after, was, [step * 4.0, -step * 5.0]), 0, "the same ink, pixel for pixel");
    assert_eq!(dark(&after, was), 0, "none is left");
    assert!(s.get(id).unwrap().page_images(0).len() == 1, "the page has one picture to select: its scan");
    move_by(&mut s, [step * 20.0, 0.0]);
    let again = page(&s);
    assert_eq!(unlike(&before, &again, was, [step * 24.0, -step * 5.0]), 0, "moved on, still the same ink");
    assert_eq!(dark(&again, [was[0] + step * 4.0, was[1] - step * 5.0, was[2] + step * 4.0, was[3] - step * 5.0]), 0);
    let (block, now) = word(&s);
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: String::new(), style: Default::default() }).unwrap();
    assert_eq!(dark(&page(&s), now), 0, "deleted, nothing shows");
    s.undo(id).unwrap();
    assert_eq!(unlike(&again, &page(&s), now, [0.0, 0.0]), 0, "undo brings it back");
    s.apply(id, Edit::EditTextBlock { page: 0, block, text: "harbour".into(), style: Default::default() }).unwrap();
    assert!(s.get(id).unwrap().text_lines(0).iter().any(|l| l.text.contains("harbour")));
    assert!(dark(&page(&s), now) > ink / 2, "the new word shows on top");
}

/// Deleting scanned words, one or several at once, takes their ink off the scan.
#[test]
fn deleted_scanned_words_leave_no_ink() {
    let text = pdfcraft_engine::ObjectKind::Text;
    let mut s = Session::new();
    let id = s.open("scan.pdf", None, std::sync::Arc::new(foreign_scan("Helvetica", "Helvetica-Bold", &["Mill", "meadow"])), None).unwrap();
    let blocks = s.get(id).unwrap().text_blocks(0);
    let objects = (0..blocks.len()).map(|index| pdfcraft_edit::ObjectTarget { kind: text, index }).collect();
    s.apply(id, Edit::DeleteObjects { page: 0, objects }).unwrap();
    let out = PageRenderer::new(s.get(id).unwrap().bytes.clone(), Default::default()).render(RenderRequest {
        page: 0,
        scale: SCALE as f32,
        ..Default::default()
    });
    let page = (out.width, out.height, out.rgba.to_vec());
    for b in blocks.iter() {
        assert_eq!(dark(&page, b.rect), 0, "{}", b.text);
    }
}

/// Cut or copied and pasted, here or in another document, and shifted by its text box: a scanned word
/// is the same picture each time. Pasted, it was gone from sight; shifted, it was typed anew.
#[test]
fn a_pasted_or_shifted_scanned_word_keeps_its_own_ink() {
    let scan = || std::sync::Arc::new(foreign_scan("Times-Roman", "Times-Bold", &["Mill", "meadow"]));
    let mut s = Session::new();
    let id = s.open("scan.pdf", None, scan(), None).unwrap();
    let other = s.open("other.pdf", None, scan(), None).unwrap();
    let page = |s: &Session, id| {
        let out = PageRenderer::new(s.get(id).unwrap().bytes.clone(), Default::default()).render(RenderRequest {
            page: 0,
            scale: SCALE as f32,
            ..Default::default()
        });
        (out.width, out.height, out.rgba.to_vec())
    };
    let words = |s: &Session, id| -> Vec<(usize, [f64; 4])> {
        let blocks = s.get(id).unwrap().text_blocks(0);
        blocks.iter().enumerate().filter(|(_, b)| b.text.contains("meadow")).map(|(i, b)| (i, b.rect)).collect()
    };
    let before = page(&s, id);
    let (block, was) = words(&s, id)[0];
    let target = pdfcraft_edit::ObjectTarget { kind: pdfcraft_engine::ObjectKind::Text, index: block };
    let clip = s.get(id).unwrap().copy_objects(0, &[target]).unwrap();
    s.apply(id, Edit::delete_objects(0, vec![target]).unwrap()).unwrap();
    assert_eq!(dark(&page(&s, id), was), 0, "cut, none is left");

    let clip = std::sync::Arc::new(clip);
    let step = 25.0 / SCALE;
    let down = [step * 2.0, -step * 5.0];
    for doc in [id, other] {
        s.apply(doc, Edit::PasteObjects { page: 0, clip: clip.clone(), offset: down }).unwrap();
        assert_eq!(unlike(&before, &page(&s, doc), was, down), 0, "pasted, the same ink");
        assert_eq!(s.get(doc).unwrap().page_images(0).len(), 1, "the page has one picture to select: its scan");
    }
    assert_eq!(unlike(&before, &page(&s, other), was, [0.0, 0.0]), 0, "a paste leaves the page it lands on as it is");

    // The pasted word goes on as any other.
    let moved = words(&s, id)[0];
    s.apply(
        id,
        Edit::EditTextBlock {
            page: 0,
            block: moved.0,
            text: s.get(id).unwrap().text_blocks(0)[moved.0].text.clone(),
            style: pdfcraft_edit::BlockStyle { offset: Some([step * 10.0, 0.0]), ..Default::default() },
        },
    )
    .unwrap();
    let after = page(&s, id);
    assert_eq!(unlike(&before, &after, was, [down[0] + step * 10.0, down[1]]), 0, "shifted, still the same ink");
    assert_eq!(dark(&after, [was[0] + down[0], was[1] + down[1], was[2] + down[0], was[3] + down[1]]), 0, "and none where it was");
}
