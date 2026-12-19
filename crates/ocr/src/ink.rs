//! The ink inside a recognised word's box: the box tightened to it, and how thick its strokes are.
//!
//! A detector's word box is padded: on a scanned policy the boxes were 10–50 % taller than the
//! letters in them. The text layer sizes each word so its letters (cap height or x-height, see
//! `ink_extent`) fill its box, so a padded box set the text too large, and fitting that text to the
//! word's width then squeezed it narrow: an edit of the word redrew it as tall, thin, crowded
//! letters. Tightened to the ink, the box gives the size the scan was printed at.
//!
//! The strokes' thickness, against that size, tells bold from regular type: on the same scan,
//! regular words measured 0.07–0.13 em and bold ones 0.135–0.17 em. A bold word goes into the text
//! layer in Helvetica-Bold, so an edit redraws it bold.

use crate::OcrImage;

/// Below this grey level a pixel is ink.
const INK: u8 = 140;

/// Stroke thickness, in em, from which a word is set bold (see the module docs for the
/// measurements it sits between).
pub const BOLD_STROKE: f64 = 0.132;

/// What [`measure`] finds in a word's box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ink {
    /// The box tightened to the ink, `[left, top, right, bottom]` in image pixels.
    pub rect: [f32; 4],
    /// The median length, in pixels, of the horizontal runs of ink: the strokes' thickness.
    pub stroke: f32,
}

/// The ink in `rect` (image pixels, `[left, top, right, bottom]`), or `None` when there is too
/// little to measure. Rows and columns that are nearly all ink are a ruled line the word sits on or
/// beside, not letters, and their pixels are left out; so is a row or column with a single speck. A box that
/// would shrink to less than half its height is left as it was: what was found is not the word.
pub fn measure(image: &OcrImage, rect: [f32; 4]) -> Option<Ink> {
    let [l, t, r, b] = rect;
    if !(l.is_finite() && t.is_finite() && r.is_finite() && b.is_finite()) || r <= l || b <= t {
        return None;
    }
    let (x0, y0) = (l.floor().max(0.0) as i64, t.floor().max(0.0) as i64);
    let (x1, y1) = (r.ceil().min(image.width() as f32) as i64, b.ceil().min(image.height() as f32) as i64);
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if w < 2 || h < 2 {
        return None;
    }
    let ink = |x: i64, y: i64| image.gray(x, y).is_some_and(|g| g < INK);
    // Rules first: a row or column that is nearly all ink. Their pixels are no letter's, and
    // left in they would make every row a border crosses count as ink.
    let rule_rows: Vec<bool> = (y0..y1).map(|y| (x0..x1).filter(|&x| ink(x, y)).count() as i64 * 10 >= w * 9).collect();
    let rule_cols: Vec<bool> = (x0..x1).map(|x| (y0..y1).filter(|&y| ink(x, y)).count() as i64 * 10 >= h * 9).collect();
    let on_rule = |x: i64, y: i64| {
        rule_rows.get(usize::try_from(y - y0).unwrap_or(usize::MAX)).copied().unwrap_or(false)
            || rule_cols.get(usize::try_from(x - x0).unwrap_or(usize::MAX)).copied().unwrap_or(false)
    };
    let dark = |x: i64, y: i64| ink(x, y) && !on_rule(x, y);
    // A row (column) counts when it holds at least two ink pixels off the rules.
    let row = |y: i64| (x0..x1).filter(|&x| dark(x, y)).count() >= 2;
    let col = |x: i64| (y0..y1).filter(|&y| dark(x, y)).count() >= 2;
    let rows: Vec<i64> = (y0..y1).filter(|&y| row(y)).collect();
    let cols: Vec<i64> = (x0..x1).filter(|&x| col(x)).collect();
    let (&top, &bottom, &left, &right) = (rows.first()?, rows.last()?, cols.first()?, cols.last()?);
    let ink_h = bottom.saturating_sub(top).saturating_add(1);
    if ink_h * 2 < h {
        return None;
    }
    let mut runs: Vec<i64> = Vec::new();
    for &y in &rows {
        let mut n = 0i64;
        for x in left..=right.saturating_add(1) {
            if x <= right && dark(x, y) {
                n = n.saturating_add(1);
            } else if n > 0 {
                runs.push(n);
                n = 0;
            }
        }
    }
    runs.sort_unstable();
    let stroke = *runs.get(runs.len() / 2)? as f32;
    Some(Ink { rect: [left as f32, top as f32, right.saturating_add(1) as f32, bottom.saturating_add(1) as f32], stroke })
}

/// The strokes' thickness in em: `ink.stroke` against the size `text` is set at when its ink
/// spans the box ([`crate::ink_extent`]).
pub fn stroke_em(text: &str, ink: &Ink) -> f64 {
    let (top, bottom) = crate::ink_extent(text);
    let height = f64::from(ink.rect[3] - ink.rect[1]);
    if height > 0.0 { f64::from(ink.stroke) * (top - bottom) / height } else { 0.0 }
}

/// Whether `text`, whose ink is `ink`, is set in bold type.
pub fn is_bold(text: &str, ink: &Ink) -> bool {
    stroke_em(text, ink) >= BOLD_STROKE
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white image `w` × `h` with black rectangles `[left, top, right, bottom)`.
    fn image(w: u32, h: u32, ink: &[[u32; 4]]) -> OcrImage {
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        for &[l, t, r, b] in ink {
            for y in t..b {
                for x in l..r {
                    let o = ((y * w + x) * 4) as usize;
                    rgba[o..o + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        }
        OcrImage::new(w, h, rgba).unwrap()
    }

    /// Three upright strokes of `stroke` pixels, 30 high: the stems of a capital word.
    fn stems(stroke: u32) -> Vec<[u32; 4]> {
        [20, 40, 60].iter().map(|&x| [x, 20, x + stroke, 50]).collect()
    }

    #[test]
    fn a_padded_box_is_tightened_to_its_ink() {
        let img = image(100, 80, &stems(4));
        let ink = measure(&img, [5.0, 5.0, 95.0, 65.0]).unwrap();
        assert_eq!(ink.rect, [20.0, 20.0, 64.0, 50.0]);
        assert_eq!(ink.stroke, 4.0);
    }

    /// Stems of 0.096 em read regular, of 0.144 em bold (a capital word 30 px tall is set at
    /// 30 / 0.718 = 41.8 px).
    #[test]
    fn thick_strokes_are_bold_and_thin_ones_are_not() {
        let regular = measure(&image(100, 80, &stems(4)), [5.0, 5.0, 95.0, 65.0]).unwrap();
        let bold = measure(&image(100, 80, &stems(6)), [5.0, 5.0, 95.0, 65.0]).unwrap();
        assert!(!is_bold("HIH", &regular), "{}", stroke_em("HIH", &regular));
        assert!(is_bold("HIH", &bold), "{}", stroke_em("HIH", &bold));
    }

    /// A table rule under the word and a border beside it are no part of the letters.
    #[test]
    fn rules_in_the_box_are_left_out() {
        let mut ink = stems(4);
        ink.push([5, 58, 95, 60]); // a rule across the whole box
        ink.push([90, 5, 92, 65]); // a border down the whole box
        let found = measure(&image(100, 80, &ink), [5.0, 5.0, 95.0, 65.0]).unwrap();
        assert_eq!(found.rect, [20.0, 20.0, 64.0, 50.0]);
    }

    /// Nothing to measure: an empty box, a box with no ink, or one whose ink is a speck far
    /// smaller than the box.
    #[test]
    fn too_little_ink_is_nothing() {
        let img = image(100, 80, &[[50, 40, 52, 42]]);
        assert_eq!(measure(&img, [5.0, 5.0, 5.0, 65.0]), None);
        assert_eq!(measure(&image(100, 80, &[]), [5.0, 5.0, 95.0, 65.0]), None);
        assert_eq!(measure(&img, [5.0, 5.0, 95.0, 65.0]), None);
        assert_eq!(measure(&img, [f32::NAN, 5.0, 95.0, 65.0]), None);
    }
}
