//! Geometry-based regions and mixed-style rewriting of existing text.

use super::{
    BlockStyle, Dict, Document, EditError, EmbeddedFace, HashMap, LineEdit, MAX_TYPE3_GLYPHS, Matrix, Metrics, Object, Op, PdfString, Pieces,
    RangeStyle, TextBlock, TextLine, Type3Glyph, builtin_thai_choice, coincident_ops, content_streams, fallback_face, japanese_glyph_from,
    kept_words, leans_right, needs_type3, no_fallback_font, no_glyph_for, page_dict, paragraph_separator, reveal_ops, rewritten_contents, row_break,
    same_base_font, same_font, source_encodes, source_family, source_program, source_show, source_space, source_width, splice, strip_subset_tag,
    type3_faces, type3_glyph, union, word_lines, write_type3_glyphs,
};

#[path = "text_regions/gaps.rs"]
mod gaps;
#[path = "text_regions/grouping.rs"]
mod grouping;
#[path = "text_regions/kerning.rs"]
mod kerning;
#[path = "text_regions/ocr_words.rs"]
mod ocr_words;
#[path = "text_regions/other_forms.rs"]
mod other_forms;
#[path = "text_regions/styled.rs"]
mod styled;

pub(super) use gaps::{has_own_gap, set_apart};
#[cfg(test)]
pub(crate) use grouping::is_centred as is_centred_block;
pub(super) use grouping::{alignment_frame, group_blocks, group_reading_blocks, is_centred, opens_with_marker};
pub(super) use ocr_words::rewrite_changed_words;
pub(super) use other_forms::{has_other_form, has_unread};
pub(super) use styled::{UNREAD_TYPED, existing_gap, page_bitmap_faces, rewrite_styled_block, row_sources, source_row_step};
