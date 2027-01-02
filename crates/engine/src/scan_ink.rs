//! Edit a PDF ▸ moving a word on a scan: the ink itself is lifted off the paper and goes along, so a
//! signature or a logo the recogniser read as a word stays the picture it is. Ink of another colour
//! (the stamp under a signature) and rules stay, and the paper closes over what left.

use std::collections::VecDeque;

/// How far a channel is from the paper's (0–1) where there is ink.
const INK: f32 = 0.15;
/// From here on the colour of the ink is told; fainter pixels take that of the ones round them.
const TELLS: f32 = 0.25;
/// Fainter than this is the paper's grain.
const GRAIN: f32 = 0.04;

/// A rectangle of pixels: left, top, right, bottom.
pub(crate) type Box4 = [usize; 4];

/// What was lifted: two pictures of the same pixels ([`Lifted::area`] of the picture read).
pub(crate) struct Lifted {
    pub(crate) area: Box4,
    /// The ink, premultiplied RGBA (its colour where it is clear): over the paper it looks as it did.
    pub(crate) ink: Vec<u8>,
    /// What closes the place it left: opaque there, clear elsewhere.
    pub(crate) cover: Vec<u8>,
}

struct Pixels {
    w: usize,
    h: usize,
    rgb: Vec<[f32; 3]>,
    /// From the paper to the pixel, and how far.
    away: Vec<[f32; 3]>,
    depth: Vec<f32>,
}

impl Pixels {
    fn at(&self, i: usize) -> ([f32; 3], f32) {
        (self.away.get(i).copied().unwrap_or_default(), self.depth.get(i).copied().unwrap_or_default())
    }

    /// How much darker than the paper, seen as grey.
    fn grey(&self, i: usize) -> f32 {
        let [r, g, b] = self.at(i).0;
        0.299 * r + 0.587 * g + 0.114 * b
    }

    fn unit(&self, i: usize) -> [f32; 3] {
        let [a, b, c] = self.at(i).0;
        let len = (a * a + b * b + c * c).sqrt().max(1e-6);
        [a / len, b / len, c / len]
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

fn inside(i: usize, w: usize, b: Box4) -> bool {
    let (x, y) = (i % w, i / w);
    x >= b[0] && x < b[2] && y >= b[1] && y < b[3]
}

fn flag(mask: &[bool], i: usize) -> bool {
    mask.get(i).copied().unwrap_or(false)
}

/// The median of each channel over the pixels `keep` takes.
fn median(rgb: &[[f32; 3]], keep: impl Fn(usize) -> bool) -> Option<[f32; 3]> {
    let taken: Vec<[f32; 3]> = rgb.iter().enumerate().filter(|(i, _)| keep(*i)).map(|(_, c)| *c).collect();
    let mut out = [0.0; 3];
    for (n, v) in out.iter_mut().enumerate() {
        let mut channel: Vec<f32> = taken.iter().filter_map(|c| c.get(n).copied()).collect();
        let mid = channel.len() / 2;
        if channel.is_empty() {
            return None;
        }
        *v = *channel.select_nth_unstable_by(mid, f32::total_cmp).1;
    }
    Some(out)
}

/// The shade most of the pixels `keep` takes have: the paper's, however much print is on it. Between lines
/// set close together the median is a grey of ink and blur, and the place of what left was filled with it.
fn commonest(rgb: &[[f32; 3]], keep: impl Fn(usize) -> bool) -> Option<[f32; 3]> {
    const SHADES: usize = 32;
    let shade = |c: &[f32; 3]| (((0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) * SHADES as f32) as usize).min(SHADES - 1);
    let mut count = [0usize; SHADES];
    rgb.iter().enumerate().filter(|(i, _)| keep(*i)).for_each(|(_, c)| {
        if let Some(n) = count.get_mut(shade(c)) {
            *n += 1;
        }
    });
    let near = |s: usize| count.iter().skip(s.saturating_sub(1)).take(if s == 0 { 2 } else { 3 }).sum::<usize>();
    let most = (0..SHADES).max_by_key(|s| near(*s))?;
    median(rgb, |i| keep(i) && rgb.get(i).is_some_and(|c| shade(c).abs_diff(most) <= 1))
}

/// How much colour the strokes of the ink at pixels `of` have: none in black print, some in a blue pen's.
fn colour(px: &Pixels, of: &[usize]) -> f32 {
    let dark = quantile(of.iter().map(|i| px.grey(*i)).collect(), 0.7).unwrap_or(0.0);
    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
    for i in of.iter().filter(|i| px.grey(**i) >= dark) {
        let c = px.rgb.get(*i).copied().unwrap_or_default();
        sum = [sum[0] + c[0], sum[1] + c[1], sum[2] + c[2]];
        n += 1.0;
    }
    (sum[0].max(sum[1]).max(sum[2]) - sum[0].min(sum[1]).min(sum[2])) / n.max(1.0)
}

/// The value a share `part` (0–1) of `values` is below.
fn quantile(mut values: Vec<f32>, part: f32) -> Option<f32> {
    let at = ((values.len() as f32 * part) as usize).min(values.len().checked_sub(1)?);
    Some(*values.select_nth_unstable_by(at, f32::total_cmp).1)
}

/// An ink at the word.
#[derive(Clone, Copy, Debug)]
struct Ink {
    /// Its colour, as a direction from the paper's.
    way: [f32; 3],
    /// How dark its strokes are (0–1, seen as grey).
    dark: f32,
    /// How many rows of pixels it reaches over.
    tall: usize,
}

/// The inks in `word`: the one that is the word, and when another shows there that goes on outside it
/// (a stamp under a signature, a coloured rule), that one.
fn inks(px: &Pixels, word: Box4) -> Option<(Ink, Option<Ink>)> {
    let mut left: Vec<usize> = (0..px.depth.len()).filter(|i| inside(*i, px.w, word) && px.at(*i).1 > TELLS).collect();
    let total = left.len();
    let mut found: Vec<Ink> = Vec::new();
    while found.len() < 3 && left.len() * 12 > total {
        // The direction most ink lies round, from a sample of it.
        let sample: Vec<[f32; 3]> = left.iter().step_by((left.len() / 1500).max(1)).map(|i| px.unit(*i)).collect();
        let near = |c: [f32; 3]| sample.iter().filter(|u| dot(**u, c) > 0.988).count();
        let Some(peak) = sample.iter().step_by((sample.len() / 150).max(1)).copied().max_by_key(|c| near(*c)) else { break };
        let (taken, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|i| dot(px.unit(**i), peak) > 0.978);
        if taken.len() * 12 <= total {
            break;
        }
        let mut rows = vec![0usize; px.h];
        taken.iter().for_each(|i| {
            if let Some(n) = rows.get_mut(i / px.w) {
                *n += 1;
            }
        });
        let first = rows.iter().position(|n| *n > 1).unwrap_or(0);
        let last = rows.iter().rposition(|n| *n > 1).unwrap_or(0);
        let sum = taken.iter().fold([0.0f32; 3], |s, i| {
            let u = px.unit(*i);
            [s[0] + u[0], s[1] + u[1], s[2] + u[2]]
        });
        let len = dot(sum, sum).sqrt().max(1e-6);
        let dark = quantile(taken.iter().map(|i| px.grey(*i)).collect(), 0.8).unwrap_or(0.0);
        found.push(Ink { way: sum.map(|v| v / len), dark, tall: last.saturating_sub(first) });
        left = rest;
    }
    found.sort_by_key(|ink| std::cmp::Reverse(ink.tall));
    let main = found.first().copied()?;
    // The soft edge of a stroke is paler and can be tinged: what lies against the word's strokes tells
    // of no other ink.
    let stroke: Vec<bool> =
        (0..px.depth.len()).map(|i| px.at(i).1 > TELLS && px.grey(i) > main.dark * 0.7 && dot(px.unit(i), main.way) > 0.978).collect();
    let beside = grown(&stroke, px.w, px.h, 2);
    let other = found.into_iter().skip(1).find(|other| {
        let angle = dot(main.way, other.way);
        let unlike = angle < 0.906 || (angle < 0.97 && (main.dark > other.dark * 1.35 || other.dark > main.dark * 1.35));
        let (mut within, mut outside) = (0usize, 0usize);
        for i in (0..px.depth.len()).filter(|i| px.at(*i).1 > TELLS && !flag(&beside, *i)) {
            let u = px.unit(i);
            if dot(u, other.way) > dot(u, main.way) {
                *(if inside(i, px.w, word) { &mut within } else { &mut outside }) += 1;
            }
        }
        unlike && other.tall * 20 < main.tall * 17 && within * 20 > total && outside * 6 > within
    });
    Some((main, other))
}

/// Which pixels are not of the ink `main`, the word's, but of `other`. The edge of a light ink is as
/// grey as that of a dark one, so only what is clearly one or the other tells; the rest goes with what
/// is next to it.
fn of_another(px: &Pixels, main: Ink, other: Ink) -> Vec<bool> {
    let (w, h, n) = (px.w, px.h, px.depth.len());
    let between = (main.dark + other.dark) / 2.0;
    let by_dark = dot(main.way, other.way) > 0.906;
    let mut told: Vec<Option<bool>> = (0..n)
        .map(|i| {
            let (u, dark) = (px.unit(i), px.grey(i));
            let theirs = dot(u, other.way) > dot(u, main.way);
            if px.at(i).1 <= TELLS {
                None
            } else if !by_dark {
                Some(theirs)
            } else if main.dark > other.dark {
                // A dark word over a light ink.
                if dark > between { Some(false) } else { theirs.then_some(true) }
            } else if dark > between {
                Some(true)
            } else {
                (!theirs).then_some(false)
            }
        })
        .collect();
    for _ in 0..10 {
        let next: Vec<Option<bool>> = (0..n)
            .map(|i| {
                told.get(i).copied().flatten().or_else(|| {
                    if px.at(i).1 <= INK / 2.0 {
                        return None;
                    }
                    let (x, y) = (i % w, i / w);
                    let (mut theirs, mut ours) = (0, 0);
                    for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                        for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                            match told.get(ny * w + nx).copied().flatten() {
                                Some(true) => theirs += 1,
                                Some(false) => ours += 1,
                                None => {}
                            }
                        }
                    }
                    (theirs + ours > 0).then_some(theirs >= ours)
                })
            })
            .collect();
        if next == told {
            break;
        }
        told = next;
    }
    (0..n).map(|i| told.get(i).copied().flatten().unwrap_or(px.at(i).1 > INK)).collect()
}

/// Runs of `mask` longer than `least` that go on well past `word`, along the rows or down the columns: a
/// rule through or under the word, which is none of it.
fn rules(mask: &[bool], w: usize, h: usize, word: Box4, least: usize) -> Vec<bool> {
    let mut out = vec![false; mask.len()];
    for down in [false, true] {
        let (lines, along) = if down { (w, h) } else { (h, w) };
        let (from, to) = if down { (word[1], word[3]) } else { (word[0], word[2]) };
        let index = |line: usize, at: usize| if down { at * w + line } else { line * w + at };
        for line in 0..lines {
            let mut start = 0;
            for at in 0..=along {
                if at < along && flag(mask, index(line, at)) {
                    continue;
                }
                if at - start > least && (start + 4 < from || at > to + 4) {
                    (start..at).for_each(|k| {
                        if let Some(v) = out.get_mut(index(line, k)) {
                            *v = true;
                        }
                    });
                }
                start = at + 1;
            }
        }
    }
    out
}

/// `mask` with every pixel within `by` of one of its pixels.
fn grown(mask: &[bool], w: usize, h: usize, by: usize) -> Vec<bool> {
    let mut out = mask.to_vec();
    for (i, _) in mask.iter().enumerate().filter(|(_, on)| **on) {
        let (x, y) = (i % w, i / w);
        for ny in y.saturating_sub(by)..=(y + by).min(h - 1) {
            for nx in x.saturating_sub(by)..=(x + by).min(w - 1) {
                if let Some(v) = out.get_mut(ny * w + nx) {
                    *v = true;
                }
            }
        }
    }
    out
}

/// `word` moved onto the line of ink it is mostly over. The text some scanning apps put on a page lies
/// beside what it reads, by half a line or more: cut out where the box is, two lines would each lose half
/// their letters. Only where ink crosses the top or bottom of the box, and the line stands clear between
/// two bands of paper and is about as tall as the box; else the box stays.
fn onto_line(px: &Pixels, word: Box4) -> Box4 {
    let [x0, y0, x1, y1] = word;
    // A page scanned on its side has lines that run down it.
    let down = y1 - y0 >= (x1 - x0) * 2;
    if !down && x1 - x0 < y1 - y0 {
        return word;
    }
    let ((from, to), (start, end), lines) = if down { ((x0, x1), (y0, y1), px.w) } else { ((y0, y1), (x0, x1), px.h) };
    let (wide, tall) = (end - start, to - from);
    let index = |line: usize, at: usize| if down { at * px.w + line } else { line * px.w + at };
    let rows: Vec<usize> = (0..lines).map(|line| (start..end).filter(|at| px.at(index(line, *at)).1 > INK).count()).collect();
    let row = |line: usize| rows.get(line).copied().unwrap_or(0);
    // A rule is none of the letters; a few dark specks make no line.
    let has = |line: usize| row(line) > wide / 100 && row(line) * 10 < wide * 9;
    let inner = tall / 8;
    if !has(from + inner) && !has(to - 1 - inner) {
        return word;
    }
    let mut best: Option<(usize, usize, usize)> = None;
    let mut line = 0;
    while line < lines {
        if !has(line) {
            line += 1;
            continue;
        }
        let first = line;
        while line < lines && has(line) {
            line += 1;
        }
        let over = line.min(to).saturating_sub(first.max(from));
        let whole = first > 0 && line < lines && (line - first) * 3 >= tall && (line - first) * 2 <= tall * 3;
        if over > 0 && best.is_none_or(|(most, ..)| over > most) {
            best = Some((over, if whole { first } else { from }, if whole { line } else { to }));
        }
    }
    match best {
        // As it was where the line is in the box already.
        Some((_, first, last)) if first < from || last > to => {
            let (first, last) = (first.saturating_sub(1), (last + 1).min(lines));
            if down { [first, y0, last, y1] } else { [x0, first, x1, last] }
        }
        _ => word,
    }
}

/// Where a word stands: its box turned to its baseline. The upright box round slanted writing holds a good
/// deal of what is above and below it.
#[derive(Clone, Copy, Debug)]
struct Slant {
    centre: [f32; 2],
    /// The direction it reads in.
    along: [f32; 2],
    /// Half its length and half its height.
    half: [f32; 2],
}

impl Slant {
    /// Of the word whose upright box is `b`, read `turn` degrees clockwise from left to right. `None` when
    /// it is level, or so slanted that the box doesn't tell its height.
    fn of(b: Box4, turn: f32) -> Option<Slant> {
        let (sin, cos) = turn.to_radians().sin_cos();
        let (s, c) = (sin.abs(), cos.abs());
        let (wide, high) = ((b[2] - b[0]) as f32, (b[3] - b[1]) as f32);
        let apart = c * c - s * s;
        if s.min(c) < 0.005 || apart.abs() < 0.2 {
            return None;
        }
        let (long, tall) = ((wide * c - high * s) / apart, (high * c - wide * s) / apart);
        (long > 1.0 && tall > 1.0).then_some(Slant {
            centre: [(b[0] + b[2]) as f32 / 2.0, (b[1] + b[3]) as f32 / 2.0],
            along: [cos, sin],
            half: [long / 2.0, tall / 2.0],
        })
    }

    /// Whether pixel `i` of a picture `w` wide is in it, or within `pad` of it.
    fn holds(&self, i: usize, w: usize, pad: f32) -> bool {
        let (x, y) = ((i % w) as f32 + 0.5 - self.centre[0], (i / w) as f32 + 0.5 - self.centre[1]);
        let [c, s] = self.along;
        (x * c + y * s).abs() <= self.half[0] + pad && (y * c - x * s).abs() <= self.half[1] + pad
    }
}

/// How high a printed letter is at least, in points.
const LEAST_PRINT: f32 = 3.5;

/// A piece of ink that hangs together.
struct Piece {
    /// How many columns it is wide and rows high, as the word reads.
    wide: usize,
    high: usize,
    colour: f32,
    /// The pixels of it that are the word's.
    goes: Vec<usize>,
}

/// Whether text that reads `turn` degrees clockwise from left to right runs up or down the picture.
pub(crate) fn runs_down(turn: f32) -> bool {
    turn.to_radians().sin().abs() > 0.8
}

/// The boxes of a block's `words`, with the space between two beside each other closed: a
/// word that was not read there goes along. A page scanned a hair
/// askew has each word a little above or below the one before, and the one box round them all holds a good
/// deal of the lines above and below. None for a single word, whose box is the block's.
fn joined(words: &[Box4], turn: f32) -> Vec<Box4> {
    let down = runs_down(turn);
    if words.len() < 2 {
        return Vec::new();
    }
    // The ends of a word along its line and across it, and back.
    let way = |b: &Box4| if down { [b[1], b[3], b[0], b[2]] } else { [b[0], b[2], b[1], b[3]] };
    let mut boxes = words.to_vec();
    for [_, end, top, bottom] in words.iter().map(way) {
        let high = bottom.saturating_sub(top);
        let level = |b: &[usize; 4]| (b[2] + b[3]).abs_diff(top + bottom) * 2 < high * 3;
        let Some([start, _, t, b]) = words.iter().map(way).filter(|b| b[0] > end && level(b)).min_by_key(|b| b[0]) else { continue };
        // From the height of the one to that of the other, in steps no longer than a letter.
        let steps = (start - end).div_ceil(high.max(1));
        let between = |from: usize, to: usize, n: usize| (from * (steps * 2 - n * 2 - 1) + to * (n * 2 + 1)) / (steps * 2);
        for n in 0..steps {
            let (from, to) = (end + (start - end) * n / steps, end + (start - end) * (n + 1) / steps);
            let (t, b) = (between(top, t, n), between(bottom, b, n));
            boxes.push(if down { [t, from, b, to] } else { [from, t, to, b] });
        }
    }
    boxes
}

/// `words`, those of one line, with a box that was read much too high, into the line above or below, no higher than that
/// of the word nearest to it allows: half of that other line went along.
fn level_with(words: &[Box4], turn: f32) -> Vec<Box4> {
    let down = runs_down(turn);
    let way = |b: &Box4| if down { [b[1], b[3], b[0], b[2]] } else { [b[0], b[2], b[1], b[3]] };
    let high = |b: &[usize; 4]| b[3].saturating_sub(b[2]);
    let mut heights: Vec<usize> = words.iter().map(|b| high(&way(b))).collect();
    heights.sort_unstable();
    let Some(usual) = heights.get(heights.len().saturating_sub(1) / 2).copied() else { return Vec::new() };
    let fits = |b: &[usize; 4]| high(b) * 4 <= usual * 5;
    let level = |b: &Box4| {
        let [start, end, top, bottom] = way(b);
        if fits(&[start, end, top, bottom]) {
            return *b;
        }
        let away = |o: &[usize; 4]| (o[0] + o[1]).abs_diff(start + end);
        let Some([_, _, t, l]) = words.iter().map(way).filter(|o| fits(o) && o[2] < bottom && o[3] > top).min_by_key(away) else { return *b };
        let (top, bottom) = (top.max(t.saturating_sub(usual / 5)), bottom.min(l + usual / 5));
        if down { [top, start, bottom, end] } else { [start, top, end, bottom] }
    };
    words.iter().map(level).collect()
}

/// Lift the ink of the text at `word`, read `turn` degrees clockwise from left to right, off `rgba` (`w` × `h`
/// opaque pixels, `point` of them to a point, with some of the page round it). `words` are the boxes of the words it is made of. `None`
/// when no ink shows there.
pub(crate) fn lift(rgba: &[u8], w: usize, h: usize, point: f32, turn: f32, word: Box4, words: &[Box4]) -> Option<Lifted> {
    let word = [word[0].min(w), word[1].min(h), word[2].min(w), word[3].min(h)];
    if w == 0 || h == 0 || rgba.len() != w.checked_mul(h)?.checked_mul(4)? || word[2] <= word[0] || word[3] <= word[1] {
        return None;
    }
    let rgb: Vec<[f32; 3]> = rgba.as_chunks::<4>().0.iter().map(|p| [p[0], p[1], p[2]].map(|c| f32::from(c) / 255.0)).collect();
    let paper = commonest(&rgb, |i| !inside(i, w, word)).or_else(|| commonest(&rgb, |_| true))?;
    let away: Vec<[f32; 3]> = rgb.iter().map(|c| [paper[0] - c[0], paper[1] - c[1], paper[2] - c[2]]).collect();
    let depth: Vec<f32> = away.iter().map(|v| v.iter().fold(0.0f32, |m, d| m.max(d.abs()))).collect();
    let mut px = Pixels { w, h, rgb, away, depth };
    let boxed = word;
    let word = onto_line(&px, word);
    let slant = Slant::of(word, turn).filter(|_| word == boxed);
    let words = if word == boxed && slant.is_none() { level_with(words, turn) } else { Vec::new() };
    let parts = joined(&words, turn);
    // How high its letters are, which on a page on its side is how wide the box is.
    let across = |b: &Box4| if runs_down(turn) { b[2].saturating_sub(b[0]) } else { b[3].saturating_sub(b[1]) };
    let tall = match slant {
        Some(slant) => (slant.half[1] * 2.0) as usize,
        None if parts.is_empty() => across(&word),
        None => {
            let mut high: Vec<usize> = words.iter().map(across).collect();
            high.sort_unstable();
            high.get(high.len() / 2).copied().unwrap_or(0)
        }
    }
    .max(1);

    let (main, second) = inks(&px, word)?;
    // Which pixels are of another ink than the word's.
    let other = second.map_or_else(|| vec![false; px.depth.len()], |second| of_another(&px, main, second));
    let ink: Vec<bool> = px.depth.iter().map(|d| *d > INK).collect();
    let mine: Vec<bool> = ink.iter().zip(&other).map(|(a, b)| *a && !*b).collect();

    // Ink that hangs together goes whole when most of it is the word's: a signature's loop past the
    // box. Of what goes on out of sight, or is mostly elsewhere, only the part in the box goes.
    let pad = tall / 16 + 1;
    let reach = [word[0].saturating_sub(pad), word[1].saturating_sub(pad), (word[2] + pad).min(w), (word[3] + pad).min(h)];
    let in_reach = |i: usize| inside(i, w, reach) && slant.is_none_or(|slant| slant.holds(i, w, pad as f32));
    let padded: Vec<Box4> =
        parts.iter().map(|b| [b[0].saturating_sub(pad), b[1].saturating_sub(pad), (b[2] + pad).min(w), (b[3] + pad).min(h)]).collect();
    let in_reach = |i: usize| in_reach(i) && (padded.is_empty() || padded.iter().any(|b| inside(i, w, *b)));
    let ruled = rules(&mine, w, h, reach, tall + tall / 2);
    let mut seen = vec![false; mine.len()];
    let mut taken = vec![false; mine.len()];
    let mut pieces: Vec<Piece> = Vec::new();
    for start in 0..mine.len() {
        if !flag(&mine, start) || flag(&ruled, start) || flag(&seen, start) {
            continue;
        }
        let (mut whole, mut queue) = (Vec::new(), VecDeque::from([start]));
        if let Some(s) = seen.get_mut(start) {
            *s = true;
        }
        let (mut within, mut cut_off, mut against) = (0usize, false, false);
        let mut span = [w, h, 0, 0];
        while let Some(i) = queue.pop_front() {
            whole.push(i);
            within += usize::from(in_reach(i));
            let (x, y) = (i % w, i / w);
            span = [span[0].min(x), span[1].min(y), span[2].max(x + 1), span[3].max(y + 1)];
            cut_off |= x == 0 || y == 0 || x + 1 == w || y + 1 == h;
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let n = ny * w + nx;
                    against |= flag(&ink, n) && flag(&other, n);
                    if flag(&mine, n)
                        && !flag(&ruled, n)
                        && let Some(s) = seen.get_mut(n).filter(|s| !**s)
                    {
                        *s = true;
                        queue.push_back(n);
                    }
                }
            }
        }
        // A speck in the other ink is a dark spot of that.
        let pale = || quantile(whole.iter().map(|i| px.grey(*i)).collect(), 0.8).is_some_and(|dark| dark < main.dark * 0.85);
        if against && (whole.len() < tall / 8 || (whole.len() < tall * 2 && pale())) {
            continue;
        }
        // A letter the box was drawn through is the word's all the same.
        let letter = span[3] - span[1] <= tall + tall / 2 && span[2] - span[0] <= tall + tall / 2;
        // Not so where each word has its own box: a letter mostly out of them all is the next line's, and so
        // are letters that run together.
        let (wide, high) = (span[2] - span[0], span[3] - span[1]);
        let (wide, high) = if runs_down(turn) { (high, wide) } else { (wide, high) };
        let beside = !parts.is_empty() && high <= tall + tall / 2;
        let all = !cut_off && (within * 2 >= whole.len() || (letter && parts.is_empty() && within * 5 >= whole.len()));
        if within > 0 && (all || cut_off || !beside) {
            pieces.push(Piece { wide, high, colour: colour(&px, &whole), goes: whole.into_iter().filter(|i| all || in_reach(*i)).collect() });
        }
    }
    // Writing in a coloured pen among black print, or a stamp beside it: the letters in its box that are not
    // in its colour, and small for it, are the print's. (A dark blue is too near black to tell pixel by pixel.)
    // Writing hangs together, wider than it is high: a letter printed large does not.
    let hand = pieces
        .iter()
        .max_by_key(|piece| piece.goes.len())
        .filter(|piece| piece.high * 5 >= tall * 2 && piece.wide * 2 >= piece.high * 3)
        .map(|piece| piece.colour);
    let printed = |piece: &Piece| hand.is_some_and(|hand| (hand - piece.colour).abs() > 0.07 && piece.high * 5 < tall);
    // A few are its own, and what is lower than the smallest print is the dots and stops of a line in two
    // colours, one of them underlined.
    let line = pieces.iter().filter(|piece| printed(piece) && piece.high as f32 >= LEAST_PRINT * point).count() > 3;
    for piece in &pieces {
        let print = line && printed(piece);
        for i in piece.goes.iter().filter(|_| !print) {
            if let Some(t) = taken.get_mut(*i) {
                *t = true;
            }
        }
    }
    if !taken.iter().any(|t| *t) {
        return None;
    }

    let stays = |i: usize| flag(&ink, i) && !flag(&taken, i);
    // The soft edge of the ink goes along, and the cover reaches a little further still.
    // Over another ink it stays close to the stroke, to leave as much of that as there is.
    let akin = second.filter(|second| dot(main.way, second.way) > 0.906 && main.dark > second.dark);
    let edge = if akin.is_some() { 1 } else { (tall / 40).clamp(2, 4) };
    let soft: Vec<bool> =
        grown(&taken, w, h, edge).into_iter().enumerate().map(|(i, on)| on && !stays(i) && (flag(&taken, i) || !flag(&other, i))).collect();
    // Another ink is tinged by the strokes that cross it: it closes over them from a little further.
    let tinged = grown(&taken, w, h, 2);
    // So is the grain a picture's compression leaves round dark ink: it goes as well, where no other ink is.
    let grain = grown(&taken, w, h, edge + 8);
    let beside = grown(&(0..ink.len()).map(stays).collect::<Vec<_>>(), w, h, 3);
    let under: Vec<bool> =
        grown(&taken, w, h, edge + 1).into_iter().enumerate().map(|(i, on)| on && (!stays(i) || (flag(&other, i) && flag(&tinged, i)))).collect();
    let hole: Vec<bool> = under.iter().enumerate().map(|(i, on)| *on || (flag(&grain, i) && !stays(i) && !flag(&beside, i))).collect();

    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    // Of another ink in much the same colour, what lies by a stroke is only tinged by it: that is as dark
    // as it was, and gets its own colour back.
    let mut retinted = vec![false; ink.len()];
    if let Some(second) = akin {
        let [r, g, b] = second.way;
        let grey = (0.299 * r + 0.587 * g + 0.114 * b).max(0.1);
        for (i, on) in grown(&taken, w, h, edge + 5).into_iter().enumerate() {
            if !on || flag(&hole, i) {
                continue;
            }
            let much = Some(px.grey(i).min(second.dark * 1.2)).filter(|v| *v > GRAIN).unwrap_or(0.0) / grey;
            let away = second.way.map(|v| v * much);
            let rgb = [paper[0] - away[0], paper[1] - away[1], paper[2] - away[2]];
            let depth = away.iter().fold(0.0f32, |m, d| m.max(d.abs()));
            if let (Some(c), Some(a), Some(d), Some(t)) = (px.rgb.get_mut(i), px.away.get_mut(i), px.depth.get_mut(i), retinted.get_mut(i)) {
                (*c, *a, *d, *t) = (rgb, away, depth, true);
            }
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in (0..hole.len()).filter(|i| flag(&hole, *i) || flag(&retinted, *i)) {
        (x0, y0, x1, y1) = (x0.min(i % w), y0.min(i / w), x1.max(i % w + 1), y1.max(i / w + 1));
    }
    let mut closed = close(
        &px,
        &hole,
        &under,
        second.map(|second| if main.dark > second.dark { (main.dark + second.dark) / 2.0 } else { f32::MAX }),
        paper,
        (&ruled, tall / 3),
    );
    for (i, c) in closed.iter_mut().enumerate().filter(|(i, _)| flag(&retinted, *i)) {
        *c = px.rgb.get(i).copied();
    }
    // What is clear has a colour all the same: a viewer that smooths the picture mixes it in.
    let core = median(&px.rgb, |i| flag(&taken, i)).unwrap_or(paper).map(byte);
    let blank = paper.map(byte);
    let (mut ink_out, mut cover) = (Vec::new(), Vec::new());
    for i in (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * w + x)) {
        // The least ink that gives the pixel over the paper.
        let (v, _) = px.at(i);
        let need = v.iter().zip(paper).map(|(v, p)| if *v > 0.0 { v / p.max(1e-3) } else { -v / (1.0 - p).max(1e-3) }).fold(0.0f32, f32::max);
        let a = if flag(&soft, i) && need > GRAIN { need.min(1.0) } else { 0.0 };
        let a8 = byte(a);
        let c = px.rgb.get(i).copied().unwrap_or_default();
        for n in 0..3 {
            let (c, p) = (c.get(n).copied().unwrap_or_default(), paper.get(n).copied().unwrap_or_default());
            ink_out.push(if a8 == 0 { core.get(n).copied().unwrap_or_default() } else { byte(c - (1.0 - a) * p).min(a8) });
        }
        ink_out.push(a8);
        match closed.get(i).copied().flatten() {
            Some(c) => cover.extend([byte(c[0]), byte(c[1]), byte(c[2]), 255]),
            None => cover.extend([blank[0], blank[1], blank[2], 0]),
        }
    }
    Some(Lifted { area: [x0, y0, x1, y1], ink: ink_out, cover })
}

/// What the ink under a stroke does at pixel `i` of the `hole` the stroke left: looking both ways along
/// lines through it, the sides that are ink and those that are paper each have a say, a near one more
/// and two alike on one line most, so the edge of a letter goes on where the stroke crossed it.
fn carried_on(px: &Pixels, hole: &[bool], i: usize, darkest: f32) -> Option<[f32; 3]> {
    const WAYS: usize = 16;
    let (x, y) = ((i % px.w) as f32, (i / px.w) as f32);
    let reach = px.w.max(px.h);
    let seen = |dx: f32, dy: f32| {
        (1..reach).find_map(|step| {
            let (nx, ny) = (x + dx * step as f32, y + dy * step as f32);
            if nx < 0.0 || ny < 0.0 || nx.round() >= px.w as f32 || ny.round() >= px.h as f32 {
                return Some(None);
            }
            let n = ny.round() as usize * px.w + nx.round() as usize;
            (!flag(hole, n) && px.grey(n) < darkest).then_some(Some((n, step as f32)))
        })?
    };
    // For paper and for ink: how much speaks for it, and the colour it has round here.
    let mut says = [(0.0f32, [0.0f32; 3], 0.0f32); 2];
    for way in 0..WAYS {
        let (dy, dx) = (std::f32::consts::PI * way as f32 / WAYS as f32).sin_cos();
        let sides = [seen(dx, dy), seen(-dx, -dy)];
        let inked = sides.map(|s| s.map(|(n, _)| px.at(n).1 > INK));
        let alike = inked[0].is_some() && inked[0] == inked[1];
        let across: f32 = sides.iter().flatten().map(|(_, d)| d).sum();
        for (n, d) in sides.into_iter().flatten() {
            let weight = if alike { 1.0 / (across * across) } else { 0.25 / (d * d + across * d) };
            let c = px.rgb.get(n).copied()?;
            let say = says.get_mut(usize::from(px.at(n).1 > INK))?;
            *say = (say.0 + weight, [say.1[0] + c[0] / d, say.1[1] + c[1] / d, say.1[2] + c[2] / d], say.2 + 1.0 / d);
        }
    }
    let (_, sum, weight) = says.into_iter().max_by(|a, b| a.0.total_cmp(&b.0))?;
    (weight > 0.0).then(|| sum.map(|v| v / weight))
}

/// What shows in `hole` once the ink is gone: the paper as it is round there, or, between two sides of
/// other ink (a rule), that ink. Where another ink lies under the word, whose pixels are no darker than
/// `near`, each pixel is what the other ink does there ([`carried_on`]). `rule` is where the rules are,
/// and how far apart two sides that are none can be: what is left of two letters is no rule between them.
fn close(px: &Pixels, hole: &[bool], under: &[bool], near: Option<f32>, paper: [f32; 3], rule: (&[bool], usize)) -> Vec<Option<[f32; 3]>> {
    let (w, h) = (px.w, px.h);
    // For each pixel, the nearest one that stays: before and after it, along the row and the column.
    let mut sides: [Vec<Option<usize>>; 4] = std::array::from_fn(|_| vec![None; hole.len()]);
    for (side, nearest) in sides.iter_mut().enumerate() {
        let (down, back) = (side >= 2, side % 2 == 1);
        let (lines, along) = if down { (w, h) } else { (h, w) };
        for line in 0..lines {
            let mut last = None;
            for k in 0..along {
                let at = if back { along - 1 - k } else { k };
                let i = if down { at * w + line } else { line * w + at };
                if !flag(hole, i) {
                    last = Some(i);
                }
                if let Some(v) = nearest.get_mut(i) {
                    *v = last;
                }
            }
        }
    }
    // A rule that runs through the hole goes on past it. One above and one below a word are two rules: the word's
    // place between them was filled from the one to the other.
    let goes_on = |from: usize, to: usize| {
        let (x, y) = ((to % w) as isize, (to / w) as isize);
        let (dx, dy) = ((x - (from % w) as isize).signum(), (y - (from / w) as isize).signum());
        let on = |x: isize, y: isize| x >= 0 && y >= 0 && x < w as isize && y < h as isize && px.at(y as usize * w + x as usize).1 > GRAIN;
        let steps = (0..rule.1.max(4) as isize)
            .map(|n| (x + dx * n, y + dy * n))
            .take_while(|(x, y)| (0..w as isize).contains(x) && (0..h as isize).contains(y));
        let (inked, all) =
            steps.fold((0, 0), |(inked, all), (x, y)| (inked + usize::from((-1..=1).any(|off| on(x + dy * off, y + dx * off))), all + 1));
        inked * 5 >= all * 4
    };
    let apart = |a: usize, b: usize| (a % w).abs_diff(b % w) + (a / w).abs_diff(b / w);
    (0..hole.len())
        .map(|i| {
            if !flag(hole, i) {
                return None;
            }
            if !flag(under, i) {
                return Some(paper);
            }
            let side: [Option<usize>; 4] = std::array::from_fn(|n| sides.get(n).and_then(|s| s.get(i).copied().flatten()));
            if let Some(darkest) = near {
                return Some(carried_on(px, hole, i, darkest).unwrap_or(paper));
            }
            let mix = |from: &[usize], plain: bool| {
                let (mut sum, mut weight) = ([0.0f32; 3], 0.0f32);
                for s in from.iter().filter(|s| !plain || px.at(**s).1 <= GRAIN) {
                    let k = 1.0 / apart(i, *s).max(1) as f32;
                    let c = px.rgb.get(*s).copied().unwrap_or(paper);
                    sum = [sum[0] + c[0] * k, sum[1] + c[1] * k, sum[2] + c[2] * k];
                    weight += k;
                }
                (weight > 0.0).then(|| sum.map(|v| v / weight))
            };
            let inked = |s: Option<usize>| s.filter(|s| px.at(*s).1 > INK);
            let across = [(side[0], side[1]), (side[2], side[3])].into_iter().filter_map(|(a, b)| Some((inked(a)?, inked(b)?)));
            let across =
                across.filter(|(a, b)| apart(*a, *b) <= rule.1 || (flag(rule.0, *a) && flag(rule.0, *b) && goes_on(*b, *a) && goes_on(*a, *b)));
            let closest = across.min_by_key(|(a, b)| apart(*a, i) + apart(*b, i));
            let filled = match closest {
                Some((a, b)) => mix(&[a, b], false),
                None => mix(&side.into_iter().flatten().collect::<Vec<_>>(), true),
            };
            Some(filled.unwrap_or(paper))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 300;
    const H: usize = 200;
    const PEN: [u8; 3] = [60, 30, 140];
    const STAMP: [u8; 3] = [120, 190, 235];

    fn sheet() -> Vec<[u8; 3]> {
        vec![[253, 253, 252]; W * H]
    }

    fn fill(sheet: &mut [[u8; 3]], [x0, y0, x1, y1]: Box4, c: [u8; 3]) {
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| y * W + x)).for_each(|i| sheet[i] = c);
    }

    /// The page after the word at `word` left it, and the ink on a white sheet.
    fn lifted(sheet: &[[u8; 3]], word: Box4) -> (Vec<[u8; 3]>, Vec<[u8; 3]>) {
        lifted_at(sheet, 0.0, word)
    }

    fn lifted_at(sheet: &[[u8; 3]], turn: f32, word: Box4) -> (Vec<[u8; 3]>, Vec<[u8; 3]>) {
        lifted_of(sheet, turn, word, &[])
    }

    fn lifted_of(sheet: &[[u8; 3]], turn: f32, word: Box4, words: &[Box4]) -> (Vec<[u8; 3]>, Vec<[u8; 3]>) {
        let rgba: Vec<u8> = sheet.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        let l = lift(&rgba, W, H, 2.0, turn, word, words).unwrap();
        let (mut left, mut ink) = (sheet.to_vec(), vec![[255; 3]; W * H]);
        let wide = l.area[2] - l.area[0];
        for (k, (i, c)) in l.ink.as_chunks::<4>().0.iter().zip(l.cover.as_chunks::<4>().0).enumerate() {
            let at = (l.area[1] + k / wide) * W + l.area[0] + k % wide;
            if c[3] == 255 {
                left[at] = [c[0], c[1], c[2]];
            }
            if i[3] > 0 {
                ink[at] = [i[0], i[1], i[2]].map(|v| v.saturating_add(255 - i[3]));
            }
        }
        (left, ink)
    }

    fn close_to(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 25)
    }

    /// A pen stroke across a stamp, with a loop past the box its letters were read in: the stroke goes,
    /// whole, and the stamp stays and closes over it.
    #[test]
    fn a_signature_leaves_the_stamp_under_it() {
        let mut page = sheet();
        fill(&mut page, [20, 90, 280, 130], STAMP);
        fill(&mut page, [80, 60, 200, 66], PEN);
        fill(&mut page, [120, 60, 126, 140], PEN);
        let (left, ink) = lifted(&page, [100, 55, 205, 145]);
        assert!((60..66).all(|y| close_to(ink[y * W + 83], PEN)), "the loop left of the box goes along");
        assert!((60..140).all(|y| close_to(ink[y * W + 123], PEN)), "the stroke is whole");
        assert!(close_to(ink[110 * W + 170], [255; 3]), "no stamp goes along");
        assert!(close_to(left[110 * W + 123], STAMP), "the stamp closes over the stroke: {:?}", left[110 * W + 123]);
        assert!(close_to(left[63 * W + 83], [253; 3]), "the paper is clean");
    }

    /// A word on a rule, and one that touches the next column's: the rules stay whole.
    #[test]
    fn a_word_leaves_the_rule_it_stands_on() {
        let black = [20, 20, 20];
        let mut page = sheet();
        fill(&mut page, [0, 120, 300, 123], black);
        (0..6).for_each(|n| fill(&mut page, [100 + n * 15, 95, 105 + n * 15, if n == 2 { 130 } else { 118 }], black));
        let (left, ink) = lifted(&page, [98, 90, 190, 126]);
        assert!((0..300).all(|x| close_to(left[121 * W + x], black)), "the rule is whole");
        assert!((95..118).all(|y| close_to(left[y * W + 102], [253; 3])), "the letters are gone");
        assert!(close_to(ink[121 * W + 150], [255; 3]), "no rule goes along");
        assert!(close_to(ink[100 * W + 102], black));
    }

    /// One word's box reaches into the line above: what stands there stays.
    #[test]
    fn a_box_read_too_high_leaves_the_line_above() {
        let black = [20, 20, 20];
        let mut page = sheet();
        for n in 0..12 {
            fill(&mut page, [40 + n * 16, 70, 50 + n * 16, 84], black);
            fill(&mut page, [40 + n * 16, 94, 50 + n * 16, 108], black);
        }
        let words = [[38, 92, 84, 110], [86, 68, 148, 110], [150, 92, 232, 110]];
        let (left, _) = lifted_of(&page, 0.0, [38, 68, 232, 110], &words);
        assert!((0..12).all(|n| close_to(left[77 * W + 45 + n * 16], black)), "the line above is whole");
        assert!((0..12).all(|n| close_to(left[101 * W + 45 + n * 16], [253; 3])), "the line is gone");
    }

    /// A word between two rules that its box touches leaves paper between them, and the rules.
    #[test]
    fn a_word_between_two_rules_leaves_the_paper_between_them() {
        let black = [20, 20, 20];
        let mut page = sheet();
        fill(&mut page, [0, 84, 300, 87], black);
        fill(&mut page, [0, 124, 300, 127], black);
        (0..8).for_each(|n| fill(&mut page, [60 + n * 20, 82, 68 + n * 20, 128], black));
        let (left, _) = lifted(&page, [58, 80, 215, 130]);
        for x in 62..206 {
            assert!((92..119).all(|y| close_to(left[y * W + x], [253; 3])), "paper at {x}");
        }
        assert!((0..300).all(|x| close_to(left[85 * W + x], black) && close_to(left[125 * W + x], black)), "the rules are whole");
    }

    /// One uneven ink is no two: a stamp's word goes whole.
    #[test]
    fn a_word_in_one_uneven_ink_goes_whole() {
        let mut page = sheet();
        for n in 0..8 {
            fill(&mut page, [60 + n * 20, 80, 72 + n * 20, 110], [110 + (n as u8) * 8, 180 + (n as u8) * 3, 230]);
        }
        let (left, _) = lifted(&page, [58, 76, 215, 114]);
        assert!((0..W).all(|x| close_to(left[95 * W + x], [253; 3])), "nothing is left");
    }

    #[test]
    fn plain_paper_has_no_ink_to_lift() {
        let rgba: Vec<u8> = sheet().iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect();
        assert!(lift(&rgba, W, H, 2.0, 0.0, [50, 50, 100, 80], &[]).is_none());
        assert!(lift(&rgba, W, H, 2.0, 0.0, [50, 50, 50, 80], &[]).is_none());
        assert!(lift(&rgba[4..], W, H, 2.0, 0.0, [50, 50, 100, 80], &[]).is_none());
    }

    /// The letters of a stamp keep the white between them where a stroke ran across: it was filled as well.
    #[test]
    fn a_stroke_across_a_stamps_letters_leaves_the_white_between_them() {
        let mut page = sheet();
        let letters = (0..8).map(|n| 20 + n * 32);
        letters.clone().for_each(|x| fill(&mut page, [x, 90, x + 14, 140], STAMP));
        let clean = page.clone();
        // A pen across the letters and high above them, its edges tinged.
        fill(&mut page, [70, 103, 210, 111], [190, 180, 225]);
        fill(&mut page, [70, 104, 210, 110], PEN);
        fill(&mut page, [136, 50, 142, 110], PEN);
        let (left, _) = lifted(&page, [68, 48, 212, 114]);
        let off = (98..116)
            .flat_map(|y| (72..208).map(move |x| y * W + x))
            .filter(|i| left[*i].iter().zip(clean[*i]).any(|(a, b)| a.abs_diff(b) > 40))
            .count();
        assert!(off < 18 * 136 / 12, "{off} pixels are not as they were");
    }

    /// Two lines, and a box that lies between them, more over the lower one: that line goes, whole, and
    /// the upper one stays as it was.
    #[test]
    fn a_box_beside_its_line_takes_the_line_it_is_mostly_over() {
        let black = [20, 20, 20];
        let mut page = sheet();
        for n in 0..14 {
            fill(&mut page, [40 + n * 15, 70, 48 + n * 15, 88], black);
            fill(&mut page, [40 + n * 15, 100, 48 + n * 15, 118], black);
        }
        let (left, ink) = lifted(&page, [38, 82, 250, 108]);
        assert!((70..88).all(|y| close_to(left[y * W + 44], black)), "the line above is whole");
        assert!((100..118).all(|y| close_to(left[y * W + 44], [253; 3])), "the line is gone");
        assert!((100..118).all(|y| close_to(ink[y * W + 44], black)), "the line goes along whole");
    }

    /// The same on a page that was scanned on its side.
    #[test]
    fn a_box_beside_its_line_on_a_page_on_its_side_takes_that_line() {
        let black = [20, 20, 20];
        let mut page = sheet();
        for n in 0..10 {
            fill(&mut page, [70, 30 + n * 15, 88, 38 + n * 15], black);
            fill(&mut page, [100, 30 + n * 15, 118, 38 + n * 15], black);
        }
        let (left, ink) = lifted(&page, [82, 28, 108, 180]);
        assert!((70..88).all(|x| close_to(left[34 * W + x], black)), "the line beside it is whole");
        assert!((100..118).all(|x| close_to(left[34 * W + x], [253; 3])), "the line is gone");
        assert!((100..118).all(|x| close_to(ink[34 * W + x], black)), "the line goes along whole");
    }

    /// A word taken from between two others leaves paper, not a streak from the one to the other.
    #[test]
    fn nothing_is_drawn_between_the_letters_on_either_side() {
        let black = [20, 20, 20];
        let mut page = sheet();
        // Letters close together, with one of another word right up against either end.
        fill(&mut page, [85, 90, 97, 110], black);
        (0..7).for_each(|n| fill(&mut page, [100 + n * 11, 90, 107 + n * 11, 110], black));
        fill(&mut page, [176, 90, 188, 110], black);
        let (left, _) = lifted(&page, [99, 88, 174, 112]);
        assert!((104..168).all(|x| close_to(left[100 * W + x], [253; 3])), "the paper between is clean");
    }

    /// A line on a page on its side is as high as its box is wide: taken for as high as it is long, the
    /// lines beside it went along.
    #[test]
    fn a_long_line_on_a_page_on_its_side_leaves_the_lines_beside_it() {
        let black = [20, 20, 20];
        let mut page = sheet();
        for n in 0..12 {
            [80, 92, 104].into_iter().for_each(|x| fill(&mut page, [x, 6 + n * 15, x + 8, 15 + n * 15], black));
        }
        for turn in [90.0, -90.0] {
            let (left, ink) = lifted_at(&page, turn, [91, 5, 101, 182]);
            for (x, stays) in [(84, true), (96, false), (108, true)] {
                assert_eq!(close_to(left[40 * W + x], black), stays, "{turn} {x}");
                assert_eq!(close_to(ink[40 * W + x], black), !stays, "{turn} {x}");
            }
        }
    }

    /// The upright box round slanted writing holds what is in its corners, above and below the writing.
    #[test]
    fn slanted_writing_leaves_what_is_in_the_corners_of_its_box() {
        let mut page = sheet();
        // Up to the right by thirty degrees, 160 long and 20 high, from (60, 150).
        let (sin, cos) = (-30.0f32).to_radians().sin_cos();
        let point = |along: f32, across: f32| (60.0 + along * cos - across * sin, 150.0 + along * sin + across * cos);
        let ends = [point(0.0, 0.0), point(160.0, 0.0), point(0.0, 20.0), point(160.0, 20.0)];
        for along in (0..1600).filter(|n| n / 100 % 2 == 0) {
            for across in 0..200 {
                let (x, y) = point(along as f32 / 10.0, across as f32 / 10.0);
                page[y as usize * W + x as usize] = PEN;
            }
        }
        fill(&mut page, [70, 75, 110, 90], PEN);
        fill(&mut page, [180, 140, 215, 155], PEN);
        let edge = |pick: fn(&(f32, f32)) -> f32, most: fn(f32, f32) -> f32| ends.iter().map(pick).reduce(most).unwrap() as usize;
        let word = [edge(|p| p.0, f32::min), edge(|p| p.1, f32::min), edge(|p| p.0, f32::max) + 1, edge(|p| p.1, f32::max) + 1];
        let (left, ink) = lifted_at(&page, -30.0, word);
        assert!(close_to(left[82 * W + 90], PEN) && close_to(left[148 * W + 200], PEN), "the corners stay");
        let (x, y) = point(85.0, 10.0);
        let middle = y as usize * W + x as usize;
        assert!(close_to(left[middle], [253; 3]) && close_to(ink[middle], PEN), "the writing goes along");
    }

    /// Lines a hair askew, a word each a step lower than the one before: the one box round a line holds
    /// half the letters of the lines above and below.
    #[test]
    fn a_line_askew_leaves_the_lines_above_and_below_it() {
        let black = [20, 20, 20];
        let mut page = sheet();
        let word = |line: usize, n: usize| [20 + n * 65, 40 + line * 24 + n * 5, 72 + n * 65, 54 + line * 24 + n * 5];
        for (line, n) in (0..3).flat_map(|line| (0..4).map(move |n| (line, n))) {
            let [x0, y0, x1, y1] = word(line, n);
            (x0..x1 - 5).step_by(9).for_each(|x| fill(&mut page, [x, y0, x + 5, y1], black));
            if (line, n) == (0, 1) {
                // Letters that run together.
                fill(&mut page, [x0, y0 + 6, x1 - 5, y0 + 9], black);
            }
        }
        // The third word was not read.
        let words: Vec<Box4> = [0, 1, 3].map(|n| word(1, n)).map(|b| [b[0] - 1, b[1] - 2, b[2] + 1, b[3] + 2]).to_vec();
        let all = [words[0][0], words[0][1], words[2][2], words[2][3]];
        let (left, ink) = lifted_of(&page, 0.0, all, &words);
        for n in 0..4 {
            let [x0, _, x1, _] = word(0, n);
            for (line, y0, y1) in [0, 2].map(|line| (line, word(line, n)[1], word(line, n)[3])) {
                let whole = (y0..y1).all(|y| (x0..x1).all(|x| left[y * W + x] == page[y * W + x]));
                assert!(whole, "word {n} of line {line} stays as it was");
            }
            let [x0, y0, x1, y1] = word(1, n);
            let gone = (y0..y1).all(|y| (x0..x1).all(|x| close_to(left[y * W + x], [253; 3])));
            assert!(gone && close_to(ink[(y0 + 5) * W + x0 + 2], black), "word {n} of the line goes along");
        }
    }

    /// The box round a large signature holds small black print as well: that stays where it is.
    #[test]
    fn a_signature_leaves_the_small_print_in_its_box() {
        let black = [20, 20, 20];
        let mut page = sheet();
        fill(&mut page, [30, 40, 260, 46], PEN);
        fill(&mut page, [30, 40, 36, 150], PEN);
        (0..8).for_each(|n| fill(&mut page, [80 + n * 14, 90, 86 + n * 14, 104], black));
        let (left, ink) = lifted(&page, [25, 35, 265, 155]);
        assert!((0..8).all(|n| close_to(left[97 * W + 83 + n * 14], black)), "the print stays");
        assert!(close_to(left[43 * W + 150], [253; 3]) && close_to(ink[120 * W + 33], PEN), "the signature goes along");
    }

    /// Between lines set close together there is more ink and blur than paper: the place is the paper's all the same.
    #[test]
    fn the_place_between_close_lines_is_as_light_as_the_paper() {
        let mut page = sheet();
        for y in (10..190).step_by(20) {
            if y != 90 {
                (0..W).for_each(|x| fill(&mut page, [x, y, x + 1, y + 14], [30 + (x * 7 % 190) as u8; 3]));
            }
        }
        fill(&mut page, [60, 92, 220, 102], [20, 20, 20]);
        let (left, _) = lifted(&page, [0, 89, 300, 105]);
        assert!(close_to(left[97 * W + 140], [253; 3]), "{:?}", left[97 * W + 140]);
    }

    /// A line in black that ends in an underlined blue link: the dots of its letters are no print beside a hand.
    #[test]
    fn the_dots_of_a_line_with_a_link_go_along() {
        let (black, blue) = ([25, 25, 30], [40, 75, 190]);
        let mut page = sheet();
        for n in 0..12 {
            let (x, ink) = (30 + n * 20, if n < 6 { black } else { blue });
            fill(&mut page, [x, 100, x + 5, 122], ink);
            fill(&mut page, [x, 91, x + 4, 95], ink);
        }
        fill(&mut page, [150, 119, 255, 122], blue);
        let (left, ink) = lifted(&page, [26, 88, 262, 124]);
        let clean = (84..118).all(|y| (20..270).all(|x| close_to(left[y * W + x], [253; 3])));
        assert!(clean && (0..12).all(|n| !close_to(ink[93 * W + 31 + n * 20], [255; 3])), "every dot goes along");
    }
}
