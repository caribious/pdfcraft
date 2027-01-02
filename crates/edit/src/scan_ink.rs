//! The ink of a word lifted off a scan, as it lies on the page where the word was moved to: a picture
//! that goes with the word's invisible text, over one that closes the paper where it was. Neither is
//! a picture of the page to select ([`crate::page_images`] leaves them out).

use pdfcraft_content::{Matrix, Op, num};
use pdfcraft_cos::{Dict, Document, ObjRef, Object, Stream};

use crate::EditError;
use crate::place::{contents, place_tagged, stream_tag, tagged};

const INK: &str = "ScanInk";
const COVER: &str = "ScanCover";
/// The entry of a lifted picture that keeps it out of the page's pictures.
const LIFTED: &[u8] = b"PCLifted";
/// The entry of an [`INK`] stream that says which word it is: the word's box in user space.
const WORD: &[u8] = b"PCWord";

/// Ink lifted off a scan: two pictures of one place on the page.
#[derive(Clone, Copy, Debug)]
pub struct LiftedInk {
    /// The box of the word's paragraph, in user space.
    pub word: [f64; 4],
    pub ink: ObjRef,
    /// What closes the paper it was lifted from; `None` for a pasted copy, which left no place.
    pub cover: Option<ObjRef>,
    /// The unit square → where both pictures were taken, in user space.
    pub place: [f64; 6],
}

pub(crate) fn is_lifted(image: &Dict) -> bool {
    image.get(LIFTED).is_some()
}

fn name_of(picture: ObjRef) -> Vec<u8> {
    format!("PCInk{}", picture.num).into_bytes()
}

fn shift(rect: [f64; 4], [dx, dy]: [f64; 2]) -> [f64; 4] {
    [rect[0] + dx, rect[1] + dy, rect[2] + dx, rect[3] + dy]
}

fn page_of(doc: &Document, page: usize) -> Result<pdfcraft_model::Page, EditError> {
    pdfcraft_model::pages(doc).into_iter().nth(page).ok_or_else(|| EditError::Invalid(format!("there is no page {}", page + 1)))
}

fn ink_stream(picture: Vec<u8>, place: [f64; 6], word: [f64; 4]) -> Stream {
    let mut dict = tagged(INK);
    dict.set(WORD.to_vec(), Object::Array(word.map(Object::Real).to_vec()));
    Stream::flate(dict, &draw(picture, place))
}

fn draw(picture: Vec<u8>, place: [f64; 6]) -> Vec<u8> {
    let ops = [Op::new("q", vec![]), Op::new("cm", place.map(num).to_vec()), Op::new("Do", vec![Object::Name(picture)]), Op::new("Q", vec![])];
    pdfcraft_content::serialize_ops(&ops)
}

/// Put `lifted` on `page`, `offset` (user space) from where it was, and close the paper there. Without
/// an offset the ink is gone.
pub fn place_lifted_ink(doc: &mut Document, page: usize, lifted: &LiftedInk, offset: Option<[f64; 2]>) -> Result<(), EditError> {
    if !lifted.place.iter().chain(&lifted.word).chain(offset.iter().flatten()).all(|v| v.is_finite()) {
        return Err(EditError::Invalid("the scanned word can't be moved there".into()));
    }
    for picture in lifted.cover.into_iter().chain(offset.map(|_| lifted.ink)) {
        doc.update_dict(picture, |d| d.set(LIFTED.to_vec(), Object::Bool(true)))?;
        let p = page_of(doc, page)?;
        let mut res = p.dict.get(b"Resources").map(|r| doc.resolve(r)).and_then(|r| r.as_dict().cloned()).unwrap_or_default();
        let mut pictures = res.get(b"XObject").map(|x| doc.resolve(x)).and_then(|x| x.as_dict().cloned()).unwrap_or_default();
        pictures.set(name_of(picture), Object::Ref(picture));
        res.set(b"XObject".to_vec(), Object::Dict(pictures));
        doc.update_dict(p.obj, |d| d.set(b"Resources".to_vec(), Object::Dict(res)))?;
    }
    if let Some(cover) = lifted.cover {
        let p = page_of(doc, page)?;
        place_tagged(doc, &p, COVER, draw(name_of(cover), lifted.place), false)?;
    }
    let Some(offset) = offset else { return Ok(()) };
    let p = page_of(doc, page)?;
    let moved = Matrix(lifted.place).then(&Matrix([1.0, 0.0, 0.0, 1.0, offset[0], offset[1]])).0;
    let stream = place_tagged(doc, &p, INK, draw(name_of(lifted.ink), moved), false)?;
    let word = shift(lifted.word, offset);
    doc.update_dict(stream, |d| d.set(WORD.to_vec(), Object::Array(word.map(Object::Real).to_vec())))?;
    Ok(())
}

/// The lifted ink on `page` that is the word at `word`: its place in the page's contents.
fn ink_at(doc: &Document, list: &[Object], word: [f64; 4]) -> Option<usize> {
    let near = ((word[3] - word[1]).abs() * 0.02).max(0.05);
    list.iter().rposition(|o| {
        stream_tag(doc, o).as_deref() == Some(INK)
            && doc
                .resolve(o)
                .as_dict()
                .and_then(|d| d.get(WORD))
                .and_then(Object::as_array)
                .is_some_and(|a| a.len() == 4 && a.iter().zip(word).all(|(a, b)| a.as_f64().is_some_and(|a| (a - b).abs() <= near)))
    })
}

/// Move the ink lifted for the word at `word` (its box in user space) by `offset`, if it was; without
/// an offset, take it off the page.
pub fn move_lifted_ink(doc: &mut Document, page: usize, word: [f64; 4], offset: Option<[f64; 2]>) -> Result<bool, EditError> {
    let p = page_of(doc, page)?;
    let mut list = contents(doc, &p)?;
    let Some(at) = ink_at(doc, &list, word) else { return Ok(false) };
    let Some(offset) = offset else {
        list.remove(at);
        doc.update_dict(p.obj, |d| d.set(b"Contents".to_vec(), Object::Array(list)))?;
        return Ok(true);
    };
    let drawn = list.get(at).map(|o| doc.resolve(o)).and_then(|o| match &*o {
        Object::Stream(s) => s.decoded_within(pdfcraft_cos::MAX_PAGE_DECODED).ok().map(|d| d.to_vec()),
        _ => None,
    });
    let ops = drawn.map(|d| pdfcraft_content::parse(&d).ops).unwrap_or_default();
    let place = ops.iter().find(|op| op.is("cm")).and_then(Op::nums::<6>);
    let picture = ops.iter().find(|op| op.is("Do")).and_then(|op| op.name(0)).map(<[u8]>::to_vec);
    let (Some(place), Some(picture)) = (place, picture) else { return Ok(false) };
    let moved = Matrix(place).then(&Matrix([1.0, 0.0, 0.0, 1.0, offset[0], offset[1]])).0;
    let stream = doc.add(Object::Stream(ink_stream(picture, moved, shift(word, offset))));
    if let Some(entry) = list.get_mut(at) {
        *entry = Object::Ref(stream);
    }
    doc.update_dict(p.obj, |d| d.set(b"Contents".to_vec(), Object::Array(list)))?;
    Ok(true)
}

/// Whether the word at `word` (its box in user space) has its ink lifted already.
pub fn has_lifted_ink(doc: &Document, page: usize, word: [f64; 4]) -> bool {
    page_of(doc, page).and_then(|p| contents(&mut doc.clone(), &p)).is_ok_and(|list| ink_at(doc, &list, word).is_some())
}
