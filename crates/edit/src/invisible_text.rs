//! The invisible text of a scan: what a scanning app read in the picture, drawn over it unseen.

use pdfcraft_cos::{Document, Object};

use crate::EditError;
use crate::text::{content_streams, joined, page_dict, rewritten_contents, show_side_effects, splice};

/// Whether `page` has text and none of it shows: a text layer over a scan, with no other text beside it.
pub fn only_invisible_text(doc: &Document, page: usize) -> bool {
    crate::text::text_blocks(doc, page).is_ok_and(|blocks| !blocks.is_empty() && blocks.iter().all(|b| b.invisible))
}

/// Take the invisible text off `page`, whose text is all invisible ([`only_invisible_text`]). What the
/// page shows stays as it is. An error, and nothing changed, when some of the text shows or is in a form.
pub fn remove_invisible_text(doc: &mut Document, page: usize) -> Result<(), EditError> {
    if !only_invisible_text(doc, page) {
        return Err(EditError::Invalid("this page has text of its own besides the text read from its picture".into()));
    }
    let p = page_dict(doc, page)?;
    let streams = content_streams(doc, &p.dict)?;
    let pieces = joined(&streams);
    let ops = pieces.parse().ops;
    let data = splice(&pieces, &ops, |index| match ops.get(index) {
        Some(op) if op.is("Tj") || op.is("TJ") || op.is("'") || op.is("\"") => (show_side_effects(op), false),
        _ => (Vec::new(), true),
    });
    let contents = rewritten_contents(doc, &streams, data)?;
    let mut work = doc.clone();
    work.update_dict(p.obj, |d| d.set(b"Contents".to_vec(), contents))?;
    if !crate::text::text_blocks(&work, page)?.is_empty() {
        return Err(EditError::Invalid("the text read from this page's picture can't be taken off it".into()));
    }
    *doc = work;
    Ok(())
}
