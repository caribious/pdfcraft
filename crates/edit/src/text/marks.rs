//! Which marked sequences of a page are parts of one paragraph, by the file's structure tree.
//!
//! A tagged file marks a link in running text by itself, and the text before and after it too: three
//! sequences, which the tree lists under one paragraph.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use pdfcraft_content::Op;
use pdfcraft_cos::{Dict, Document, ObjRef, Object};

/// How deep the parent tree and an element's ancestors are followed.
const MAX_DEPTH: usize = 32;
/// The most nodes of the parent tree read for one page.
const MAX_NODES: usize = 4096;

/// The region of each `/MCID` whose paragraph has more than one.
pub(super) type Paragraphs = Rc<HashMap<i64, usize>>;

/// Whether `tag` marks a paragraph or a heading, or an item or a cell that holds its text itself.
pub(super) fn is_region(tag: &[u8]) -> bool {
    matches!(tag, b"P" | b"H" | b"H1" | b"H2" | b"H3" | b"H4" | b"H5" | b"H6" | b"LI" | b"TD" | b"TH")
}

/// The `/MCID` of a marked sequence written in place.
fn mcid(op: &Op) -> Option<i64> {
    op.is("BDC").then(|| op.operands.get(1)?.as_dict()?.get(b"MCID")?.as_int()).flatten()
}

/// The value of `key` in the number tree `node`.
fn in_tree(doc: &Document, node: &Dict, key: i64, depth: usize, left: &mut usize) -> Option<Object> {
    *left = left.checked_sub(1)?;
    if depth > MAX_DEPTH {
        return None;
    }
    if let Some(nums) = node.get(b"Nums").map(|nums| doc.resolve(nums)) {
        let pairs = nums.as_array()?.chunks_exact(2);
        return pairs.filter(|pair| pair.first().and_then(Object::as_int) == Some(key)).find_map(|pair| pair.get(1).cloned());
    }
    let kids = node.get(b"Kids").map(|kids| doc.resolve(kids))?;
    kids.as_array()?.iter().find_map(|kid| {
        let kid = doc.dict(kid)?;
        let limits = kid.get(b"Limits").map(|limits| doc.resolve(limits));
        let bounds = limits.as_deref().and_then(Object::as_array).and_then(|limits| Some((limits.first()?.as_int()?, limits.get(1)?.as_int()?)));
        bounds.is_none_or(|(low, high)| (low..=high).contains(&key)).then(|| in_tree(doc, &kid, key, depth + 1, left)).flatten()
    })
}

/// The paragraph `element` is in, or is.
fn paragraph_of(doc: &Document, element: &Object, roles: &Dict) -> Option<ObjRef> {
    let mut at = element.as_ref()?;
    for _ in 0..MAX_DEPTH {
        let object = doc.get(at);
        let dict = object.as_dict()?;
        let mut role = dict.get(b"S")?.as_name()?.to_vec();
        for _ in 0..4 {
            match roles.get(&role).and_then(Object::as_name) {
                Some(standard) if !is_region(&role) => role = standard.to_vec(),
                _ => break,
            }
        }
        if is_region(&role) {
            return Some(at);
        }
        at = dict.get(b"P")?.as_ref()?;
    }
    None
}

/// The paragraphs of a page that `ops` draw in more than one marked sequence, at least one of them
/// marked as a paragraph. Empty without a structure tree.
pub(super) fn paragraphs(doc: &Document, page: &Dict, ops: &[Op]) -> Paragraphs {
    read(doc, page, ops).unwrap_or_default().into()
}

fn read(doc: &Document, page: &Dict, ops: &[Op]) -> Option<HashMap<i64, usize>> {
    let key = page.get(b"StructParents").map(|key| doc.resolve(key))?.as_int()?;
    let catalog = doc.get(doc.root()?);
    let root = doc.dict(catalog.as_dict()?.get(b"StructTreeRoot")?)?;
    let roles = root.get(b"RoleMap").and_then(|roles| doc.dict(roles)).unwrap_or_default();
    let parents = in_tree(doc, &doc.dict(root.get(b"ParentTree")?)?, key, 0, &mut { MAX_NODES })?;
    let parents = doc.resolve(&parents);
    let parents = parents.as_array()?;

    let mut seen = HashSet::new();
    let mut found: HashMap<ObjRef, (Vec<i64>, bool)> = HashMap::new();
    for op in ops {
        let Some(mcid) = mcid(op).filter(|mcid| seen.insert(*mcid)) else { continue };
        let element = usize::try_from(mcid).ok().and_then(|at| parents.get(at));
        let Some(paragraph) = element.and_then(|element| paragraph_of(doc, element, &roles)) else { continue };
        let entry = found.entry(paragraph).or_default();
        entry.0.push(mcid);
        entry.1 |= op.name(0).is_some_and(is_region);
    }
    let shared = found.into_values().filter(|(mcids, marked)| *marked && mcids.len() > 1);
    // A region is known by where it opens: these count down from the end, where no operator is.
    let numbered = shared.filter_map(|(mcids, _)| Some((usize::MAX - usize::try_from(*mcids.iter().min()?).ok()?, mcids)));
    Some(numbered.flat_map(|(region, mcids)| mcids.into_iter().map(move |mcid| (mcid, region))).collect())
}

/// The region `op` opens in `paragraphs`.
pub(super) fn region(paragraphs: &Paragraphs, op: &Op) -> Option<usize> {
    paragraphs.get(&mcid(op)?).copied()
}
