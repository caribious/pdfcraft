//! A row drawn by one `TJ` with jumps from column to column, as one `TJ` for each column: then each
//! is a run of its own, which can be told apart, and edited without the others.

use pdfcraft_content::{Op, parse, serialize_ops};
use pdfcraft_cos::Object;

/// The narrowest jump that is no space between words, in thousandths of the font's size: a justified
/// line moves its words apart too, by less.
const COLUMN_JUMP: f64 = 1000.0;
/// The narrowest one between columns of a row that has such a jump: a long cell leaves less room.
const CELL_JUMP: f64 = 350.0;

/// Whether `data` holds a number that far below zero before a `TJ`: most content does not.
fn has_jump(data: &[u8]) -> bool {
    let digits = |from: usize| data.get(from..).unwrap_or_default().iter().take_while(|b| b.is_ascii_digit()).count();
    data.windows(2).any(|pair| pair == b"TJ") && data.iter().enumerate().any(|(i, b)| *b == b'-' && digits(i + 1) >= 3)
}

/// Whether `item` of a `TJ` moves on by `least` or more.
fn is_jump(item: &Object, least: f64) -> bool {
    item.as_f64().is_some_and(|by| by <= -least)
}

/// The parts of `op` between its jumps, and the jumps, which are then room before a
/// part instead of inside it. None when it is one part.
fn parts(op: &Op) -> Option<Vec<Op>> {
    let [Object::Array(items)] = op.operands.as_slice() else { return None };
    if !op.is("TJ") || !items.iter().any(|item| is_jump(item, COLUMN_JUMP)) {
        return None;
    }
    let text = |items: &[Object]| items.iter().any(|item| matches!(item, Object::String(s) if !s.bytes.is_empty()));
    let mut out = Vec::new();
    let mut start = 0;
    for (i, item) in items.iter().enumerate() {
        let (Some(before), Some(after)) = (items.get(start..i), items.get(i..)) else { continue };
        if is_jump(item, CELL_JUMP) && text(before) && text(after) {
            out.extend([before.to_vec(), vec![item.clone()]].map(|items| Op::new("TJ", vec![Object::Array(items)])));
            start = i + 1;
        }
    }
    (!out.is_empty()).then(|| {
        out.push(Op::new("TJ", vec![Object::Array(items.get(start..).unwrap_or_default().to_vec())]));
        out
    })
}

/// `data`, a page's content stream, with each `TJ` that jumps in parts. It draws the same.
pub(crate) fn apart(data: Vec<u8>) -> Vec<u8> {
    if !has_jump(&data) {
        return data;
    }
    let mut out = Vec::with_capacity(data.len() + data.len() / 16);
    let mut done = 0;
    for op in parse(&data).ops {
        // An operand that is not its own, or that the stream before it began, is left alone.
        if op.span.start < done || data.get(op.span.start) != Some(&b'[') {
            continue;
        }
        let (Some(parts), Some(before)) = (parts(&op), data.get(done..op.span.start)) else { continue };
        out.extend_from_slice(before);
        out.extend_from_slice(serialize_ops(&parts).trim_ascii_end());
        done = op.span.end;
    }
    out.extend_from_slice(data.get(done..).unwrap_or_default());
    out
}
