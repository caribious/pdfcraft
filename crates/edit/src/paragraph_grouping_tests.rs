use super::*;

fn page(content: &str, second_face: &str) -> Document {
    let mut doc = text_page(content);
    doc.update_dict(pdfcraft_cos::ObjRef::new(6, 0), |font| {
        *font = Dict::new();
        font.set(b"Type".to_vec(), Object::name("Font"));
        font.set(b"Subtype".to_vec(), Object::name("Type1"));
        font.set(b"BaseFont".to_vec(), Object::name(second_face));
        font.set(b"Encoding".to_vec(), Object::name("WinAnsiEncoding"));
    })
    .unwrap();
    doc
}

fn multi_stream_page(contents: &[&str]) -> Document {
    let mut doc = page("", "Helvetica");
    let streams =
        contents.iter().map(|content| Object::Ref(doc.add(Object::Stream(Stream::from_raw(Dict::new(), content.as_bytes().to_vec()))))).collect();
    set_page_contents(&mut doc, Object::Array(streams), None);
    doc
}

fn panel_form(doc: &mut Document, content: &str, matrix: [i64; 6]) {
    let mut dict = Dict::new();
    dict.set(b"Subtype".to_vec(), Object::name("Form"));
    dict.set(b"BBox".to_vec(), Object::Array([0, 0, 600, 800].map(Object::Int).to_vec()));
    dict.set(b"Matrix".to_vec(), Object::Array(matrix.map(Object::Int).to_vec()));
    let form = doc.add(Object::Stream(Stream::from_raw(dict, content.as_bytes().to_vec())));
    let page = pdfcraft_model::pages(doc)[0].obj;
    doc.update_dict(page, |page| {
        let mut resources = page.get(b"Resources").and_then(Object::as_dict).cloned().unwrap();
        let mut xobjects = Dict::new();
        xobjects.set(b"Panel".to_vec(), Object::Ref(form));
        resources.set(b"XObject".to_vec(), Object::Dict(xobjects));
        page.set(b"Resources".to_vec(), Object::Dict(resources));
    })
    .unwrap();
}

#[test]
fn separates_rows_when_background_is_in_a_separate_stream() {
    let doc = multi_stream_page(&["q 60 690 200 25 re f Q", "BT /F1 12 Tf 72 700 Td (Panel) Tj 0 -18 Td (Outside) Tj ET"]);

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Panel", "Outside"]);
}

#[test]
fn separates_rows_when_distinct_panels_are_in_separate_streams() {
    let doc =
        multi_stream_page(&["60 690 200 25 re f BT /F1 12 Tf 72 700 Td (Upper) Tj ET", "60 670 200 20 re f BT /F1 12 Tf 72 682 Td (Lower) Tj ET"]);

    let blocks = text::reading_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Upper", "Lower"]);
}

#[test]
fn joins_rows_when_same_panel_spans_separate_streams() {
    let doc = multi_stream_page(&["60 650 200 65 re f BT /F1 12 Tf 72 700 Td (First) Tj ET", "BT /F1 12 Tf 72 682 Td (Second) Tj ET"]);

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"]);
}

#[test]
fn separates_rows_when_rectangle_and_fill_are_in_separate_streams() {
    let doc = multi_stream_page(&["q 2 0 0 2 20 10 cm 120 352.5 -100 -12.5 re", "f Q BT /F1 12 Tf 72 700 Td (Panel) Tj 0 -18 Td (Outside) Tj ET"]);

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Panel", "Outside"]);
}

#[test]
fn separates_page_rows_when_transformed_background_is_in_a_form_stream() {
    let mut doc = multi_stream_page(&["/Panel Do", "BT /F1 12 Tf 72 700 Td (Panel) Tj 0 -18 Td (Outside) Tj ET"]);
    panel_form(&mut doc, "20 340 100 12.5 re f", [2, 0, 0, 2, 20, 10]);

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Panel", "Outside"]);
}

#[test]
fn separates_rows_when_distinct_panels_are_in_form_streams() {
    let mut doc = multi_stream_page(&["/Panel Do q 1 0 0 1 0 -18 cm /Panel Do Q"]);
    panel_form(&mut doc, "60 690 200 17 re f BT /F1 12 Tf 72 700 Td (Row) Tj ET", [1, 0, 0, 1, 0, 0]);

    let blocks = text::reading_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Row", "Row"]);
}

#[test]
fn joins_rows_when_page_panel_contains_form_text() {
    let mut doc = multi_stream_page(&["60 650 200 65 re f BT /F1 12 Tf 72 700 Td (First) Tj ET", "/Panel Do"]);
    panel_form(&mut doc, "BT /F1 12 Tf 72 682 Td (Second) Tj ET", [1, 0, 0, 1, 0, 0]);

    let blocks = text::reading_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"]);
}

#[test]
fn separates_rows_when_size_change_is_large() {
    let doc = page("BT /F1 24 Tf 72 700 Td (Heading) Tj /F1 10 Tf 0 -24 Td (Body) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Heading", "Body"]);
}

#[test]
fn separates_equal_size_rows_when_families_differ() {
    let doc = page("BT /F1 12 Tf 72 700 Td (Heading) Tj /F2 12 Tf 0 -16 Td (Body) Tj ET", "Courier");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Heading", "Body"]);
}

#[test]
fn separates_equal_style_rows_when_crossing_a_filled_container() {
    let doc = page("q 0.9 g 60 690 200 25 re f Q BT /F1 12 Tf 72 700 Td (Panel) Tj 0 -18 Td (Outside) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Panel", "Outside"]);
}

#[test]
fn separates_rows_when_containers_are_adjacent() {
    let doc = page("q 60 690 200 25 re f 60 670 200 20 re f Q BT /F1 12 Tf 72 700 Td (Upper) Tj 0 -18 Td (Lower) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.len(), 2);
}

#[test]
fn joins_multiline_when_inside_the_same_filled_container() {
    let doc = page("q 0.9 g 60 650 200 65 re f Q BT /F1 12 Tf 72 700 Td (First) Tj 0 -18 Td (Second) Tj 0 -18 Td (Third) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond\nThird"]);
}

#[test]
fn joins_rows_when_a_fill_is_painted_over_one_of_them() {
    // A box painted after the text covers it (a redaction); it is not a panel behind the text.
    let doc = page("BT /F1 12 Tf 72 700 Td (First) Tj 0 -18 Td (Second) Tj ET 0 g 70 696 60 20 re f", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"]);
}

#[test]
fn joins_rows_when_their_panel_is_repainted_behind_each_row() {
    let doc = page(
        "0.9 g 60 650 200 65 re f BT /F1 12 Tf 0 g 72 700 Td (First) Tj ET 0.9 g 60 650 200 65 re f BT /F1 12 Tf 0 g 72 682 Td (Second) Tj ET",
        "Helvetica",
    );

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"]);
}

#[test]
fn joins_rows_when_an_edit_wraps_a_fallback_word_onto_its_own_row() {
    // The bundled Inter face draws the Cyrillic Helvetica lacks; wrapped alone onto a row, the
    // word is still part of the paragraph that was edited.
    let mut doc = page(
        "BT /F1 12 Tf 14.4 TL 72 700 Td (The quick brown fox jumps over the lazy dog) Tj T* (and keeps running through the long field.) Tj ET",
        "Helvetica",
    );
    let edited = "The quick brown fox jumps over the lazy dog \u{049b}\u{0438}\u{0437}\u{0438}\u{043b}\nand keeps running through the long field.";
    text::rewrite_block(&mut doc, 0, 0, Some(edited), &text::BlockStyle::default()).unwrap();

    let blocks = text::text_blocks(&reopen(&doc), 0).unwrap();

    assert_eq!(blocks.len(), 1, "{:?}", blocks.iter().map(|b| &b.editor_text).collect::<Vec<_>>());
    assert!(blocks[0].rows.len() > 2, "the word wraps onto a row of its own: {:?}", blocks[0].editor_text);
}

#[test]
fn joins_plain_multiline_when_no_container_exists() {
    let doc = page("BT /F1 12 Tf 72 700 Td (First) Tj 0 -18 Td (Second) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"]);
}

#[test]
fn joins_inline_styles_when_family_and_size_change() {
    let doc = page("BT /F1 12 Tf 72 700 Td (Plain ) Tj /F2 20 Tf (mixed) Tj ET", "Courier-Bold");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["Plain mixed"]);
}

#[test]
fn joins_rows_when_subset_and_weight_names_differ() {
    let mut doc = page("BT /F1 12 Tf 72 700 Td (First) Tj /F2 12 Tf 0 -18 Td (Second) Tj ET", "GHIJKL+Helvetica-Bold");
    doc.update_dict(pdfcraft_cos::ObjRef::new(5, 0), |font| font.set(b"BaseFont".to_vec(), Object::name("ABCDEF+Helvetica"))).unwrap();

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"]);
}

#[test]
fn joins_rows_when_stacked_weight_suffixes_differ() {
    for (regular, bold) in [("TimesNewRomanPSMT", "TimesNewRomanPS-BoldMT"), ("MinionPro-Regular", "MinionPro-BoldIt")] {
        let mut doc = page("BT /F1 12 Tf 72 700 Td (First) Tj /F2 12 Tf 0 -18 Td (Second) Tj ET", bold);
        doc.update_dict(pdfcraft_cos::ObjRef::new(5, 0), |font| font.set(b"BaseFont".to_vec(), Object::name(regular))).unwrap();

        let blocks = text::text_blocks(&doc, 0).unwrap();

        assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"], "{regular} / {bold}");
    }
}

#[test]
fn joins_rows_when_a_highlight_hugs_one_word() {
    let doc = page("q 1 1 0 rg 98 697 36 12 re f Q BT /F1 12 Tf 72 700 Td (Plain ) Tj (word) Tj ( rest) Tj 0 -18 Td (Second row) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["Plain word rest\nSecond row"]);
}

#[test]
fn joins_rows_when_a_padded_highlight_surrounds_one_word() {
    // Highlighters pad the box past the glyphs; it is still a highlight, not a panel.
    for padded in ["98 695 36 16 re", "98 694 36 18 re", "96 693 40 20 re"] {
        let doc = page(
            &format!("q 1 1 0 rg {padded} f Q BT /F1 12 Tf 72 700 Td (Plain ) Tj (word) Tj ( rest) Tj 0 -18 Td (Second row) Tj ET"),
            "Helvetica",
        );

        let blocks = text::text_blocks(&doc, 0).unwrap();

        assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["Plain word rest\nSecond row"], "{padded}");
    }
}

#[test]
fn joins_rows_when_a_padded_highlight_sits_inside_a_one_run_line() {
    // One `Tj` draws the whole line, so the highlight's word is not a run of its own.
    let doc = page("q 1 1 0 rg 98 695 36 16 re f Q BT /F1 12 Tf 72 700 Td (Plain word rest) Tj 0 -18 Td (Second row) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["Plain word rest\nSecond row"]);
}

#[test]
fn joins_rows_when_only_right_edges_align() {
    let doc = page("BT /F1 12 Tf 72 700 Td (Long first row) Tj ET BT /F1 12 Tf 300 682 Td (Short) Tj ET", "Helvetica");
    let lines = text::text_lines(&doc, 0).unwrap();
    let x = lines[0].rect[2] - (lines[1].rect[2] - lines[1].rect[0]);
    let doc = page(&format!("BT /F1 12 Tf 72 700 Td (Long first row) Tj ET BT /F1 12 Tf {x} 682 Td (Short) Tj ET"), "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["Long first row\nShort"]);
}

#[test]
fn keeps_outside_text_when_editing_a_container_paragraph() {
    let mut doc = page("q 0.9 g 60 690 200 25 re f Q BT /F1 12 Tf 72 700 Td (Panel) Tj 0 -18 Td (Outside) Tj ET", "Helvetica");
    let outside = text::text_lines(&doc, 0).unwrap()[1].clone();

    text::replace_block(&mut doc, 0, 0, "Edited").unwrap();

    let reopened = reopen(&doc);
    let lines = text::text_lines(&reopened, 0).unwrap();
    let kept = lines.iter().find(|line| line.text == "Outside").expect("outside paragraph survives");
    assert_eq!((kept.rect, kept.size, &kept.base_font), (outside.rect, outside.size, &outside.base_font));
}

#[test]
fn keeps_neighboring_panel_when_editing_an_isolated_panel() {
    let mut doc =
        multi_stream_page(&["60 690 200 25 re f BT /F1 12 Tf 72 700 Td (Upper) Tj ET", "60 670 200 20 re f BT /F1 12 Tf 72 682 Td (Lower) Tj ET"]);
    assert_eq!(text::text_blocks(&doc, 0).unwrap().len(), 2);
    let neighbor = text::text_lines(&doc, 0).unwrap()[1].clone();

    text::replace_block(&mut doc, 0, 0, "Edited").unwrap();

    let reopened = reopen(&doc);
    let blocks = text::text_blocks(&reopened, 0).unwrap();
    assert_eq!(blocks.iter().map(|block| block.text.as_str()).collect::<Vec<_>>(), ["Edited", "Lower"]);
    let lines = text::text_lines(&reopened, 0).unwrap();
    let kept = lines.iter().find(|line| line.text == "Lower").expect("neighboring panel survives");
    assert_eq!(
        (kept.rect, kept.baseline(), kept.size, &kept.base_font, kept.color),
        (neighbor.rect, neighbor.baseline(), neighbor.size, &neighbor.base_font, neighbor.color)
    );
}

#[test]
fn separates_rows_when_container_has_a_transformed_negative_rectangle() {
    let doc = page("q 2 0 0 2 20 10 cm 120 352.5 -100 -12.5 re B Q BT /F1 12 Tf 72 700 Td (Panel) Tj 0 -18 Td (Outside) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Panel", "Outside"]);
}

#[test]
fn joins_rows_when_rectangle_is_only_stroked_or_clipped() {
    for paint in ["S", "W n", "W* n"] {
        let doc = page(&format!("q 60 690 200 25 re {paint} Q BT /F1 12 Tf 72 700 Td (First) Tj 0 -18 Td (Second) Tj ET"), "Helvetica");

        let blocks = text::text_blocks(&doc, 0).unwrap();

        assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["First\nSecond"], "{paint}");
    }
}

#[test]
fn joins_multiline_with_inline_mixed_families() {
    let doc = page("BT /F1 12 Tf 72 700 Td (Ordinary text ) Tj /F2 12 Tf (code) Tj /F1 12 Tf 0 -18 Td (Following row) Tj ET", "Courier-Bold");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.editor_text.as_str()).collect::<Vec<_>>(), ["Ordinary text code\nFollowing row"]);
}

#[test]
fn separates_inline_labels_when_a_container_edge_is_between_them() {
    let doc = page("q 60 690 50 25 re f Q BT /F1 12 Tf 72 700 Td (Panel) Tj 1 0 0 1 112 700 Tm (Outside) Tj ET", "Helvetica");

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Panel", "Outside"]);
}

/// A heading over its body (#1756): a 16 pt heading, with its space after, over 11 pt rows at their
/// own leading, as a word processor writes them. Grouped into one paragraph, an edit of the heading
/// rewrote every body line under it.
#[test]
fn separates_a_heading_from_the_smaller_body_under_it() {
    let mut doc = text_page(
        "BT /F1 16 Tf 72 700 Td (Public notice) Tj /F1 11 Tf 0 -18 Td (Deadline: 4 March 2026) Tj \
         0 -13.4 Td (Fund A - small productions) Tj 0 -13.4 Td (Fund B - large productions) Tj ET",
    );

    let blocks = text::text_blocks(&doc, 0).unwrap();
    assert_eq!(blocks.first().map(|b| b.text.as_str()), Some("Public notice"));
    text::replace_block(&mut doc, 0, 0, "Public notice (edited)").unwrap();

    let after = text::text_lines(&reopen(&doc), 0).unwrap();
    for body in ["Deadline: 4 March 2026", "Fund A - small productions", "Fund B - large productions"] {
        assert!(after.iter().any(|l| l.text.contains(body)), "{body:?} survives an edit of the heading: {after:?}");
    }
}

/// The same heading over body rows whose first row has a small first-line indent (0.5 cm): the
/// indent is within what aligns the row with the heading, so it must not hide the body's leading.
#[test]
fn separates_a_heading_from_a_body_with_a_first_line_indent() {
    let doc = text_page(
        "BT /F1 16 Tf 72 700 Td (Public notice) Tj /F1 11 Tf 14.17 -18 Td (Deadline: 4 March 2026) Tj \
         -14.17 -13.4 Td (Fund A - small productions) Tj 0 -13.4 Td (Fund B - large productions) Tj ET",
    );

    let blocks = text::text_blocks(&doc, 0).unwrap();

    assert_eq!(blocks.first().map(|b| b.text.as_str()), Some("Public notice"));
}

/// Two cells of a table stood in one box when their words came close: an edit of the first moved
/// the amount in the second. A line drawn between two words parts them, however a producer draws
/// it: a stroke, a thin filled bar (Chrome, Word) or the side of a stroked box, before or after
/// the text, in one text object or several.
#[test]
fn a_line_drawn_between_two_cells_parts_them() {
    let cells = [
        "BT /F1 10 Tf 72 700 Td (Lunch on board) Tj ET BT /F1 10 Tf 145 700 Td ($ 240,00) Tj ET",
        "BT /F1 10 Tf 72 700 Td (Lunch on board) Tj 73 0 Td ($ 240,00) Tj ET",
    ];
    let texts = |content: &str| text::text_blocks(&multi_stream_page(&[content]), 0).unwrap().iter().map(|b| b.text.clone()).collect::<Vec<_>>();
    for text in cells {
        assert_eq!(texts(text), ["Lunch on board $ 240,00"], "no line: one row of words");
        for line in [
            "0.5 w 142 695 m 142 712 l S",
            "141.5 695 1 17 re f",
            "0.5 w 70 695 72 17 re S",
            "141 695 m 141 712 l 142 712 l 142 695 l f",
            "q 1 0 0 -1 0 800 cm 0.5 w 142 88 m 142 105 l S Q",
        ] {
            assert_eq!(texts(&format!("{line} {text}")), ["Lunch on board", "$ 240,00"], "{line}, before");
            assert_eq!(texts(&format!("{text} {line}")), ["Lunch on board", "$ 240,00"], "{line}, after");
        }
        for line in [
            "142 695 m 142 712 l n",       // painted by nothing
            "0.5 w 72 698 m 185 698 l S",  // under the words
            "0.5 w 142 640 m 142 690 l S", // below the row
            "0.5 w 142 699 m 142 702 l S", // a tick, not a cell's side
            "0.5 w 60 695 m 60 712 l S",   // left of both
        ] {
            assert_eq!(texts(&format!("{line} {text}")), ["Lunch on board $ 240,00"], "{line}");
        }
    }
}

/// An invoice's columns with no line between them: "6%" and "$ 382,08" stood in one box, so
/// changing the percentage moved the amount. A gap at the same edge on three rows is a column.
#[test]
fn a_gap_that_stands_on_three_rows_parts_the_columns() {
    let texts = |content: &str| text::text_blocks(&multi_stream_page(&[content]), 0).unwrap().iter().map(|b| b.text.clone()).collect::<Vec<_>>();
    let row = |y: i32, left: &str, x: f64, amount: &str| format!("BT /F1 10 Tf 300 {y} Td ({left}) Tj {x} 0 Td ({amount}) Tj ET\n");
    // The percentages end at one edge; the amounts start where their width puts them.
    let invoice = [row(700, "6%", 26.0, "$ 382,08"), row(660, "6%", 24.5, "$ 1254,72"), row(620, "6%", 26.0, "$ 254,72")];
    assert_eq!(texts(&invoice.concat()), ["6%", "$ 382,08", "6%", "$ 1254,72", "6%", "$ 254,72"]);
    // The amounts start at one edge; what is before them has any width.
    let names = [row(700, "Lunch", 38.0, "$ 12"), row(660, "Lunches", 49.0, "$ 14"), row(620, "Lu", 23.0, "$ 9")];
    let at_one_edge = [row(700, "Lunch", 41.0, "$ 12"), row(660, "Lunchs", 41.0, "$ 14"), row(620, "Lunch", 41.0, "$ 9")];
    assert_eq!(texts(&names.concat()).len(), 3, "gaps at edges of their own are spaces");
    assert_eq!(texts(&at_one_edge.concat()).len(), 6);
    // Edited, they are columns still: a per cent that grew ends elsewhere, and a longer amount
    // leaves a smaller gap, but the amounts end at one edge (here 400, in digits of 5.56).
    let edited = [row(700, "21%", 75.0, "$ 382"), row(660, "6%", 66.66, "$ 1.382"), row(620, "6%", 61.1, "$ 18.254")];
    assert_eq!(texts(&edited.concat()), ["21%", "$ 382", "6%", "$ 1.382", "6%", "$ 18.254"]);
    // Set from 341, each of them leaves half a line's height: between two numbers that is enough.
    let all_longer = [row(700, "21%", 25.64, "$ 9.382"), row(660, "21%", 25.64, "$ 1.382"), row(620, "6%", 20.08, "$ 18.254")]
        .map(|row| row.replace("300 ", "341 "));
    assert_eq!(texts(&all_longer.concat()).len(), 6);
    // Prose set wide from margin to margin shares its edges, not its gaps.
    let prose = [
        row(700, "The boat leaves", 90.0, "at nine in the"),
        row(686, "harbour and it", 76.0, "sails to the bay"),
        row(672, "of the island for", 84.0, "a swim and then"),
    ];
    assert_eq!(texts(&prose.concat()).len(), 1);
    let bracket = [row(700, "$ 98 \\(", 32.0, "86\\)"), row(660, "$ 98 \\(", 32.0, "85\\)"), row(620, "$ 98 \\(", 32.0, "84\\)")];
    assert_eq!(texts(&bracket.concat()).len(), 3, "what a bracket opens goes on after it");
    // Two rows are no column, a word space is no gap, and an item keeps its number.
    assert_eq!(texts(&invoice[..2].concat()).len(), 2);
    assert_eq!(texts(&[row(700, "6%", 17.0, "$ 1"), row(660, "6%", 17.0, "$ 2"), row(620, "6%", 17.0, "$ 3")].concat()).len(), 3);
    assert_eq!(
        texts(&[row(700, "1.", 18.0, "One"), row(660, "2.", 18.0, "Two"), row(620, "3.", 18.0, "Three")].concat()),
        ["1. One", "2. Two", "3. Three"]
    );
}

/// The amounts of an invoice end at one edge. Two with as many digits also start at one, which
/// was taken for a column set from the left: a digit typed into one pushed it out of its column.
#[test]
fn an_amount_in_a_column_keeps_its_right_edge_as_it_grows() {
    // Helvetica's digits are 5.56 wide at 10 points, its comma and point 2.78.
    let width = |text: &str| text.chars().map(|c| if c.is_ascii_digit() { 5.56 } else { 2.78 }).sum::<f64>();
    let column = |amounts: &[&str], from_the_right: bool| {
        let rows = amounts.iter().enumerate().map(|(i, a)| {
            let x = if from_the_right { 400.0 - width(a) } else { 360.0 };
            format!("BT /F1 10 Tf {x} {} Td ({a}) Tj ET\n", 700 - 40 * i)
        });
        multi_stream_page(&[&rows.collect::<String>()])
    };
    let edges =
        |doc: &Document, text: &str| text::text_blocks(doc, 0).unwrap().iter().find(|b| b.text == text).map(|b| [b.rect[0], b.rect[2]]).unwrap();
    let amounts = ["595,00", "170,00", "5.355,00", "12,00"];
    for (at, amount) in amounts.iter().enumerate() {
        let mut doc = column(&amounts, true);
        let new = format!("18{amount}");
        text::rewrite_block(&mut doc, 0, at, Some(&new), &text::BlockStyle::default()).unwrap();
        let [_, right] = edges(&doc, &new);
        assert!((right - 400.0).abs() < 0.1, "{amount} -> {new} ends at {right}");
        // Numbers set from the left still grow to the right.
        let mut doc = column(&amounts, false);
        text::rewrite_block(&mut doc, 0, at, Some(&new), &text::BlockStyle::default()).unwrap();
        let [left, _] = edges(&doc, &new);
        assert!((left - 360.0).abs() < 0.1, "{amount} -> {new} starts at {left}");
    }

    // Amounts of one width line up on both edges: the heading over them tells the side.
    for (x, edge) in [(377.22, 2), (369.42, 0)] {
        let mut doc = multi_stream_page(&[&format!(
            "BT /F1 10 Tf {x} 740 Td (Price) Tj ET BT /F1 10 Tf 369.42 700 Td (382,08) Tj ET BT /F1 10 Tf 369.42 660 Td (254,72) Tj ET"
        )]);
        let was = edges(&doc, "382,08");
        text::rewrite_block(&mut doc, 0, 1, Some("1382,08"), &text::BlockStyle::default()).unwrap();
        let now = edges(&doc, "1382,08");
        assert!((was[edge / 2] - now[edge / 2]).abs() < 0.1, "heading at {x}: {was:?} -> {now:?}");
    }
}

/// A longer description ran over the amount beside it. It is set narrower, and smaller when that is
/// not enough, so it ends before the amount, or before the line drawn between them.
#[test]
fn text_that_outgrows_its_cell_is_set_tighter() {
    let style = text::BlockStyle::default();
    let lunch = "BT /F1 10 Tf 72 700 Td (Lunch) Tj ET BT /F1 10 Tf 172 700 Td ($ 240,00) Tj ET";
    let edit = |content: &str, at: usize, new: &str, style: &text::BlockStyle| {
        let mut doc = multi_stream_page(&[content]);
        text::rewrite_block(&mut doc, 0, at, Some(new), style).unwrap();
        let blocks = text::text_blocks(&doc, 0).unwrap();
        let b = blocks.iter().find(|b| b.text == new).unwrap_or_else(|| panic!("{new} is a box of its own: {blocks:?}"));
        (b.rect, b.size)
    };
    // It fits: nothing changes.
    let (rect, size) = edit(lunch, 0, "Lunch on board", &style);
    assert!((size - 10.0).abs() < 0.01 && (rect[2] - 141.5).abs() < 0.5, "{rect:?} {size}");
    // A little too long: narrower, at its own size.
    let (rect, size) = edit(lunch, 0, "Lunch on board, wine", &style);
    assert!((size - 10.0).abs() < 0.01 && rect[2] <= 157.0 && rect[2] > 150.0, "{rect:?} {size}");
    // Much too long: smaller as well.
    let (rect, size) = edit(lunch, 0, "Lunch on board, wine and fruit", &style);
    assert!((7.0..9.9).contains(&size) && rect[2] <= 157.0 && rect[2] > 150.0, "{rect:?} {size}");
    assert!((rect[0] - 72.0).abs() < 0.1, "it starts where it did: {rect:?}");
    // A line between them is where the cell ends.
    let (rect, _) = edit(&format!("0.5 w 150 690 m 150 715 l S {lunch}"), 0, "Lunch on board today", &style);
    assert!(rect[2] <= 148.5 && rect[2] > 140.0, "{rect:?}");
    // An amount set from the right has the text before it beside it.
    let amounts = "BT /F1 10 Tf 300 700 Td (Discount) Tj ET BT /F1 10 Tf 377.76 700 Td (5,00) Tj ET \
                   BT /F1 10 Tf 372.2 660 Td (15,00) Tj ET BT /F1 10 Tf 366.64 620 Td (115,00) Tj ET";
    let wide = edit(amounts, 1, "1.234.567,00", &style).0;
    assert!(wide[0] > 351.0 && (wide[2] - 397.22).abs() < 0.6, "{wide:?}");
    // A size that is asked for is the size it gets, and nothing beside it means no limit.
    let (_, size) = edit("BT /F1 10 Tf 72 700 Td (Lunch) Tj ET", 0, "Lunch on board with wine and fruits", &style);
    assert!((size - 10.0).abs() < 0.01);
    let asked = text::BlockStyle { size: Some(10.0), ..Default::default() };
    let mut doc = multi_stream_page(&[lunch]);
    text::rewrite_block(&mut doc, 0, 0, Some("Lunch on board with wine and fruits"), &asked).unwrap();
    assert!(text::text_lines(&doc, 0).unwrap().iter().filter(|l| l.text.contains("Lunch")).all(|l| (l.size - 10.0).abs() < 0.01));
}

/// Long text goes on getting smaller, down to five points, rather than over the amount beside it.
#[test]
fn much_longer_text_stays_out_of_the_next_cell() {
    let mut doc = multi_stream_page(&["BT /F1 12 Tf 72 700 Td (Lunch) Tj ET BT /F1 12 Tf 172 700 Td ($ 240,00) Tj ET"]);
    let new = "Lunch on board with drinks, fruit and dessert";
    text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle::default()).unwrap();
    let lines = text::text_lines(&doc, 0).unwrap();
    let line = lines.iter().find(|l| l.text == new).unwrap_or_else(|| panic!("{lines:?}"));
    assert!(line.rect[2] < 172.0 && line.size >= 5.0 && line.size < 8.4, "{:?} {}", line.rect, line.size);
}

/// The text of a column stuck to the next one after an edit: its closing spaces filled the gap, or
/// the longer text left less than a column's.
#[test]
fn an_edited_column_stays_a_column() {
    let row = |y: i32, name: &str, x: f64, next: &str| format!("BT /F1 10 Tf 72 {y} Td ({name}) Tj ET BT /F1 10 Tf {x} {y} Td ({next}) Tj ET\n");
    for (names, x, new) in [(["Dates  ", "Rates  ", "Names  "], 112.0, "Datum  "), (["Dates", "Rates", "Names"], 112.0, "Datesss")] {
        let content: String = names.iter().zip([700, 680, 660]).map(|(name, y)| row(y, name, x, "what it gives")).collect();
        let mut doc = multi_stream_page(&[&content]);
        let texts = |doc: &Document| text::text_blocks(doc, 0).unwrap().iter().map(|b| b.text.trim().to_owned()).collect::<Vec<_>>();
        assert_eq!(texts(&doc).len(), 6, "{:?}", texts(&doc));
        text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle::default()).unwrap();
        assert!(texts(&doc).len() == 6 && texts(&doc)[..2] == [new.trim(), "what it gives"], "{:?}", texts(&doc));
    }
    // One space is a word's, though words start at one edge on three rows.
    let words: String = ["How to ", "All of ", "Out of "].iter().zip([700, 680, 660]).map(|(name, y)| row(y, name, 72.0 + 33.5, "us")).collect();
    let boxes = text::text_blocks(&multi_stream_page(&[&words]), 0).unwrap();
    assert!(boxes.iter().all(|b| b.text.trim() != "us"), "{boxes:?}");
}

/// Two headings close together were one box: the second ends where the amounts under it do.
#[test]
fn a_heading_belongs_to_the_amounts_under_it() {
    // Helvetica at 10 points: "Total" ends at 200 as the amounts do, 5 points after "Signed by".
    let row = |y: i32, left: &str, x: f64, right: &str| format!("BT /F1 10 Tf 130 {y} Td ({left}) Tj ET BT /F1 10 Tf {x} {y} Td ({right}) Tj ET\n");
    let total = 200.0 - 22.23;
    let content = [
        format!("BT /F1 10 Tf {} 700 Td (Signed by) Tj ET BT /F1 10 Tf {total} 700 Td (Total) Tj ET\n", total - 5.0 - 44.47),
        row(680, "Ann", 188.88, "12"),
        row(660, "Ben", 188.88, "31"),
        row(640, "Cas", 183.32, "104"),
    ];
    let texts: Vec<String> = text::text_blocks(&multi_stream_page(&[&content.concat()]), 0).unwrap().iter().map(|b| b.text.clone()).collect();
    assert_eq!(texts[..2], ["Signed by", "Total"], "{texts:?}");
}

/// A heading a little too long for the page went on over the text right under it.
#[test]
fn a_heading_too_long_is_set_narrower_over_the_text_under_it() {
    let rows = |doc: &Document, new: &str| text::text_lines(doc, 0).unwrap().iter().filter(|l| new.contains(l.text.trim())).count();
    for (under, long, kept) in [(684, 1, true), (640, 1, false), (684, 2, true), (684, 6, false)] {
        let mut doc = multi_stream_page(&[&format!("BT /F1 20 Tf 72 700 Td (A heading) Tj ET BT /F1 10 Tf 72 {under} Td (What is under it) Tj ET")]);
        let new = format!("A heading that is made{} just a little longer than the page it is on", " so very much longer".repeat(long - 1));
        text::rewrite_block(&mut doc, 0, 0, Some(&new), &text::BlockStyle::default()).unwrap();
        assert_eq!(rows(&doc, &new) == 1, kept, "{under} {long}: {:?}", text::text_lines(&doc, 0).unwrap());
    }
}

/// A browser clips the page to its margins and a spreadsheet clips every cell: what an edit wrote
/// past that was cut off.
#[test]
fn longer_text_stays_where_it_is_shown() {
    let page = "q 60 60 400 700 re W n BT /F1 12 Tf 72 700 Td (Lunch) Tj ET Q";
    let cell = "q 70 694 92 18 re W n BT /F1 12 Tf 72 700 Td (Lunch) Tj ET Q";
    let long = "Lunch on board of the boat with drinks, fruit and dessert, and a stop at the beach on the way back";
    for color in [None, Some([1.0, 0.0, 0.0])] {
        for (content, new, right, rows) in [(page, long, 460.0, 2), (cell, "Lunch and dessert", 162.0, 1)] {
            let mut doc = multi_stream_page(&[content]);
            let ranges = color.map(|_| text::RangeStyle {
                range: 0..5,
                family: None,
                bold: None,
                italic: None,
                resource: None,
                size: None,
                color,
                underline: None,
                char_spacing: None,
                scale: None,
                rise: None,
            });
            text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle { ranges: ranges.into_iter().collect(), ..Default::default() }).unwrap();
            let blocks = text::text_blocks(&doc, 0).unwrap();
            let shown = blocks.iter().map(|b| b.rect[2]).fold(0.0, f64::max);
            assert!(shown <= right + 0.6 && blocks[0].rows.len() == rows && blocks[0].reflow_text == new, "{new}: {blocks:?}");
        }
    }
}

/// An address line went on in a second row at the width of the longest one, with room beside it.
#[test]
fn a_line_of_an_address_grows_into_the_room_beside_it() {
    let list = "BT /F1 12 Tf 72 700 Td (Caribious) Tj 0 -14 Td (Kaya Grandi 12) Tj 0 -14 Td (Bonaire) Tj ET ";
    let new = "Caribious B.V. Reservations\nKaya Grandi 12\nBonaire";
    for (beside, rows) in [("", 3), ("BT /F1 12 Tf 180 700 Td (Date) Tj ET", 4), ("170 600 m 170 750 l S", 4)] {
        let mut doc = multi_stream_page(&[&format!("{list}{beside}")]);
        text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle::default()).unwrap();
        let blocks = text::text_blocks(&doc, 0).unwrap();
        assert_eq!(blocks[0].rows.len(), rows, "{beside}: {blocks:?}");
    }
    // Text that runs on keeps its width.
    let body = "BT /F1 12 Tf 72 700 Td (We sail out at nine in the) Tj 0 -14 Td (morning and come back at) Tj 0 -14 Td (noon) Tj ET";
    let mut doc = multi_stream_page(&[body]);
    let new = "We sail out at nine or ten in the\nmorning and come back at\nnoon";
    text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle::default()).unwrap();
    let blocks = text::text_blocks(&doc, 0).unwrap();
    assert!(blocks[0].rect[2] < 230.0, "{blocks:?}");
}

/// A bank strikes its headings twice, a hair apart, to make them bold: each was two boxes, an edit
/// came out thin, and a move left one behind.
#[test]
fn text_struck_twice_is_one_box_and_stays_bold() {
    let content = "BT /F1 12 Tf 72 700 Td (Da) Tj 0.24 0 Td (Da) Tj 15.1 0 Td (te) Tj 0.24 0 Td (te) Tj ET BT /F1 12 Tf 72 600 Td (Plain) Tj ET";
    let strikes = |doc: &Document, t: &str| {
        let lines = text::text_lines(doc, 0).unwrap();
        lines.iter().filter(|l| l.text.trim() == t).map(|l| l.rect[0]).collect::<Vec<_>>()
    };
    for color in [None, Some([1.0, 0.0, 0.0])] {
        let mut doc = multi_stream_page(&[content]);
        let boxes = text::text_blocks(&doc, 0).unwrap();
        assert_eq!(boxes.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), ["Date", "Plain"]);
        for new in ["Dates", "Dated"] {
            text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle { color, ..Default::default() }).unwrap();
            let at = strikes(&doc, new);
            assert!(at.len() == 2 && (at[1] - at[0] - 0.24).abs() < 0.02, "{new}: {at:?}");
            assert_eq!(text::text_blocks(&doc, 0).unwrap().len(), 2);
        }
        assert!(strikes(&doc, "Da").is_empty() && strikes(&doc, "te").is_empty());
        text::rewrite_block(&mut doc, 0, 1, Some("Plainer"), &text::BlockStyle::default()).unwrap();
        assert_eq!(strikes(&doc, "Plainer").len(), 1);
    }
    let mut doc = multi_stream_page(&[content]);
    text::translate_blocks(&mut doc, 0, &[0], [0.0, -50.0]).unwrap();
    assert!(text::text_lines(&doc, 0).unwrap().iter().filter(|l| l.text != "Plain").all(|l| l.origin_baseline() < 651.0));
}

/// A mail printed on a Mac strikes each run four times, so the last strike of one run is drawn
/// right before those of the next.
#[test]
fn every_strike_of_a_text_goes_with_it() {
    let four = |text: &str, x: f64| [0.0, 0.17, 0.17, 0.34].map(|by| format!("BT /F1 12 Tf {} 700 Td ({text}) Tj ET ", x + by)).concat();
    let mut doc = multi_stream_page(&[&format!("{}{}", four("Monday", 72.0), four("noon", 118.0))]);
    assert_eq!(text::text_blocks(&doc, 0).unwrap().len(), 1);
    text::rewrite_block(&mut doc, 0, 0, Some("Monday night"), &text::BlockStyle::default()).unwrap();
    let lines = text::text_lines(&doc, 0).unwrap();
    assert!(lines.iter().all(|l| l.text.trim() == "Monday night"), "{lines:?}");
    let at: Vec<f64> = lines.iter().map(|l| ((l.rect[0] - 72.0) * 100.0).round() / 100.0).collect();
    assert_eq!(at, [0.0, 0.17, 0.34]);
}

/// A browser names its regular and its bold the same (`Inter-Regular`), and only the weight in the
/// descriptor tells them apart: a letter the regular lacks is not taken from the bold.
#[test]
fn a_letter_is_not_taken_from_a_bolder_font_of_the_same_name() {
    let (ab, cd): (&[_], &[_]) = (&[(32, "space", 250), (97, "a", 500), (98, "b", 500)], &[(99, "c", 500), (100, "d", 500)]);
    let content = "BT /F1 20 Tf 72 700 Td (ab ) Tj /F3 20 Tf (cd) Tj /F1 20 Tf 0 -24 Td (ba ) Tj /F3 20 Tf (dc) Tj ET";
    for (weight, second) in [(700, false), (400, true)] {
        let mut doc = type3_subsets(content, 0, &[ab, cd, cd]);
        doc.update_dict(pdfcraft_cos::ObjRef::new(6, 0), |font| {
            let mut descriptor = Dict::new();
            descriptor.set(b"FontName".to_vec(), Object::name("AAAAAA+Inter"));
            descriptor.set(b"Flags".to_vec(), Object::Int(32));
            descriptor.set(b"FontWeight".to_vec(), Object::Int(weight));
            font.set(b"FontDescriptor".to_vec(), Object::Dict(descriptor));
        })
        .unwrap();
        let draft = text::text_blocks(&doc, 0).unwrap()[0].editor_text.replacen("ab", "ba", 1);
        text::replace_block(&mut doc, 0, 0, &draft).unwrap();
        let drawn = page_content(&doc);
        assert!(drawn.contains("/F2") == second && drawn.contains("(cd) Tj"), "{weight}: {drawn}");
    }
}

/// A list's text stands apart from its number by a move, not by spaces. An edit wrote one space
/// there, and the text slid up to the number.
#[test]
fn the_text_of_a_list_item_stays_where_it_is_after_its_number() {
    let item = "BT /F1 12 Tf 72 700 Td (1.) Tj 24 0 Td (Bring a towel with you) Tj 0 -14 Td (and a bottle of water) Tj ET";
    for content in [item, "BT /F1 12 Tf 72 700 Td (1.) Tj 24 0 Td (Bring a towel with you) Tj ET"] {
        let mut doc = multi_stream_page(&[content]);
        for (from, to) in [("towel", "jacket"), ("jacket", "hat"), ("1.", "2.")] {
            let blocks = text::text_blocks(&doc, 0).unwrap();
            assert_eq!(blocks.len(), 1, "{blocks:?}");
            text::replace_block(&mut doc, 0, 0, &blocks[0].editor_text.replacen(from, to, 1)).unwrap();
            let line = &text::text_lines(&doc, 0).unwrap()[0];
            assert!(line.text.contains(to) && (line.ink[1][0] - 96.0).abs() < 0.1, "{from}: {line:?}");
        }
    }
}

/// Justified text is drawn with wider spaces; an edit wrote its letters wider instead.
#[test]
fn the_letters_of_justified_text_keep_their_width() {
    let content = "BT /F1 12 Tf 72 700 Td [(We) -900 (sail) -900 (out) -900 (at) -900 (nine)] TJ 0 -14 Td (and we are back at noon) Tj ET";
    let mut doc = multi_stream_page(&[content]);
    let width = |doc: &Document| text::text_lines(doc, 0).unwrap()[0].ink.iter().map(|ink| ink[2] - ink[0]).collect::<Vec<_>>();
    let (drawn, end) = (width(&doc), text::text_lines(&doc, 0).unwrap()[0].rect[2]);
    let draft = text::text_blocks(&doc, 0).unwrap()[0].editor_text.replacen("nine", "nein", 1);
    text::replace_block(&mut doc, 0, 0, &draft).unwrap();
    assert!(width(&doc).iter().zip(&drawn).all(|(a, b)| (a - b).abs() < 0.1), "{:?} {drawn:?}", width(&doc));
    assert!((text::text_lines(&doc, 0).unwrap()[0].rect[2] - end).abs() < 0.1);
}

/// A tagged file marks each row by itself. An edit of one row parted it from the others, so the
/// next click took a part of the paragraph.
#[test]
fn a_tagged_paragraph_stays_one_box_when_a_row_of_it_is_edited() {
    let row = |n: u32, y: u32, text: &str| format!("/Span <</MCID {n}>> BDC BT /F1 12 Tf 72 {y} Td [({text}) 12] TJ ET EMC ");
    let content = [row(0, 700, "We sail out at nine"), row(1, 686, "and come back at noon"), row(2, 672, "or a bit later")].concat();
    for (from, to) in [("nine", "ten"), ("noon", "one"), ("later", "early")] {
        let mut doc = multi_stream_page(&[&content]);
        for (from, to) in [(from, to), ("sail", "swim")] {
            let blocks = text::text_blocks(&doc, 0).unwrap();
            assert_eq!(blocks.len(), 1, "{from}: {blocks:?}");
            text::replace_block(&mut doc, 0, 0, &blocks[0].editor_text.replacen(from, to, 1)).unwrap();
        }
        let blocks = text::text_blocks(&doc, 0).unwrap();
        assert_eq!((blocks.len(), blocks[0].rows.len()), (1, 3), "{from}: {blocks:?}");
    }
}

/// A paragraph that opens halfway a text object: its rewritten row is drawn before that object, and
/// the marker that should hold the rows together opened after it.
#[test]
fn a_paragraph_that_starts_halfway_a_text_object_stays_one_box() {
    let content = "BT /F1 16 Tf 1 0 0 1 72 740 Tm (Heading) Tj ET BT 1 0 0 1 72 700 Tm /F1 12 Tf (We sail out at nine) Tj 1 0 0 1 72 686 Tm (and come back at noon) Tj 1 0 0 1 72 640 Tm (Something else) Tj ET";
    for (from, to) in [("nine", "ten"), ("noon", "one")] {
        let mut doc = multi_stream_page(&[content]);
        let blocks = text::text_blocks(&doc, 0).unwrap();
        let index = blocks.iter().position(|b| b.text.starts_with("We")).unwrap();
        text::replace_block(&mut doc, 0, index, &blocks[index].editor_text.replacen(from, to, 1)).unwrap();
        let after = text::text_blocks(&doc, 0).unwrap();
        assert_eq!(after.len(), blocks.len(), "{from}: {after:?}");
    }
}

/// The bullet of a list item can be drawn in a scale of its own; the text's is what counts.
#[test]
fn a_bullet_fitted_to_its_place_stays_with_the_rows_under_it() {
    let rows = |scale: u32| {
        format!(
            "BT /F1 12 Tf {scale} Tz 72 700 Td (- ) Tj ET 0.2 g BT /F1 12 Tf 100 Tz 90 700 Td (Bring a towel with you) Tj 0 -14 Td (and a bottle of water) Tj ET"
        )
    };
    for scale in [100, 88] {
        let blocks = text::text_blocks(&multi_stream_page(&[&rows(scale)]), 0).unwrap();
        assert_eq!(blocks.len(), 1, "{scale}: {blocks:?}");
    }
}

/// A design's title is drawn over its own shadow, in another colour. An edit took the shadow away
/// with the old text and drew the new text without one. A white copy right under the text, which a
/// printer driver leaves, is no shadow.
#[test]
fn a_shadow_goes_along_with_its_text() {
    let page = |x: f64, y: f64| {
        format!(
            "0.5 g BT /F1 40 Tf {x} {y} Td (Sail on) Tj 0 -44 Td (the waves) Tj ET 1 0 0 rg BT /F1 40 Tf 72 700 Td (Sail on) Tj 0 -44 Td (the waves) Tj ET"
        )
    };
    let drawn = |doc: &Document, color: [f64; 3]| {
        let lines = text::text_lines(doc, 0).unwrap();
        let mut found: Vec<_> = lines.into_iter().filter(|l| l.color == color).map(|l| (l.text, l.rect.map(f64::round))).collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    };
    let (grey, red) = ([0.5; 3], [1.0, 0.0, 0.0]);
    let mut doc = multi_stream_page(&[&page(74.0, 698.0)]);
    for (from, to) in [("Sail", "Row"), ("waves", "sea")] {
        let blocks = text::text_blocks(&doc, 0).unwrap();
        let (index, block) = blocks.iter().enumerate().find(|(_, b)| b.color == red).unwrap();
        text::replace_block(&mut doc, 0, index, &block.editor_text.replacen(from, to, 1)).unwrap();
        let (under, over) = (drawn(&doc, grey), drawn(&doc, red));
        assert!(over.iter().any(|(text, _)| text.contains(to)), "{over:?}");
        let moved: Vec<_> = over.iter().map(|(text, r)| (text.clone(), [r[0] + 2.0, r[1] - 2.0, r[2] + 2.0, r[3] - 2.0])).collect();
        assert_eq!(under, moved, "{from}");
    }
    let mut doc = multi_stream_page(&[&page(72.0, 700.0)]);
    let blocks = text::text_blocks(&doc, 0).unwrap();
    let (index, block) = blocks.iter().enumerate().find(|(_, b)| b.color == red).unwrap();
    text::replace_block(&mut doc, 0, index, &block.editor_text.replacen("Sail", "Row", 1)).unwrap();
    assert!(drawn(&doc, grey).iter().all(|(text, _)| text == "the waves"), "{:?}", drawn(&doc, grey));
}

/// A word typed over another keeps that word's look. It took the look of the word before it.
#[test]
fn a_word_typed_over_another_keeps_its_own_colour() {
    let content = "BT /F1 12 Tf 72 700 Td 1 0 0 rg (Unit B ) Tj 0 g (number ) Tj 0 0 1 rg (1207) Tj ET";
    for (from, to) in [("number", "rebmun"), ("number", "nr"), ("number", "number of")] {
        let mut doc = multi_stream_page(&[content]);
        let draft = text::text_blocks(&doc, 0).unwrap()[0].editor_text.replacen(from, to, 1);
        text::replace_block(&mut doc, 0, 0, &draft).unwrap();
        let black: String = text::text_lines(&doc, 0).unwrap().into_iter().filter(|l| l.color == [0.0; 3]).map(|l| l.text).collect();
        assert_eq!(black.trim(), to);
    }
}

/// A row that sticks out of the paragraph's box by a hair (here the widest one, whose second run
/// starts a little before the first one's end) is measured too wide for it. An edit of another row wrapped its last word.
#[test]
fn a_row_the_edit_leaves_alone_does_not_wrap() {
    let content = "BT /F1 12 Tf 72 700 Td (Dear John,) Tj 0 -14 Td (October:) Tj 0.2 g 45 0 Td ( the month they revised again) Tj 0 g -45 -14 Td (and so on) Tj ET BT /F1 12 Tf 284.7 686 Td (Beside it) Tj ET";
    let mut doc = multi_stream_page(&[content]);
    let rows = |doc: &Document| {
        let mut rows: Vec<_> = text::text_lines(doc, 0).unwrap().into_iter().map(|l| (l.rect[1].round(), l.text.trim().to_string())).collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        rows
    };
    let before = rows(&doc);
    let draft = text::text_blocks(&doc, 0).unwrap()[0].editor_text.replacen("John", "Jane", 1);
    text::replace_block(&mut doc, 0, 0, &draft).unwrap();
    assert_eq!(rows(&doc).get(1..), before.get(1..));
}

/// A form draws the boxes to tick in one go and the words beside them in another. The boxes are no
/// line of text: a cross typed over the first one pulled the second over the word between them.
#[test]
fn a_cross_over_one_box_leaves_the_next_one_where_it_is() {
    // The words are drawn one by one, or as one text with blanks where the second box is.
    for words in ["(figs) Tj 28 0 Td (pears) Tj", "(figs     pears) Tj"] {
        let content = format!("BT /F1 9 Tf 50 700 Td (o) Tj 28 0 Td (o) Tj ET BT /F1 9 Tf 57 700 Td {words} ET");
        let mut doc = multi_stream_page(&[&content]);
        let at = |doc: &pdfcraft_cos::Document| {
            let lines = text::text_lines(doc, 0).unwrap();
            lines.iter().map(|l| (l.text.trim().to_string(), l.rect[0].round())).filter(|(text, _)| text != "o" && text != "X").collect::<Vec<_>>()
        };
        let boxes = |doc: &pdfcraft_cos::Document| {
            text::text_lines(doc, 0).unwrap().iter().filter(|l| l.text.contains(['o', 'X'])).map(|l| l.rect[0].round()).collect::<Vec<_>>()
        };
        let words = at(&doc);
        assert_eq!(boxes(&doc), [50.0, 78.0]);
        let blocks = text::text_blocks(&doc, 0).unwrap();
        let first = blocks.iter().position(|b| b.text.trim() == "o").unwrap();
        text::replace_block(&mut doc, 0, first, "X").unwrap();
        assert_eq!(boxes(&doc), [50.0, 78.0]);
        assert_eq!(at(&doc), words);
    }
}

/// A short list item has one gap, the one after its letter, and nothing to compare it with. It
/// closed up to a plain space.
#[test]
fn the_gap_after_the_letter_of_a_one_word_item_stays() {
    let mut doc = multi_stream_page(&["BT /F1 12 Tf 72 700 Td (c.) Tj 14.5 0 Td (Colours:) Tj ET"]);
    let starts = |doc: &pdfcraft_cos::Document| {
        let lines = text::text_lines(doc, 0).unwrap();
        lines.iter().flat_map(|l| l.ink.iter().map(|ink| ink[0])).collect::<Vec<_>>()
    };
    assert!((starts(&doc).last().unwrap() - 86.5).abs() < 0.1, "{:?}", starts(&doc));
    let block = text::text_blocks(&doc, 0).unwrap().remove(0);
    text::replace_block(&mut doc, 0, 0, &block.editor_text.replace("Colours", "Shapes")).unwrap();
    assert!((starts(&doc).last().unwrap() - 86.5).abs() < 0.1, "{:?}", starts(&doc));
}

/// Two boxes to tick are one text with the room for a word between them. That one gap is far wider
/// than a space, and stays when a cross is typed over the first box.
#[test]
fn a_lone_gap_wider_than_any_space_stays() {
    let mut doc = multi_stream_page(&["BT /F1 9 Tf 50 700 Td [(o) -4000 ( o)] TJ ET"]);
    let last =
        |doc: &pdfcraft_cos::Document| text::text_lines(doc, 0).unwrap().iter().flat_map(|l| l.ink.iter().map(|ink| ink[0])).fold(0.0, f64::max);
    let before = last(&doc);
    assert!(before > 90.0, "{before}");
    let text = text::text_blocks(&doc, 0).unwrap().remove(0).editor_text;
    text::replace_block(&mut doc, 0, 0, &text.replacen('o', "x", 1)).unwrap();
    assert!((last(&doc) - before).abs() < 1.0, "{before} {}", last(&doc));
}

/// The words added to a text with one wide gap have plain spaces between them.
#[test]
fn words_typed_after_a_lone_gap_have_plain_spaces() {
    for (content, from, to) in [
        ("BT /F1 12 Tf 72 700 Td (c.) Tj 16 0 Td (Colours:) Tj ET", "Colours:", "Colours and more"),
        ("BT /F1 12 Tf 72 700 Td [(o) -900 ( o)] TJ ET", "o", "o and more"),
    ] {
        let mut doc = multi_stream_page(&[content]);
        let text = text::text_blocks(&doc, 0).unwrap().remove(0).editor_text;
        let at = text.rfind(from).unwrap();
        text::replace_block(&mut doc, 0, 0, &format!("{}{to}", &text[..at])).unwrap();
        let mut ink: Vec<_> = text::text_lines(&doc, 0).unwrap().into_iter().flat_map(|l| l.ink).collect();
        ink.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let gaps: Vec<_> = ink.windows(2).map(|pair| pair[1][0] - pair[0][2]).collect();
        let plain = pdfcraft_fonts::Std14::Helvetica.text_width(" ", 12.0);
        assert!(gaps.iter().rev().take(2).all(|gap| (gap - plain).abs() < 0.2), "{text:?}: {gaps:?}");
    }
}

/// A statement of one entry: a long amount leaves little more than a space before it, and one row
/// makes no column by itself. The headings over it tell the two cells apart. Without them it is a
/// line of text.
#[test]
fn one_row_under_headings_is_told_apart_like_a_column() {
    let row = "BT /F1 12 Tf 72 680 Td (Transfer) Tj ET BT /F1 12 Tf 130 680 Td (-204.517,36) Tj ET";
    let end = 130.0 + pdfcraft_fonts::Std14::Helvetica.text_width("-204.517,36", 12.0);
    let from = end - pdfcraft_fonts::Std14::Helvetica.text_width("Amount", 12.0);
    let headed = format!("BT /F1 12 Tf 72 720 Td (Type) Tj ET BT /F1 12 Tf {from:.3} 720 Td (Amount) Tj ET {row}");
    let texts = |content: &str| text::text_blocks(&multi_stream_page(&[content]), 0).unwrap().into_iter().map(|b| b.text).collect::<Vec<_>>();
    assert!(texts(&headed).contains(&"-204.517,36".to_string()), "{:?}", texts(&headed));
    assert_eq!(texts(row), ["Transfer -204.517,36"]);
}

/// A word more made a paragraph a row longer, written over the one under it.
#[test]
fn a_paragraph_that_grows_stays_off_the_text_under_it() {
    let body = "BT /F1 12 Tf 72 700 Td (We sail out at nine in the morning and) Tj 0 -14 Td (come back at noon or a bit later on) Tj ET ";
    let new = "We sail out at nine in the morning and\ncome back at noon or a bit later on all of us";
    let note = "BT /F1 9 Tf 72 667 Td (Bring a towel and sun cream) Tj ET";
    let edge = format!("{note} 282 600 m 282 750 l S");
    // Wider where there is room, else narrower; with nothing under it a row more is no harm.
    for (under, rows, narrower) in [(note, 2, false), (edge.as_str(), 2, true), ("", 3, false)] {
        let mut doc = multi_stream_page(&[&format!("{body}{under}")]);
        let wide = text::text_lines(&doc, 0).unwrap()[0].rect[2];
        text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle::default()).unwrap();
        let lines = text::text_lines(&doc, 0).unwrap();
        let blocks = text::text_blocks(&doc, 0).unwrap();
        assert_eq!((blocks[0].rows.len(), lines[0].rect[2] < wide - 2.0), (rows, narrower), "{blocks:?}");
    }
}

/// A word more in a paragraph broke its row in two and left the rest as it was.
#[test]
fn running_text_is_broken_anew_when_a_row_grows() {
    let rows = [
        "We sail out at nine in the morning and we",
        "come back at noon or a bit later, so that",
        "everybody has the time to swim at the reef",
        "and to have lunch.",
    ];
    let set = |spread: [f64; 4]| {
        let shown: String = rows.iter().zip(spread).map(|(row, tw)| format!("{tw} Tw ({row}) Tj 0 -14 Td ")).collect();
        multi_stream_page(&[&format!("BT /F1 12 Tf 72 700 Td {shown} ET")])
    };
    let width = |doc: &Document, i: usize| text::text_lines(doc, 0).unwrap()[i].rect[2] - 72.0;
    let ragged = set([0.0; 4]);
    let most = (0..3).map(|i| width(&ragged, i)).fold(0.0, f64::max);
    let even = set([0, 1, 2]
        .map(|i| (most - width(&ragged, i)) / rows[i].matches(' ').count() as f64)
        .into_iter()
        .chain([0.0])
        .collect::<Vec<_>>()
        .try_into()
        .unwrap());
    let new = rows.join("\n").replace("at nine", "at nine or ten");
    for (mut doc, justified) in [(ragged, false), (even, true)] {
        text::rewrite_block(&mut doc, 0, 0, Some(&new), &text::BlockStyle::default()).unwrap();
        let block = text::text_blocks(&doc, 0).unwrap().remove(0);
        assert_eq!(block.text, new.replace('\n', " "));
        assert!(block.rows.len() == 4, "{block:?}");
        let ends: Vec<f64> = (0..3).map(|i| width(&doc, i)).collect();
        assert!(ends.iter().all(|end| *end < most + 1.0 && *end > most * if justified { 0.99 } else { 0.7 }), "{ends:?} {most}");
    }
}

/// At its smallest it is set narrower still.
#[test]
fn text_far_too_long_is_set_narrow_at_its_smallest() {
    let mut doc = multi_stream_page(&["BT /F1 12 Tf 72 700 Td (Lunch) Tj ET BT /F1 12 Tf 172 700 Td ($ 240,00) Tj ET"]);
    let new = "Lunch on board with drinks, fruit and dessert for all of the guests";
    text::rewrite_block(&mut doc, 0, 0, Some(new), &text::BlockStyle::default()).unwrap();
    let lines = text::text_lines(&doc, 0).unwrap();
    let line = lines.iter().find(|l| l.text == new).unwrap_or_else(|| panic!("{lines:?}"));
    assert!(line.rect[2] < 172.0 && (line.size - 5.0).abs() < 0.01, "{:?} {}", line.rect, line.size);
}

/// Labels well apart became one box once three of them were in one font.
#[test]
fn rows_far_apart_stay_boxes_of_their_own() {
    let rows = |step: f64| (0..4).map(|i| format!("BT /F1 12 Tf 72 {} Td (Label {i}) Tj ET ", 700.0 - step * f64::from(i))).collect::<String>();
    let boxes = |step: f64| text::text_blocks(&multi_stream_page(&[&rows(step)]), 0).unwrap().len();
    assert_eq!(boxes(33.0), 4);
    // Double spacing is still one paragraph.
    assert_eq!(boxes(29.0), 1);
}

/// macOS starts a text object where the letters' spacing changes by a hair: a word with a hyphen was
/// three boxes.
#[test]
fn a_word_drawn_in_parts_with_a_hair_of_spacing_between_them_is_one_box() {
    let object = |x: f64, spacing: f64, text: &str| format!("BT {spacing} Tc 12 0 0 12 {x} 700 Tm /F1 1 Tf ({text}) Tj ET ");
    let end = |content: &str| text::text_lines(&multi_stream_page(&[content]), 0).unwrap().iter().map(|line| line.rect[2]).fold(0.0, f64::max);
    let drawn = |spacings: [f64; 3]| {
        let mut content = object(72.0, spacings[0], "We keep twenty");
        for (spacing, text) in spacings.into_iter().skip(1).zip(["-", "five percent of it"]) {
            content.push_str(&object(end(&content), spacing, text));
        }
        multi_stream_page(&[&content])
    };
    let texts = |doc: &Document| text::text_blocks(doc, 0).unwrap().into_iter().map(|block| block.text).collect::<Vec<_>>();
    let mut doc = drawn([-0.0024, 0.0, -0.0031]);
    assert_eq!(texts(&doc), ["We keep twenty-five percent of it"]);
    text::rewrite_block(&mut doc, 0, 0, Some("We keep thirty-five percent of it"), &text::BlockStyle::default()).unwrap();
    assert_eq!(texts(&doc), ["We keep thirty-five percent of it"]);
    assert_eq!(texts(&drawn([0.0, 0.1, 0.0])).len(), 3, "a label spaced out on purpose");
}

/// Word marks a link by itself, and the text before and after it: a sentence with an address in it
/// was three boxes. The structure tree says the three are one paragraph. Another paragraph right
/// under it stays one of its own.
#[test]
fn a_link_in_a_tagged_sentence_stays_in_its_paragraph() {
    let content = "/P <</MCID 0>> BDC BT /F1 12 Tf 72 700 Td (If I object, I will write to ) Tj ET EMC \
        /Span <</MCID 1>> BDC BT /F1 12 Tf 72 686 Td (mail@example.com) Tj ET EMC \
        /P <</MCID 2>> BDC BT /F1 12 Tf 172 686 Td ( with my name in it.) Tj ET EMC \
        /P <</MCID 3>> BDC BT /F1 12 Tf 72 672 Td (The next paragraph.) Tj ET EMC";
    let tagged = |tree: bool| {
        let mut doc = multi_stream_page(&[content]);
        let mut element = |role: &str, parent: Option<pdfcraft_cos::ObjRef>| {
            let mut dict = Dict::new();
            dict.set(b"S".to_vec(), Object::name(role));
            if let Some(parent) = parent {
                dict.set(b"P".to_vec(), Object::Ref(parent));
            }
            doc.add(Object::Dict(dict))
        };
        let paragraph = element("Body", None);
        let link = element("Link", Some(paragraph));
        let next = element("Body", None);
        let (mut root, mut parents, mut roles) = (Dict::new(), Dict::new(), Dict::new());
        let of = [paragraph, link, paragraph, next].map(Object::Ref).to_vec();
        parents.set(b"Nums".to_vec(), Object::Array(vec![Object::Int(0), Object::Array(of)]));
        roles.set(b"Body".to_vec(), Object::name("P"));
        root.set(b"ParentTree".to_vec(), Object::Dict(parents));
        root.set(b"RoleMap".to_vec(), Object::Dict(roles));
        if tree {
            let root = doc.add(Object::Dict(root));
            let catalog = doc.root().unwrap();
            doc.update_dict(catalog, |catalog| catalog.set(b"StructTreeRoot".to_vec(), Object::Ref(root))).unwrap();
            let page = pdfcraft_model::pages(&doc)[0].obj;
            doc.update_dict(page, |page| page.set(b"StructParents".to_vec(), Object::Int(0))).unwrap();
        }
        doc
    };
    let texts = |doc: &Document| text::text_blocks(doc, 0).unwrap().into_iter().map(|block| block.text).collect::<Vec<_>>();
    assert_eq!(texts(&tagged(false)).len(), 4, "nothing tells they are one");
    let sentence = "If I object, I will write to mail@example.com with my name in it.";
    for (from, to) in [("object", "agree"), ("mail@example.com", "post@example.com"), ("my name", "your name")] {
        let mut doc = tagged(true);
        assert_eq!(texts(&doc), [sentence, "The next paragraph."]);
        for (from, to) in [(from, to), ("will", "shall")] {
            let draft = text::text_blocks(&doc, 0).unwrap()[0].editor_text.replacen(from, to, 1);
            text::replace_block(&mut doc, 0, 0, &draft).unwrap();
        }
        let mut after = texts(&doc);
        after.sort();
        assert_eq!(after, [sentence.replacen(from, to, 1).replacen("will", "shall", 1), "The next paragraph.".to_owned()], "{from}");
    }
}

/// A row of a table drawn in one go, with jumps from column to column, was one box: an edit of one
/// cell was an edit of them all. What the page shows stays where it was.
#[test]
fn the_columns_of_a_row_drawn_in_one_go_are_boxes_of_their_own() {
    let rows = [("Invoice Number", "AB1234", "77,77"), ("Invoice Date", "1 May", "33,33"), ("Period", "August", "222,22")];
    let start = multi_stream_page(&[
        "BT /F1 10 Tf 72 700 Td (Invoice Number) Tj 0 -14 Td (Invoice Date) Tj 0 -14 Td (Period) Tj 0 -14 Td (AB1234) Tj 0 -14 Td (1 May) Tj 0 -14 Td (August) Tj ET",
    ]);
    let widths: Vec<f64> = text::text_lines(&start, 0).unwrap().iter().map(|line| line.rect[2] - line.rect[0]).collect();
    let mut content = "BT /F1 10 Tf 72 700 Td ".to_owned();
    for (i, (label, value, amount)) in rows.iter().enumerate() {
        // The second column starts 120 points after the first, the third 90 after that.
        let jump = |column: f64, i: usize| (widths[i] - column) * 100.0;
        content.push_str(&format!("[({label}) {} ({value}) {} ({amount})] TJ 0 -14 Td ", jump(120.0, i), jump(90.0, i + 3)));
    }
    let mut doc = multi_stream_page(&[&(content + "ET")]);
    let place = |doc: &Document, text: &str| {
        let lines = text::text_lines(doc, 0).unwrap();
        lines.iter().find(|line| line.text == text).unwrap_or_else(|| panic!("{text}: {lines:?}")).rect.map(|v| (v * 10.0).round() / 10.0)
    };
    assert_eq!([place(&doc, "AB1234")[0], place(&doc, "August")[0], place(&doc, "33,33")[0]], [192.0, 192.0, 282.0]);
    let kept: Vec<_> = ["Invoice Number", "77,77", "1 May", "Period"].map(|text| place(&doc, text)).to_vec();
    let blocks = text::text_blocks(&doc, 0).unwrap();
    let index = blocks.iter().position(|block| block.text == "AB1234").unwrap_or_else(|| panic!("{blocks:?}"));
    text::replace_block(&mut doc, 0, index, "NL2027").unwrap();
    assert_eq!(place(&doc, "NL2027")[0], 192.0);
    assert_eq!(["Invoice Number", "77,77", "1 May", "Period"].map(|text| place(&doc, text)).to_vec(), kept);
}

/// Words of a justified line are moved apart too, and stay one line.
#[test]
fn a_justified_line_drawn_in_one_go_stays_one_line() {
    let doc = multi_stream_page(&["BT /F1 10 Tf 72 700 Td [(We ) -400 (sail ) -380 (out ) -390 (at) -700 (nine)] TJ ET"]);
    let lines = text::text_lines(&doc, 0).unwrap();
    assert_eq!(lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>(), ["We sail out at nine"]);
}

/// Two words moved to both margins of a justified column are a line of it, however far apart.
#[test]
fn a_justified_line_of_two_words_stays_in_its_paragraph() {
    let width = |text: &str| pdfcraft_fonts::Std14::Helvetica.text_width(text, 10.0);
    let above = "The boat leaves at nine from the long pier and";
    let jump = (width("passengers") + width("are") - width(above)) * 100.0;
    let content = format!("BT /F1 10 Tf 72 700 Td ({above}) Tj 0 -12 Td [(passengers) {jump} (are)] TJ 0 -12 Td (kindly asked to be early) Tj ET");
    let blocks = text::text_blocks(&multi_stream_page(&[&content]), 0).unwrap();
    assert_eq!(blocks.iter().map(|block| block.rows.len()).collect::<Vec<_>>(), [3], "{blocks:?}");
}

/// A picture drawn after such a row is still the one that is found and moved.
#[test]
fn a_picture_after_a_row_drawn_in_one_go_is_the_one_moved() {
    let mut doc = multi_stream_page(&["BT /F1 10 Tf 72 700 Td [(Total) -9000 (77,77) -9000 (EUR)] TJ ET q 50 0 0 40 100 300 cm /Im0 Do Q"]);
    let image = {
        let mut dict = Dict::new();
        for (key, value) in [
            ("Subtype", Object::name("Image")),
            ("ColorSpace", Object::name("DeviceGray")),
            ("BitsPerComponent", Object::Int(8)),
            ("Width", Object::Int(1)),
            ("Height", Object::Int(1)),
        ] {
            dict.set(key.as_bytes().to_vec(), value);
        }
        doc.add(Object::Stream(Stream::from_raw(dict, vec![0])))
    };
    let page = pdfcraft_model::pages(&doc)[0].obj;
    doc.update_dict(page, |page| {
        let mut resources = page.get(b"Resources").and_then(Object::as_dict).cloned().unwrap();
        let mut xobjects = Dict::new();
        xobjects.set(b"Im0".to_vec(), Object::Ref(image));
        resources.set(b"XObject".to_vec(), Object::Dict(xobjects));
        page.set(b"Resources".to_vec(), Object::Dict(resources));
    })
    .unwrap();
    let found = images::page_images(&doc, 0).unwrap();
    assert_eq!(found.len(), 1);
    images::change_image(&mut doc, 0, 0, &images::ImageChange::Transform([1.0, 0.0, 0.0, 1.0, 100.0, 0.0])).unwrap();
    let left = |doc: &Document| images::page_images(doc, 0).unwrap()[0].rect[0];
    assert!((left(&doc) - 200.0).abs() < 0.01, "{}", left(&doc));
    // Selected together with one of the cells, both move and the other cells stay.
    let start = |doc: &Document, text: &str| text::text_lines(doc, 0).unwrap().iter().find(|line| line.text == text).unwrap().rect[0];
    let before = ["Total", "77,77", "EUR"].map(|text| start(&doc, text));
    let cell = text::text_blocks(&doc, 0).unwrap().iter().position(|block| block.text == "77,77").unwrap();
    let targets = [(ObjectKind::Text, cell), (ObjectKind::Image, 0)].map(|(kind, index)| ObjectTarget { kind, index });
    move_objects(&mut doc, 0, &targets, [5.0, 0.0]).unwrap();
    assert!((left(&doc) - 205.0).abs() < 0.01, "{}", left(&doc));
    let moved = ["Total", "77,77", "EUR"].map(|text| start(&doc, text));
    assert!(moved.iter().zip([0.0, 5.0, 0.0]).zip(before).all(|((now, by), was)| (now - was - by).abs() < 0.01), "{before:?} {moved:?}");
}

/// A page in a font with two forms of each digit: the usual one at its ASCII code, half an em wide,
/// and a wide one from `\260` on.
fn page_with_wide_digits(content: &str) -> Document {
    let digits: String = (0..10).map(|d| format!("<{:02X}> <{:04X}> ", 0xB0 + d, 0x30 + d)).collect();
    let cmap = format!(
        "begincmap 1 begincodespacerange <00> <FF> endcodespacerange 1 beginbfrange <20> <7E> <0020> endbfrange 10 beginbfchar {digits}endbfchar endcmap"
    );
    let widths: String = (32..=0xB9).map(|code| if code >= 0xB0 { "800 " } else { "500 " }).collect();
    let objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 800] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".into(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        format!("<< /Type /Font /Subtype /Type1 /BaseFont /ABCDEF+TwoDigits /FirstChar 32 /LastChar 185 /Widths [{widths}] /ToUnicode 6 0 R >>"),
        format!("<< /Length {} >>\nstream\n{cmap}\nendstream", cmap.len()),
    ];
    build(&objs.iter().map(String::as_str).collect::<Vec<_>>())
}

/// The codes the page shows, whatever operators they are in.
fn shown_codes(doc: &Document) -> Vec<u8> {
    let ops = pdfcraft_content::parse(&page_content_bytes(doc, 0)).ops;
    let strings = ops.iter().filter(|op| op.is("Tj")).filter_map(|op| match op.operands.first() {
        Some(Object::String(s)) => Some(s.bytes.clone()),
        _ => None,
    });
    strings.flatten().collect()
}

/// A browser numbers a list in digits of one width and writes the text in the font's usual ones. An
/// edit of the text leaves the number, and where the text starts, as they are.
#[test]
fn a_number_keeps_the_form_of_its_digits() {
    let mut doc = page_with_wide_digits("BT /F1 10 Tf 72 700 Td (\\261. Take 1 of these) Tj ET");
    let before = text::text_lines(&doc, 0).unwrap().remove(0).ink;
    text::replace_block(&mut doc, 0, 0, "1. Take 1 of those").unwrap();
    let after: Vec<_> = text::text_lines(&doc, 0).unwrap().into_iter().flat_map(|line| line.ink).collect();
    assert_eq!(shown_codes(&doc), b"\xB1. Take 1 of those");
    // The number and its stop may be two boxes now: every word still starts where it did.
    let starts_in = |at: f64| after.iter().any(|word| (word[0] - at).abs() < 0.05);
    assert!(before.iter().all(|word| starts_in(word[0])), "{before:?} {after:?}");
    // And again, from what the edit wrote.
    text::replace_block(&mut doc, 0, 0, "1. Take 1 of them").unwrap();
    assert_eq!(shown_codes(&doc), b"\xB1. Take 1 of them");
}

/// A digit typed in a number takes the form of the ones beside it; one in the text doesn't.
#[test]
fn a_typed_digit_takes_the_form_of_its_number() {
    for (to, codes) in [("Sum 1795 for 8", &b"Sum \xB1\xB7\xB9\xB5 for 8"[..]), ("Sum 1235 for 84", b"Sum \xB1\xB2\xB3\xB5 for 84")] {
        let mut doc = page_with_wide_digits("BT /F1 10 Tf 72 700 Td (Sum \\261\\262\\263\\265 for 8) Tj ET");
        text::replace_block(&mut doc, 0, 0, to).unwrap();
        assert_eq!(shown_codes(&doc), codes, "{to}");
        assert_eq!(text::text_lines(&doc, 0).unwrap().into_iter().map(|line| line.text).collect::<String>(), to);
    }
}

/// A subset font can have glyphs its PDF gives no character, such as the `ti` of `Inspection` at
/// `\300` here. An edit beside one leaves it on the page; only typing over it takes it away.
#[test]
fn a_glyph_without_a_character_stays_on_the_page() {
    let content = "BT /F1 10 Tf 72 700 Td (Inspec\\300on of the old sec\\300on) Tj ET";
    let page = || {
        let mut doc = page_with_wide_digits(content);
        doc.update_dict(pdfcraft_cos::ObjRef::new(5, 0), |font| {
            font.set(b"LastChar".to_vec(), Object::Int(0xC0));
            let widths = (32..=0xC0).map(|code| Object::Int(if code == 0xC0 { 700 } else { 500 })).collect();
            font.set(b"Widths".to_vec(), Object::Array(widths));
        })
        .unwrap();
        doc
    };
    let text = text::text_blocks(&page(), 0).unwrap().remove(0).editor_text;
    assert_eq!(text, "Inspec\u{FFFD}on of the old sec\u{FFFD}on");
    for (to, codes) in [
        ("Inspec\u{FFFD}on of the new sec\u{FFFD}on", &b"Inspec\xC0on of the new sec\xC0on"[..]),
        ("My inspec\u{FFFD}on of one new sec\u{FFFD}on here", b"My inspec\xC0on of one new sec\xC0on here"),
        ("Inspection of the old sec\u{FFFD}on", b"Inspection of the old sec\xC0on"),
    ] {
        let mut doc = page();
        text::replace_block(&mut doc, 0, 0, to).unwrap();
        assert_eq!(String::from_utf8_lossy(&shown_codes(&doc)), String::from_utf8_lossy(codes));
        assert_eq!(text::text_blocks(&doc, 0).unwrap().remove(0).editor_text, to);
    }
    // Words moved or copied take it along.
    let mut doc = page();
    text::replace_block(&mut doc, 0, 0, "sec\u{FFFD}on of the old Inspec\u{FFFD}on and sec\u{FFFD}on").unwrap();
    assert_eq!(shown_codes(&doc), b"sec\xC0on of the old Inspec\xC0on and sec\xC0on");
    // A page without one can't show it.
    let error = text::replace_block(&mut page_with_wide_digits("BT /F1 10 Tf 72 700 Td (A word) Tj ET"), 0, 0, "A \u{FFFD} word");
    let error = error.unwrap_err().to_string();
    assert!(error.contains("doesn't name"), "{error}");
}

/// The arrow between two words in the standard Symbol font is part of the text, and stays in an edit.
#[test]
fn an_arrow_in_the_symbol_font_stays_in_the_text() {
    let mut doc = page("BT /F1 12 Tf 72 700 Td (From here ) Tj /F2 12 Tf (\\256) Tj /F1 12 Tf ( to there) Tj ET", "Symbol");
    doc.update_dict(pdfcraft_cos::ObjRef::new(6, 0), |font| {
        font.remove(b"Encoding");
    })
    .unwrap();
    assert_eq!(text::text_blocks(&doc, 0).unwrap().remove(0).editor_text, "From here → to there");
    text::replace_block(&mut doc, 0, 0, "From home → to there").unwrap();
    assert_eq!(text::text_blocks(&doc, 0).unwrap().remove(0).editor_text, "From home → to there");
    assert!(shown_codes(&doc).contains(&0xAE));
}

/// A row justified by moving each space wider keeps its width when a word in it changes.
#[test]
fn a_justified_row_of_one_font_keeps_the_room_between_its_words() {
    let content = "BT /F1 10 Tf 72 700 Td [(The)-350( cover)-350( does)-350( not)-350( reach)-350( the)-350( sea )] TJ ET";
    let mut doc = page(content, "Helvetica");
    let right = |doc: &Document| text::text_lines(doc, 0).unwrap()[0].ink.last().unwrap()[2];
    let before = right(&doc);
    text::replace_block(&mut doc, 0, 0, "The cover deos not reach the sea ").unwrap();
    assert!((right(&doc) - before).abs() < 0.5, "{before} {}", right(&doc));
}

/// Each pair of letters keeps the kerning the page gives it: the words an edit leaves alone stay
/// where they are, also those before the changed one.
#[test]
fn letters_keep_their_own_kerning_in_an_edit() {
    let content = "BT /F1 36 Tf 72 700 Td [(T)120(o)15(w)40(ar)10(ds A)90(V)90(A)70(T)110(A old house)] TJ ET";
    let mut doc = page(content, "Helvetica");
    let words = |doc: &Document| -> Vec<[f64; 4]> { text::text_lines(doc, 0).unwrap()[0].ink.clone() };
    let before = words(&doc);
    text::replace_block(&mut doc, 0, 0, "Towards AVATA odl house").unwrap();
    let after = words(&doc);
    assert_eq!(text::text_lines(&doc, 0).unwrap()[0].text, "Towards AVATA odl house");
    assert_eq!(before.len(), after.len());
    for (a, b) in before.iter().zip(&after) {
        assert!((a[0] - b[0]).abs() < 0.3 && (a[2] - b[2]).abs() < 0.3, "{before:?}\n{after:?}");
    }
}

/// A scan's text layer places each word by itself, with letter spacing of its own. The spacing of
/// the first word is not that of the line.
#[test]
fn words_placed_one_by_one_stay_where_they_are() {
    let content = "BT /F1 1 Tf 0.05 Tc 9 0 0 9 72 700 Tm (parcel ) Tj 0 Tc 9 0 0 9 101.81 700 Tm (42: ) Tj -0.035 Tc 8.8 0 0 9 116.92 700 Tm (green ) Tj 0.014 Tc 9 0 0 9 140.44 700 Tm (tree ) Tj -0.02 Tc 9 0 0 9 159.05 700 Tm (farm ) Tj ET";
    let mut doc = page(content, "Helvetica");
    let words = |doc: &Document| -> Vec<[f64; 4]> { text::text_lines(doc, 0).unwrap()[0].ink.clone() };
    let before = words(&doc);
    text::replace_block(&mut doc, 0, 0, "parcel 42: green teer farm ").unwrap();
    let after = words(&doc);
    for (a, b) in before.iter().zip(&after) {
        assert!((a[0] - b[0]).abs() < 1.5, "{before:?}\n{after:?}\n{}", String::from_utf8_lossy(&page_content_bytes(&doc, 0)));
    }
}

/// A centred heading has the room on both sides of it to grow in.
#[test]
fn a_centred_heading_stays_on_its_row_when_a_word_grows() {
    let mut doc = page("BT /F1 10 Tf 258 700 Td (Agreed and signed) Tj ET", "Helvetica");
    let middle = |doc: &Document| text::text_lines(doc, 0).unwrap().iter().map(|line| (line.rect[0] + line.rect[2]) / 2.0).collect::<Vec<_>>();
    let before = middle(&doc);
    text::replace_block(&mut doc, 0, 0, "Agreed upon and signed").unwrap();
    let after = middle(&doc);
    assert!(after.len() == 1 && (before[0] - after[0]).abs() < 0.5, "{before:?} {after:?}");
}

/// A browser shows each letter by itself and moves the next one: its kerning is in the moves.
#[test]
fn letters_shown_one_by_one_keep_their_kerning() {
    // Helvetica's widths at 36 points, but for the kerned pairs of AVATA.
    let moves = [
        ("A", 21.3),
        ("V", 21.3),
        ("A", 21.3),
        ("T", 19.3),
        ("A", 24.0),
        (" ", 10.0),
        ("o", 20.0),
        ("l", 8.0),
        ("d", 20.0),
        (" ", 10.0),
        ("s", 18.0),
        ("e", 20.0),
        ("a", 20.0),
    ];
    let shown: String = moves.iter().map(|(letter, width)| format!("({letter}) Tj {width} 0 Td ")).collect();
    let mut doc = page(&format!("BT /F1 36 Tf 72 700 Td {shown} ET"), "Helvetica");
    let edges = |doc: &Document| text::text_lines(doc, 0).unwrap()[0].ink.iter().fold([f64::MAX, f64::MIN], |b, r| [b[0].min(r[0]), b[1].max(r[2])]);
    let before = edges(&doc);
    text::replace_block(&mut doc, 0, 0, "AVATA odl sea").unwrap();
    let after = edges(&doc);
    assert_eq!(text::text_lines(&doc, 0).unwrap()[0].text, "AVATA odl sea");
    assert!((before[0] - after[0]).abs() < 0.3 && (before[1] - after[1]).abs() < 0.3, "{before:?} {after:?}");
    assert!(String::from_utf8_lossy(&page_content_bytes(&doc, 0)).contains("100 Tz"), "its letters keep their width");
}

/// A subset can have a letter at code 32, where a space usually is. It is ink like any other.
#[test]
fn a_letter_at_the_code_of_a_space_is_part_of_its_word() {
    let mut doc = page("BT /F1 10 Tf 72 700 Td [(ne er)-500(say)-500(ne er)] TJ ET", "ABCDEF+Helvetica");
    doc.update_dict(pdfcraft_cos::ObjRef::new(5, 0), |font| {
        let differences = Object::Array(vec![Object::Int(32), Object::name("v")]);
        let mut encoding = pdfcraft_cos::Dict::new();
        encoding.set(b"Differences".to_vec(), differences);
        font.set(b"Encoding".to_vec(), Object::Dict(encoding));
    })
    .unwrap();
    let line = text::text_lines(&doc, 0).unwrap().remove(0);
    assert_eq!((line.text.as_str(), line.ink.len()), ("never say never", 3), "{:?}", line.ink);
    // Nor does the room between the words widen it.
    text::replace_block(&mut doc, 0, 0, "never yas never").unwrap();
    let after = text::text_lines(&doc, 0).unwrap().remove(0);
    assert_eq!(after.text, "never yas never");
    for (a, b) in line.ink.iter().zip(&after.ink) {
        assert!((a[0] - b[0]).abs() < 0.3 && (a[2] - b[2]).abs() < 0.3, "{:?} {:?}", line.ink, after.ink);
    }
}

/// A page scanned a hair askew has its text at that slant, word by word. An edit keeps the words in
/// their places and the row at its slant.
#[test]
fn a_row_scanned_a_hair_askew_keeps_its_words_and_its_slant() {
    let words = [("parcel", 72.0), ("42:", 100.5), ("green", 118.0), ("tree", 145.0), ("farm", 166.0), ("gate", 400.0)];
    let slant = 0.006;
    let shown: String = words
        .iter()
        .zip([0.05, 0.0, -0.03, 0.01, -0.02, 0.04])
        .map(|((word, x), spacing)| format!("{spacing} Tc 9 {} {} 9 {x} {} Tm ({word} ) Tj ", 9.0 * slant, -9.0 * slant, 700.0 + (x - 72.0) * slant))
        .collect();
    for count in [5, 6] {
        let shown = if count == 6 { shown.clone() } else { shown.split("0.04 Tc").next().unwrap().to_string() };
        let mut doc = page(&format!("BT /F1 1 Tf {shown} ET"), "Helvetica");
        let ink = |doc: &Document| -> Vec<[f64; 4]> { text::text_lines(doc, 0).unwrap().into_iter().flat_map(|line| line.ink).collect() };
        let before = ink(&doc);
        let draft = text::text_blocks(&doc, 0).unwrap().remove(0).editor_text.replace("tree", "teer");
        text::replace_block(&mut doc, 0, 0, &draft).unwrap();
        let after = ink(&doc);
        assert_eq!(before.len(), after.len());
        for (a, b) in before.iter().zip(&after) {
            assert!((a[0] - b[0]).abs() < 1.5 && (a[1] - b[1]).abs() < 0.2, "{before:?}\n{after:?}");
        }
    }
}

/// A mail's header sets the name of a field and its colon as objects that touch: no label of its own
/// starts with a colon.
#[test]
fn a_colon_against_its_word_is_in_one_box_with_it() {
    // "Date" is 19.008 points wide in Helvetica at 9.
    let content = "q 1 0 0 1 72 700 cm BT /F1 9 Tf (Date) Tj ET Q q 1 0 0 1 91.008 700 cm BT /F1 9 Tf (:) Tj ET Q \
        q 1 0 0 1 98 700 cm BT /F1 9 Tf (the first of May) Tj ET Q";
    let doc = page(content, "Helvetica");
    let blocks = text::text_blocks(&doc, 0).unwrap();
    assert_eq!(blocks.iter().map(|block| block.editor_text.as_str()).collect::<Vec<_>>(), ["Date: the first of May"]);
}

/// A bold heading under two rows with more room above it stays a box of its own, also once an edit
/// has put one of the rows in a text object of its own.
#[test]
fn a_bold_heading_stays_out_of_the_rows_an_edit_rewrote() {
    let content = "BT /Standard <</MCID 0>> BDC /F1 8 Tf 77 760 Td (A sum of money) Tj 0 -60 Td [(Number)-90( of)-90( days)] TJ EMC \
        /Standard <</MCID 1>> BDC 0 -12 TD (Name of the sender) Tj EMC ET /Standard <</MCID 2>> BDC BT /F2 9 Tf 72 672.5 Td (More terms) Tj ET EMC";
    let mut doc = page(content, "Helvetica-Bold");
    let boxes = |doc: &Document| text::text_blocks(doc, 0).unwrap().iter().map(|block| block.rows.len()).collect::<Vec<_>>();
    let before = boxes(&doc);
    assert_eq!(before, [1, 2, 1]);
    text::replace_block(&mut doc, 0, 1, "Number of syad\nName of the sender").unwrap();
    assert_eq!(boxes(&doc), before, "{}", String::from_utf8_lossy(&page_content_bytes(&doc, 0)));
}

/// The space between a bold word and the text after it can be a little more or less than a space of
/// either: what follows stays where it is.
#[test]
fn text_after_a_bold_word_stays_in_its_place() {
    for left in [120.12, 122.92] {
        let content = format!(
            "BT /F2 11 Tf 72 700 Td (Traveller) Tj ET BT /F1 11 Tf 117.859 700 Td ( ) Tj ET q 1 0 0 1 {left} 700 cm BT /F1 11 Tf (is anyone on the boat) Tj ET Q"
        );
        let mut doc = page(&content, "Helvetica-Bold");
        let ink = |doc: &Document| -> Vec<f64> { text::text_lines(doc, 0).unwrap().iter().flat_map(|line| line.ink.iter().map(|r| r[0])).collect() };
        let before = ink(&doc);
        let blocks = text::text_blocks(&doc, 0).unwrap();
        assert_eq!(blocks.len(), 1);
        text::replace_block(&mut doc, 0, 0, &blocks[0].editor_text.replace("boat", "ship")).unwrap();
        let after = ink(&doc);
        assert_eq!(before.len(), after.len());
        assert!(before.iter().zip(&after).all(|(a, b)| (a - b).abs() < 0.3), "{before:?} {after:?}");
    }
}

/// A word with its space in a text object of its own, in a subset that has no space to show: the
/// space is as wide as the page leaves it, and the letters aren't squeezed to make up for it.
#[test]
fn a_word_by_itself_keeps_the_width_of_its_letters() {
    let content = "q 1 0 0 1 72 700 cm BT /F2 12 Tf (ba) Tj [-278] TJ ET Q q 1 0 0 1 88.68 700 cm BT /F2 12 Tf (ab) Tj ET Q";
    let mut doc = text_page(content);
    let before: Vec<f64> = text::text_lines(&doc, 0).unwrap().iter().flat_map(|line| line.ink.iter().flat_map(|r| [r[0], r[2]])).collect();
    let text = text::text_blocks(&doc, 0).unwrap().remove(0).editor_text;
    text::replace_block(&mut doc, 0, 0, &text.replace("ab", "bb")).unwrap();
    let after: Vec<f64> = text::text_lines(&doc, 0).unwrap().iter().flat_map(|line| line.ink.iter().flat_map(|r| [r[0], r[2]])).collect();
    assert!(before.len() == after.len() && before.iter().zip(&after).take(3).all(|(a, b)| (a - b).abs() < 0.2), "{text:?} {before:?} {after:?}");
}

/// A list's number, the space after it in another font and its text at a tab stop are one box, and stay
/// one after an edit.
#[test]
fn a_number_and_its_text_at_a_tab_stop_stay_one_box() {
    let content = "BT /F1 12 Tf 72 700 Td (1.) Tj ET BT /F2 12 Tf 82.008 700 Td ( ) Tj ET BT /F2 12 Tf 101 700 Td (Crew and galley ) Tj ET";
    let mut doc = page(content, "Helvetica-Bold");
    let boxes = |doc: &Document| text::text_blocks(doc, 0).unwrap().iter().map(|block| block.editor_text.clone()).collect::<Vec<_>>();
    assert_eq!(boxes(&doc), ["1. Crew and galley "]);
    text::replace_block(&mut doc, 0, 0, "1. Crew and yellag ").unwrap();
    assert_eq!(boxes(&doc), ["1. Crew and yellag "], "{}", String::from_utf8_lossy(&page_content_bytes(&doc, 0)));
}

/// A list item whose middle happens to fall on the page's is not centred: an edit that made it wider or
/// narrower moved its number.
#[test]
fn a_list_item_in_the_middle_of_the_page_is_not_centred() {
    let text = "Crews meet before sailing";
    let wide = 12.0 * 11.4;
    let at = 300.0 - (wide + 22.0) / 2.0;
    // Each in a clip of its own, as Word's printer writes them.
    let content = format!(
        "q 0 0 600 800 re W n BT /F1 12 Tf {at} 700 Td (f\\)) Tj ET Q q 0 0 600 800 re W n BT /F1 12 Tf {} 700 Td ({text}) Tj ET Q",
        at + 22.0
    );
    let centred = |content: &str| {
        let doc = page(content, "Helvetica-Bold");
        let (lines, blocks) = (text::text_lines(&doc, 0).unwrap(), text::text_blocks(&doc, 0).unwrap());
        assert_eq!(blocks.len(), 1);
        text::is_centred_block(&blocks[0], &lines, 300.0, 12.0)
    };
    assert!(!centred(&content));
    // A heading with its number a space before it can well be.
    assert!(centred("BT /F1 12 Tf 245 700 Td (1. Crews and sailing) Tj ET"));
}

/// Adobe Scan flushes a page's content and leaves out the last block and the checksum: nothing of it is
/// missing, and its words can be selected and moved as they could be edited.
#[test]
fn objects_on_a_page_whose_content_was_only_flushed_can_be_moved() {
    let content = b"BT 3 Tr /F1 12 Tf 72 700 Td (Crew and galley) Tj ET";
    let len = content.len() as u16;
    let mut raw = vec![0x78, 0x01, 0x00];
    raw.extend(len.to_le_bytes());
    raw.extend((!len).to_le_bytes());
    raw.extend(content);
    raw.extend([0x00, 0x00, 0x00, 0xff, 0xff]);
    let mut doc = text_page("");
    let mut dict = Dict::new();
    dict.set(b"Filter".to_vec(), Object::name("FlateDecode"));
    let stream = doc.add(Object::Stream(pdfcraft_cos::Stream::from_raw(dict, raw)));
    let page = pdfcraft_model::pages(&doc)[0].obj;
    doc.update_dict(page, |d| d.set(b"Contents".to_vec(), Object::Ref(stream))).unwrap();
    let left = |doc: &Document| text::text_blocks(doc, 0).unwrap()[0].rect[0];
    let (before, objects) = (left(&doc), crate::editable_objects(&doc, 0).unwrap());
    assert_eq!(objects.len(), 1);
    crate::move_objects(&mut doc, 0, &[objects[0].target], [30.0, 0.0]).unwrap();
    assert!((left(&doc) - before - 30.0).abs() < 0.01);
}
