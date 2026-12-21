//! Tab and Shift+Tab between Edit text's paragraphs, as between a form's fields.

use pdfcraft_engine::{BlockKey, Document, Edit, TextBlock};
use pdfcraft_render::DocInfo;

use super::{blocks_of, take_paragraph_edit};
use crate::canvas::{PageGeometry, PageSession};

/// Tab (`forward`) or Shift+Tab in the open paragraph: applies it and has the next or previous one open
/// with its text selected, so typing replaces it, as in a form's fields. Past the page's last paragraph
/// comes the first of the next page with any, and past the document's last its first. One not wholly in
/// view is scrolled into it. Returns the applied paragraph's edit.
pub(super) fn tab_from(session: &mut PageSession, doc: &Document, forward: bool, geo: PageGeometry<'_>) -> Option<Edit> {
    let from = session.line_editor.as_ref().map(|e| (e.page, e.block))?;
    let target = beside(session, doc, from, forward);
    let edit = take_paragraph_edit(session);
    if let Some((page, block)) = target {
        let shown = session
            .page_xform(page, geo)
            .map(|xf| xf.user_rect(&doc.info, page, block.rect.map(|v| v as f32)))
            .is_some_and(|r| geo.viewport.contains(r.min) && geo.viewport.contains(r.max));
        if !shown {
            session.pending_page = Some(crate::forms_ui::reveal_target(page, block.rect));
        }
        // It opens once its page is shown, from the document with the edit applied.
        session.pending_text_open = Some((page, BlockKey::of(&block)));
        session.pending_text_select = true;
    }
    edit
}

/// The paragraph after (or before) `from` in reading order, with its page; `None` when it is the only one.
fn beside(session: &PageSession, doc: &Document, from: (usize, usize), forward: bool) -> Option<(usize, TextBlock)> {
    let (page, block) = from;
    let pages = doc.info.pages.len();
    // The page itself comes last again: its paragraphs on the other side of `from`.
    for step in 0..=pages {
        let at = if forward { (page + step) % pages } else { (page + pages - step) % pages };
        let blocks = blocks_of(session, doc, at);
        let mut order = reading_order(&doc.info, at, &blocks, (at == page).then_some(block));
        if !forward {
            order.reverse();
        }
        let start = if step == 0 { order.iter().position(|&i| i == block).map_or(0, |k| k + 1) } else { 0 };
        if let Some(&i) = order.get(start) {
            return ((at, i) != from).then(|| blocks.get(i).cloned()).flatten().map(|b| (at, b));
        }
    }
    None
}

/// The paragraphs of `page` Tab stops at, row by row from the top and left to right within a row, as the
/// page is shown. `keep` stays in the order whatever it holds: it is the open one.
fn reading_order(info: &DocInfo, page: usize, blocks: &[TextBlock], keep: Option<usize>) -> Vec<usize> {
    let Some(p) = info.pages.get(page) else { return Vec::new() };
    let mut boxes: Vec<(usize, [f64; 4])> = blocks
        .iter()
        .enumerate()
        .filter(|(i, b)| Some(*i) == keep || stops(b))
        .map(|(i, b)| {
            let (a, c) = (p.user_to_view_f64(b.rect[0], b.rect[1]), p.user_to_view_f64(b.rect[2], b.rect[3]));
            (i, [a[0].min(c[0]), a[1].min(c[1]), a[0].max(c[0]), a[1].max(c[1])])
        })
        .collect();
    rows(&mut boxes)
}

/// Whether Tab stops at a paragraph: one a click opens, and not a mark OCR read off a drawn line (a lone
/// quote or bar), which a click still opens.
fn stops(b: &TextBlock) -> bool {
    !b.clips && (!b.invisible || b.text.chars().any(char::is_alphanumeric))
}

/// The indices of `boxes` (`[left, top, right, bottom]`, down the page) row by row. A box is in the row of
/// the one that opened it when they share half the taller one's height: words of one line differ a little in
/// height and place, while a tall paragraph is no row for the lines beside it.
fn rows(boxes: &mut Vec<(usize, [f64; 4])>) -> Vec<usize> {
    boxes.sort_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    let mut order = Vec::with_capacity(boxes.len());
    while let Some(&(_, first)) = boxes.first() {
        let in_row = |r: &[f64; 4]| {
            let shared = r[3].min(first[3]) - r[1].max(first[1]);
            r == &first || shared >= (r[3] - r[1]).max(first[3] - first[1]) * 0.5
        };
        let (mut row, rest): (Vec<_>, Vec<_>) = boxes.drain(..).partition(|(_, r)| in_row(r));
        row.sort_by(|(_, a), (_, b)| a[0].total_cmp(&b[0]));
        order.extend(row.into_iter().map(|(i, _)| i));
        *boxes = rest;
    }
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_run_left_to_right_and_top_to_bottom() {
        // The value of the first row sits a little higher than its label; the last box is a tall
        // paragraph beside the second and third rows.
        let mut boxes = vec![
            (0, [50.0, 40.0, 90.0, 52.0]),
            (1, [100.0, 9.0, 180.0, 21.0]),
            (2, [10.0, 40.0, 40.0, 52.0]),
            (3, [10.0, 11.0, 40.0, 22.0]),
            (4, [10.0, 60.0, 40.0, 72.0]),
            (5, [200.0, 39.0, 300.0, 90.0]),
        ];
        assert_eq!(rows(&mut boxes), [3, 1, 5, 2, 0, 4]);
    }

    #[test]
    fn boxes_that_are_not_numbers_end() {
        let nan = [f64::NAN; 4];
        assert_eq!(rows(&mut vec![(0, nan), (1, [0.0, 0.0, 1.0, 1.0]), (2, nan)]).len(), 3);
    }
}
