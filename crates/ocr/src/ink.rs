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
//!
//! The ends of the strokes tell serif type from sans ([`is_serif`]), and the word's width against
//! its letters' own the spacing between them ([`spacing`]): a name painted on a hull in spaced
//! serif capitals goes into the layer in Times with that spacing, so an edit of it keeps its look
//! rather than coming back as Helvetica stretched to the old width.

use crate::OcrImage;

/// Below this grey level a pixel is ink.
const INK: u8 = 140;
/// How far past the box (pixels) a rule is looked for: a rule runs on, a letter does not.
const RUN_ON: i64 = 3;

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

/// A word's box in whole pixels, with which of its rows and columns are ruled lines.
struct Grid<'a> {
    image: &'a OcrImage,
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    rule_rows: Vec<bool>,
    rule_cols: Vec<bool>,
}

impl<'a> Grid<'a> {
    fn of(image: &'a OcrImage, rect: [f32; 4]) -> Option<Self> {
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
        // Rules: a row or column that is nearly all ink. Their pixels are no letter's, and left in
        // they would make every row a border crosses count as ink. A rule also runs on past the
        // box at both ends; a letter's stem, which can be as tall as a box cut to the letters,
        // stops at its edges.
        let past = |a: i64, b: i64, on: &dyn Fn(i64) -> bool| (1..=RUN_ON).any(|d| on(a - d)) && (1..=RUN_ON).any(|d| on(b - 1 + d));
        let rule_rows = (y0..y1).map(|y| (x0..x1).filter(|&x| ink(x, y)).count() as i64 * 10 >= w * 9 && past(x0, x1, &|x| ink(x, y))).collect();
        // The blur round a heavy stem runs on a little too, at both ends; a rule beside it goes on well past one.
        let far = (h / 4).max(RUN_ON + 1);
        let rule_cols = (x0..x1)
            .map(|x| {
                let on = |y: i64| ink(x, y);
                (y0..y1).filter(|&y| on(y)).count() as i64 * 10 >= h * 9 && past(y0, y1, &on) && (on(y0 - far) || on(y1 - 1 + far))
            })
            .collect();
        Some(Grid { image, x0, y0, x1, y1, rule_rows, rule_cols })
    }

    fn ink(&self, x: i64, y: i64) -> bool {
        self.image.gray(x, y).is_some_and(|g| g < INK)
    }

    fn on_rule(&self, x: i64, y: i64) -> bool {
        let at = |v: &Vec<bool>, i: i64| usize::try_from(i).ok().and_then(|i| v.get(i)).copied().unwrap_or(false);
        at(&self.rule_rows, y - self.y0) || at(&self.rule_cols, x - self.x0)
    }
}

/// Whether the "word" in `rect` is a ruled line and nothing else: a table border beside a word reads
/// as "|" or "l", and a cell's underline as "_". Such a word must not be in the text layer: it
/// joins the words beside it, and an edit that leaves it out painted the border away with them.
pub fn is_rule(image: &OcrImage, rect: [f32; 4]) -> bool {
    let Some(g) = Grid::of(image, rect) else { return false };
    let (mut on, mut off) = (0usize, 0usize);
    for y in g.y0..g.y1 {
        for x in g.x0..g.x1 {
            if g.ink(x, y) {
                if g.on_rule(x, y) { on += 1 } else { off += 1 }
            }
        }
    }
    // A speck or two of blur beside the rule is still only the rule.
    on > 0 && off * 20 <= on
}

/// `rect`, a word's box, with the whole of the letters its sides cut through: the reader drew it from the middle of
/// a first letter, whose other half stayed on the page when the word was replaced. A side goes on while there is ink
/// beside it, not past the boxes of `others` and by no more than most of the word's height: what goes on further is no letter.
pub fn whole(image: &OcrImage, rect: [f32; 4], others: &[[f32; 4]]) -> [f32; 4] {
    let most = (rect[3] - rect[1]) * 0.7;
    // Closer than this, the two are read as one word.
    let space = (rect[3] - rect[1]) * 0.25;
    let free = [rect[0] - most, rect[2] + most];
    let (mut from, mut to) = (rect[0] - most, rect[2] + most);
    for o in others.iter().filter(|o| **o != rect && o[1].max(rect[1]) < o[3].min(rect[3])) {
        let middle = (rect[0] + rect[2]) / 2.0;
        if (o[0] + o[2]) / 2.0 < middle {
            from = from.max((o[2] + space).min(rect[0]));
        } else {
            to = to.min((o[0] - space).max(rect[2]));
        }
    }
    let Some(g) = Grid::of(image, [from.max(0.0), rect[1], to, rect[3]]) else { return rect };
    let inked = |x: i64| (g.y0..g.y1).filter(|&y| g.ink(x, y) && !g.on_rule(x, y)).count() >= 2;
    let (left, right) = (rect[0].floor().max(0.0) as i64, rect[2].ceil() as i64 - 1);
    // Letters of one word stand closer than words do: a whole letter left out is the word's as well. Not where
    // another word is near, whose own first letter may be the one left out.
    let gap = ((rect[3] - rect[1]) * 0.1) as i64;
    let side = |from: i64, step: i64, end: i64, gap: i64| {
        let (mut x, mut last, mut blank) = (from, None, 0);
        while (x - end) * step <= 0 && blank <= gap {
            if inked(x) {
                (last, blank) = (Some(x), 0);
            } else {
                blank += 1;
            }
            x += step;
        }
        // Ink all the way to where it was looked for is a drawing or another word, not the rest of a letter.
        last.filter(|last| *last != from && *last != end)
    };
    let first = side(left, -1, g.x0, if from > free[0] { 0 } else { gap }).map_or(rect[0], |x| x as f32);
    let last = side(right, 1, g.x1 - 1, if to < free[1] { 0 } else { gap }).map_or(rect[2], |x| (x + 1) as f32);
    [first.min(rect[0]), rect[1], last.max(rect[2]), rect[3]]
}

/// The ink in `rect` (image pixels, `[left, top, right, bottom]`), or `None` when there is too
/// little to measure. Rows and columns that are nearly all ink are a ruled line the word sits on or
/// beside, not letters, and their pixels are left out; so is a row or column with a single speck, and
/// a short line apart from the letters, above or below them (the edge of a frame or a drawing that
/// crosses the box). A box that would shrink to less than half its height is left as it was, what
/// was found is not the word, unless the ink runs across the box: then the reader drew the box
/// too tall round a line of letters.
pub fn measure(image: &OcrImage, rect: [f32; 4]) -> Option<Ink> {
    let g = Grid::of(image, rect)?;
    let (x0, y0, x1, y1, h) = (g.x0, g.y0, g.x1, g.y1, g.y1 - g.y0);
    let dark = |x: i64, y: i64| g.ink(x, y) && !g.on_rule(x, y);
    // A row (column) counts when it holds at least two ink pixels off the rules.
    let row = |y: i64| (x0..x1).filter(|&x| dark(x, y)).count() >= 2;
    let rows: Vec<i64> = (y0..y1).filter(|&y| row(y)).collect();
    let rows = without_stray_lines(&rows, &dark, x0, x1);
    let (&top, &bottom) = (rows.first()?, rows.last()?);
    let col = |x: i64| (top..=bottom).filter(|&y| dark(x, y)).count() >= 2;
    let cols: Vec<i64> = (x0..x1).filter(|&x| col(x)).collect();
    let (&left, &right) = (cols.first()?, cols.last()?);
    let ink_h = bottom.saturating_sub(top).saturating_add(1);
    let ink_w = right.saturating_sub(left).saturating_add(1);
    if ink_h * 2 < h && ink_w * 10 < (x1 - x0) * 8 {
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

/// `rows` (the rows holding ink, in order) without the bands of them that are a stray line: a
/// band set apart from the main band (the one with the most ink) by blank rows, at most a few
/// rows high, whose ink runs on in one stroke at least four times as long as the band is high. An
/// i's dot or an accent is as wide as it is high and stays.
fn without_stray_lines(rows: &[i64], dark: &dyn Fn(i64, i64) -> bool, x0: i64, x1: i64) -> Vec<i64> {
    let mut bands: Vec<&[i64]> = Vec::new();
    let mut start = 0;
    for i in 1..=rows.len() {
        if i == rows.len() || rows[i] > rows[i - 1] + 1 {
            bands.push(&rows[start..i]);
            start = i;
        }
    }
    let ink = |band: &[i64]| band.iter().map(|&y| (x0..x1).filter(|&x| dark(x, y)).count()).sum::<usize>();
    let Some(main) = (0..bands.len()).max_by_key(|&i| ink(bands[i])) else { return Vec::new() };
    let main_h = bands[main].len() as i64;
    let longest_run = |band: &[i64]| {
        band.iter()
            .map(|&y| {
                let (mut best, mut n) = (0i64, 0i64);
                for x in x0..x1 {
                    n = if dark(x, y) { n + 1 } else { 0 };
                    best = best.max(n);
                }
                best
            })
            .max()
            .unwrap_or(0)
    };
    let stray = |band: &[i64]| {
        let high = band.len() as i64;
        high * 4 <= main_h && longest_run(band) >= high.max(2) * 4
    };
    bands.iter().enumerate().filter(|&(i, band)| i == main || !stray(band)).flat_map(|(_, band)| band.iter().copied()).collect()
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

/// Below this share of feet among the stroke ends [`is_serif`] finds, a word is sans serif.
const SERIF_SHARE: f64 = 0.6;
/// A stroke's foot is at least this much wider than the stroke above it, and than the word's strokes:
/// the bottom of a bowl, over the thin of its curve, is no wider than those.
const FOOT: f64 = 1.5;
/// A stroke end no wider than this times the stroke above it is a plain (sans) end.
const PLAIN_END: f64 = 1.35;
/// Spacing below this (em) is noise in the measurement, not spaced type: such a word is set as it
/// was before, fitted to its width.
pub const MIN_SPACING: f64 = 0.06;
/// Spacing above this (em) is no word spaced out but a box the reader drew too wide.
const MAX_SPACING: f64 = 1.0;

/// The runs of ink off the rules in row `y`, `(first, last)` columns inclusive.
fn runs(g: &Grid<'_>, y: i64, x0: i64, x1: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut start = None;
    for x in x0..=x1 {
        let on = x < x1 && g.ink(x, y) && !g.on_rule(x, y);
        match (on, start) {
            (true, None) => start = Some(x),
            (false, Some(s)) => {
                out.push((s, x - 1));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Whether the word whose ink is `ink` is set in a serif face: most of the strokes that end at
/// the bottom (a stem standing on the baseline, a leg) widen there into a foot, centred under the
/// stroke. A sans stem ends as wide as it runs. Ends with no single stroke above them (the bottom
/// of an O or a U, a bar like an E's or an L's whose stem stands at one end) tell nothing and are
/// left out. Too few ends to tell is sans, the layer's face until now.
pub fn is_serif(image: &OcrImage, ink: &Ink) -> bool {
    let (feet, plain) = stroke_ends(image, ink);
    feet >= 2 && feet as f64 >= (feet + plain) as f64 * SERIF_SHARE
}

/// How many of the strokes that end at the bottom of the word whose ink is `ink` widen into a foot,
/// and how many end as wide as they run ([`is_serif`]).
pub fn stroke_ends(image: &OcrImage, ink: &Ink) -> (usize, usize) {
    let Some(g) = Grid::of(image, ink.rect) else { return (0, 0) };
    let stroke = f64::from(ink.stroke.max(1.0));
    // How far above an end the stroke is measured: past a foot and the curve that joins it.
    let ups = [2.5, 3.5, 4.5].map(|n| (stroke * n).round().max(2.0) as i64);
    let reach = (stroke * 4.0).round() as i64;
    let (mut feet, mut plain) = (0usize, 0usize);
    for y in g.y0..g.y1 {
        for (a, b) in runs(&g, y, g.x0, g.x1) {
            // An end: nothing under it in the row below.
            if y + 1 < g.y1 && (a - 1..=b + 1).any(|x| g.ink(x, y + 1) && !g.on_rule(x, y + 1)) {
                continue;
            }
            // The end's width: the widest of its last rows (the very last is thinned by the blur).
            let width = (0..3)
                .filter_map(|d| runs(&g, y - d, a - 2, b + 3).into_iter().filter(|&(s, e)| e >= a && s <= b).map(|(s, e)| e - s + 1).max())
                .max()
                .unwrap_or(b - a + 1) as f64;
            // The one stroke above it, at its whole width past the end's own columns: cut to them, the
            // bar inside an e read as a stroke. A run far wider than a stroke is such a bar (an A's
            // too, that joins its legs): the stroke is looked for above it.
            let stroke_above = |up: i64| {
                let mut over = runs(&g, y - up, a - reach, b + 1 + reach).into_iter().filter(|&(s, e)| e >= a && s <= b);
                over.next().filter(|_| over.next().is_none())
            };
            let found = ups.iter().map_while(|&up| stroke_above(up)).find(|&(s, e)| (e - s + 1) as f64 <= stroke * 2.5);
            let Some((s, e)) = found else { continue };
            let (stem, mid) = ((e - s + 1) as f64, (s + e) as f64 / 2.0);
            let (left, right) = (a as f64, b as f64);
            let centred = mid > left + (right - left) * 0.2 && mid < right - (right - left) * 0.2;
            if width >= stem * FOOT && width >= stroke * FOOT && centred {
                feet += 1;
            } else if width <= stem * PLAIN_END {
                plain += 1;
            }
        }
    }
    (feet, plain)
}

/// How the letters whose ink is `ink` lean to the right (the run for each unit of rise), how much better
/// their strokes stand over each other with that taken out than as they are, and how much better with an
/// italic's lean to the right taken out than one to the left.
fn lean(image: &OcrImage, ink: &Ink) -> (f64, f64, f64) {
    let Some(g) = Grid::of(image, ink.rect) else { return (0.0, 1.0, 0.0) };
    let points: Vec<(f64, f64)> = (g.y0..g.y1)
        .flat_map(|y| (g.x0..g.x1).map(move |x| (x, y)))
        .filter(|&(x, y)| g.ink(x, y) && !g.on_rule(x, y))
        .map(|(x, y)| ((x - g.x0) as f64, (g.y1 - y) as f64))
        .collect();
    let high = (g.y1 - g.y0) as f64;
    // The strokes of letters set upright fill few columns high; leant, they spread over more.
    let sharp = |lean: f64| {
        let mut columns = vec![0.0f64; (g.x1 - g.x0) as usize + high as usize + 2];
        for (x, y) in &points {
            let at = (x - y * lean + high * 0.5).max(0.0);
            let (whole, part) = (at as usize, at.fract());
            for (n, share) in [(whole, 1.0 - part), (whole + 1, part)] {
                if let Some(column) = columns.get_mut(n) {
                    *column += share;
                }
            }
        }
        columns.iter().map(|n| n * n).sum::<f64>()
    };
    let upright = sharp(0.0).max(1.0);
    let (by, better) = (-6..=18)
        .map(|n| f64::from(n) * 0.02)
        .map(|lean| (lean, sharp(lean) / upright))
        .fold((0.0, 1.0), |best, of| if of.1 > best.1 { of } else { best });
    (by, better, (sharp(0.16) - sharp(-0.16)) / upright)
}

/// Which of `words` (their ink and text) are set in italics: their letters lean by as much as an italic's
/// do. A word of one or two letters, or whose strokes say neither clearly, is as the nearest word of its
/// line that does; one that leans a little between two that do not is only crossed by a pen's stroke.
pub fn italics(image: &OcrImage, words: &[(Ink, &str)]) -> Vec<bool> {
    let told: Vec<(Option<bool>, bool)> = words
        .iter()
        .map(|(ink, text)| {
            let (by, better, right) = lean(image, ink);
            // A few letters that lean by themselves (A, V, 7) are no italics, nor is a slanted hand. Round
            // letters stand as well upright as leant, and then only which way tells.
            if text.chars().filter(|c| c.is_alphabetic()).count() < 3 {
                return (None, false);
            }
            let leans = (0.11..0.27).contains(&by);
            match (leans && better >= 1.03) || (by < 0.27 && right >= 0.08) {
                true => (Some(true), leans && better >= 1.1),
                false => ((right < 0.05 && by.abs() < 0.08).then_some(false), false),
            }
        })
        .collect();
    words
        .iter()
        .zip(&told)
        .map(|((ink, _), (own, clearly))| {
            let [x0, y0, x1, y1] = ink.rect;
            let high = (y1 - y0).max(1.0);
            // What the nearest word of its line to either side is.
            let beside = |left: bool| {
                words
                    .iter()
                    .zip(&told)
                    .filter_map(|((other, _), (said, _))| Some((other.rect, (*said)?)))
                    .filter(|(r, _)| r[1].max(y0) + high * 0.4 < r[3].min(y1))
                    .map(|(r, said)| (if left { x0 - r[2] } else { r[0] - x1 }, said))
                    .filter(|(away, _)| (-high * 0.3..high * 2.0).contains(away))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            };
            let (before, after) = (beside(true), beside(false));
            match own {
                Some(true) if !clearly => {
                    let upright = [before, after].into_iter().flatten().filter(|(_, said)| !said).count();
                    upright == 0 || [before, after].into_iter().flatten().any(|(_, said)| said)
                }
                Some(own) => *own,
                None => before.into_iter().chain(after).min_by(|a, b| a.0.total_cmp(&b.0)).is_some_and(|(_, said)| said),
            }
        })
        .collect()
}

/// The space (em) set between `text`'s letters for its ink to be as wide as `ink` when it is set
/// in `face` at the size its height gives ([`crate::ink_extent_in`]): 0 when the letters stand as
/// close as the face sets them, or when it is too little to tell from the scan ([`MIN_SPACING`]).
pub fn spacing(text: &str, ink: &Ink, face: pdfcraft_fonts::Std14, serif: bool) -> f64 {
    let gaps = text.chars().count().saturating_sub(1);
    let (top, bottom) = crate::ink_extent_in(text, serif);
    let height = f64::from(ink.rect[3] - ink.rect[1]);
    if gaps == 0 || height <= 0.0 || top <= bottom {
        return 0.0;
    }
    let size = height / (top - bottom);
    let natural = face.text_width(text, size);
    let extra = (f64::from(ink.rect[2] - ink.rect[0]) - natural) / gaps as f64 / size;
    if (MIN_SPACING..=MAX_SPACING).contains(&extra) { extra } else { 0.0 }
}

/// The face and spacing of the word `text` whose ink is `ink`, in `serif` type or not ([`serifs`])
/// and leant over or not ([`italics`]).
pub fn look(text: &str, ink: &Ink, bold: bool, serif: bool, italic: bool) -> crate::Look {
    let (_, face) = crate::face_of(bold, serif, italic);
    crate::Look { serif, italic, spacing: spacing(text, ink, face, serif) }
}

/// Which of `words` (their ink, whether it is bold, and whether there are letters in it) are set in serif type. One word has few strokes
/// that end at its foot, and [`is_serif`] of each alone set half the words of a letter in Times and the
/// rest in Helvetica: unless a word has enough to tell by itself, the lines within `reach` pixels of it
/// have their say as well.
pub fn serifs(image: &OcrImage, words: &[(Ink, bool, bool)], reach: f32) -> Vec<bool> {
    /// As many ends as tell by themselves, and as many of the lines round a word as are asked.
    const OWN_ENDS: usize = 12;
    const LEAST_ENDS: usize = 16;
    const ENOUGH_ENDS: usize = 150;
    /// Up to this share of feet a long word is in sans type.
    const FEW_FEET: f64 = 0.15;
    /// The share of feet serif type has over many words: some feet are always lost in the blur.
    const SERIF_FROM: f64 = 0.3;
    // Figures have feet of their own in a sans face (1, 2, 4, 7): they are as the letters round them.
    let ends: Vec<(usize, usize)> = words.iter().map(|(ink, _, letters)| if *letters { stroke_ends(image, ink) } else { (0, 0) }).collect();
    let middle = |ink: &Ink| (ink.rect[1] + ink.rect[3]) / 2.0;
    words
        .iter()
        .zip(&ends)
        .map(|((ink, ..), (feet, plain))| {
            let alone = *feet >= 2 && *feet as f64 >= (feet + plain) as f64 * SERIF_SHARE;
            // An underline hides the feet: neither many nor few of them is no answer.
            if feet + plain >= OWN_ENDS && (alone || *feet as f64 <= (feet + plain) as f64 * FEW_FEET) {
                return alone;
            }
            // A bold stroke is about as wide as its foot, so bold words tell nothing of the others.
            let mut near: Vec<(f32, (usize, usize))> = words
                .iter()
                .zip(&ends)
                .filter(|((_, bold, _), _)| !bold)
                .map(|((other, ..), ends)| ((middle(other) - middle(ink)).abs(), *ends))
                .filter(|(away, _)| *away <= reach)
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut sum = (0usize, 0usize);
            for (_, (feet, plain)) in near {
                if sum.0 + sum.1 >= ENOUGH_ENDS {
                    break;
                }
                sum = (sum.0 + feet, sum.1 + plain);
            }
            let all = sum.0 + sum.1;
            if all < LEAST_ENDS { alone } else { sum.0 as f64 >= all as f64 * SERIF_FROM }
        })
        .collect()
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

    /// Stems standing on feet three times their width are serif type; plain stems, or a bowl's
    /// bottom with two strokes above it, are not.
    #[test]
    fn stems_on_feet_are_serif() {
        let with_feet: Vec<[u32; 4]> = [20u32, 40, 60].iter().flat_map(|&x| [[x, 20, x + 4, 50], [x - 4, 47, x + 8, 50]]).collect();
        let ink = measure(&image(100, 80, &with_feet), [5.0, 5.0, 95.0, 65.0]).unwrap();
        assert!(is_serif(&image(100, 80, &with_feet), &ink));
        let plain = image(100, 80, &stems(4));
        assert!(!is_serif(&plain, &measure(&plain, [5.0, 5.0, 95.0, 65.0]).unwrap()));
        // A U: two stems joined by a bar at the bottom.
        let bowl = image(100, 80, &[[20, 20, 24, 50], [40, 20, 44, 50], [20, 46, 44, 50]]);
        assert!(!is_serif(&bowl, &measure(&bowl, [5.0, 5.0, 95.0, 65.0]).unwrap()));
    }

    /// A word wider than its letters set close is spaced by the difference per gap; one as wide
    /// as they are, or one letter, is not spaced.
    #[test]
    fn spacing_is_the_width_beyond_the_letters_per_gap() {
        let face = pdfcraft_fonts::Std14::Helvetica;
        let size = 30.0 / crate::ink_extent_in("HIH", false).0;
        let natural = face.text_width("HIH", size) as f32;
        let ink = |width: f32| Ink { rect: [0.0, 0.0, width, 30.0], stroke: 4.0 };
        let spaced = spacing("HIH", &ink(natural + 0.3 * size as f32 * 2.0), face, false);
        assert!((spaced - 0.3).abs() < 1e-3, "{spaced}");
        assert_eq!(spacing("HIH", &ink(natural), face, false), 0.0);
        assert_eq!(spacing("HIH", &ink(natural + 0.02 * size as f32 * 2.0), face, false), 0.0, "too little to tell");
        assert_eq!(spacing("H", &ink(natural * 3.0), face, false), 0.0);
    }

    /// A short line under (or over) the word, apart from it, is a frame's or a drawing's edge
    /// crossing the box, not part of the letters; a dot over an i, as wide as it is tall, is.
    #[test]
    fn a_line_apart_from_the_letters_is_left_out() {
        let mut ink = stems(4);
        ink.push([30, 58, 60, 60]);
        let img = image(100, 80, &ink);
        assert_eq!(measure(&img, [5.0, 5.0, 95.0, 65.0]).unwrap().rect, [20.0, 20.0, 64.0, 50.0], "a line under the word");
        let mut ink = stems(4);
        ink.push([10, 10, 80, 12]);
        let img = image(100, 80, &ink);
        assert_eq!(measure(&img, [5.0, 5.0, 95.0, 65.0]).unwrap().rect, [20.0, 20.0, 64.0, 50.0], "a line over the word");
        let mut ink = stems(4);
        ink.push([40, 12, 44, 16]);
        let img = image(100, 80, &ink);
        assert_eq!(measure(&img, [5.0, 5.0, 95.0, 65.0]).unwrap().rect, [20.0, 12.0, 64.0, 50.0], "an i's dot");
    }

    /// A box the reader drew far taller than the line it holds is still tightened when the ink
    /// runs across its width: those are the letters. A speck in such a box is no word.
    #[test]
    fn a_tall_box_round_a_line_of_letters_is_tightened() {
        let ink: Vec<[u32; 4]> = [20u32, 40, 60].iter().map(|&x| [x, 40, x + 4, 70]).collect();
        let img = image(100, 120, &ink);
        assert_eq!(measure(&img, [18.0, 5.0, 66.0, 115.0]).unwrap().rect, [20.0, 40.0, 64.0, 70.0]);
        let speck = image(100, 120, &[[40, 40, 44, 44]]);
        assert!(measure(&speck, [18.0, 5.0, 66.0, 115.0]).is_none());
    }

    /// A stem as tall as the box (a B, an N) is a letter, not a rule: the box is cut to the
    /// letters' height, so their stems reach from its top to its bottom.
    #[test]
    fn a_stem_as_tall_as_the_box_is_kept() {
        let img = image(100, 80, &stems(4));
        let ink = measure(&img, [20.0, 20.0, 64.0, 50.0]).unwrap();
        assert_eq!(ink.rect, [20.0, 20.0, 64.0, 50.0]);
    }

    /// A border read as a word is only a rule; a word beside a border is not.
    #[test]
    fn a_border_read_as_a_word_is_a_rule() {
        let mut ink = stems(4);
        ink.push([80, 0, 83, 80]);
        let img = image(100, 80, &ink);
        assert!(is_rule(&img, [78.0, 20.0, 86.0, 50.0]), "the border alone");
        assert!(!is_rule(&img, [15.0, 15.0, 86.0, 55.0]), "the word and the border");
        assert!(!is_rule(&img, [15.0, 15.0, 70.0, 55.0]), "the word alone");
        assert!(!is_rule(&image(100, 80, &[]), [5.0, 5.0, 95.0, 65.0]), "nothing at all");
    }

    /// A table rule under the word and a border beside it are no part of the letters.
    #[test]
    fn rules_in_the_box_are_left_out() {
        let mut ink = stems(4);
        ink.push([0, 58, 100, 60]); // a rule across the whole box and on
        ink.push([90, 0, 92, 80]); // a border down the whole box and on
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

    /// A box that starts or ends in the middle of a letter takes in all of it, but not the word beside it.
    #[test]
    fn a_box_that_cuts_a_letter_takes_all_of_it() {
        let image = image(300, 60, &[[20, 20, 24, 40], [60, 20, 72, 40], [80, 20, 84, 40], [90, 20, 104, 40], [120, 20, 290, 40]]);
        assert_eq!(whole(&image, [66.0, 16.0, 97.0, 44.0], &[]), [60.0, 16.0, 104.0, 44.0]);
        assert_eq!(whole(&image, [57.0, 16.0, 87.0, 44.0], &[]), [57.0, 16.0, 87.0, 44.0], "whole already");
        assert_eq!(whole(&image, [66.0, 16.0, 97.0, 44.0], &[[40.0, 16.0, 64.0, 44.0]])[0], 66.0, "up to the word beside it");
        let close = super::tests::image(300, 60, &[[20, 20, 25, 40], [27, 20, 40, 40], [42, 20, 60, 40]]);
        assert_eq!(whole(&close, [27.0, 16.0, 60.0, 44.0], &[]), [20.0, 16.0, 60.0, 44.0], "a first letter left out");
        assert_eq!(whole(&close, [42.0, 16.0, 60.0, 44.0], &[[20.0, 16.0, 33.0, 44.0]])[0], 42.0, "not the end of the word before it");
        assert_eq!(whole(&image, [57.0, 16.0, 130.0, 44.0], &[])[2], 130.0, "what goes on and on is no letter");
    }

    /// A word of few strokes is set in the type of the lines round it, and a longer one in its own.
    #[test]
    fn a_short_word_is_in_the_type_of_the_lines_round_it() {
        // Lines of stems, 40 pixels apart; those of `feet` stand on a serif's foot.
        let sheet = |lines: &[(u32, bool)], figures: Option<usize>| {
            let mut ink = Vec::new();
            for (line, (stems, feet)) in lines.iter().enumerate() {
                let y = 10 + line as u32 * 40;
                for n in 0..*stems {
                    ink.push([20 + n * 20, y, 24 + n * 20, y + 24]);
                    if *feet {
                        ink.push([16 + n * 20, y + 22, 28 + n * 20, y + 24]);
                    }
                }
            }
            let image = image(500, 300, &ink);
            let words: Vec<(Ink, bool, bool)> = lines
                .iter()
                .enumerate()
                .map(|(line, (stems, _))| {
                    let y = 6.0 + line as f32 * 40.0;
                    (measure(&image, [12.0, y, 16.0 + *stems as f32 * 20.0, y + 32.0]).unwrap(), false, figures != Some(line))
                })
                .collect();
            serifs(&image, &words, 200.0)
        };
        assert_eq!(sheet(&[(2, false), (20, true), (20, true)], None), [true, true, true], "two plain stems in a serif letter");
        assert_eq!(sheet(&[(2, true), (20, false), (20, false)], None), [false, false, false], "two feet in a sans one");
        assert_eq!(sheet(&[(20, true), (20, false), (20, false)], None), [true, false, false], "a line of its own type keeps it");
        assert_eq!(sheet(&[(3, true)], None), [true], "nothing round it: by itself");
        assert_eq!(sheet(&[(13, true), (20, false)], Some(0)), [false, false], "figures are as the letters beside them, whatever feet they have");
    }

    /// Letters that lean are italics; a word too short to say is as its neighbour on the line.
    #[test]
    fn leaning_letters_are_italics_and_a_short_word_follows_its_neighbour() {
        let mut rgba = vec![255u8; 400 * 120 * 4];
        let mut stem = |x: usize, y: usize, lean: f64| {
            for row in 0..30 {
                let at = x + ((30 - row) as f64 * lean).round() as usize;
                for x in at..at + 4 {
                    let o = ((y + row) * 400 + x) * 4;
                    rgba[o..o + 3].copy_from_slice(&[0, 0, 0]);
                }
            }
        };
        (0..5).for_each(|n| stem(20 + n * 14, 10, 0.2));
        stem(110, 10, 0.0);
        (0..5).for_each(|n| stem(20 + n * 14, 70, 0.0));
        stem(110, 70, 0.2);
        let image = OcrImage::new(400, 120, rgba).unwrap();
        let word = |x0: f32, y0: f32, x1: f32| measure(&image, [x0, y0, x1, y0 + 34.0]).unwrap();
        let words =
            [(word(16.0, 8.0, 88.0), "illil"), (word(106.0, 8.0, 118.0), "l"), (word(16.0, 68.0, 82.0), "illil"), (word(106.0, 68.0, 124.0), "l")];
        assert_eq!(italics(&image, &words), [true, true, false, false]);
    }
}
