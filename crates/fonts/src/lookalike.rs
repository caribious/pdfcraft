//! Open faces drawn to the measures of fonts that can't be shipped: Carlito for Calibri, Caladea for
//! Cambria. Every letter is as wide and as heavy as the one it stands for, so a letter a document's
//! subset lacks can be drawn beside the ones it has.

use crate::EmbeddedFace;

const LATIN: &[&str] = &["Latn", "Grek", "Cyrl"];

macro_rules! faces {
    ($family:literal: $($style:literal $file:literal),+) => {
        [$(EmbeddedFace::new($family, $style, LATIN, include_bytes!(concat!("../../../assets/fonts/lookalike/", $file, ".ttf")))),+]
    };
}

static CARLITO: [EmbeddedFace; 4] = faces!("Carlito":
    "Regular" "Carlito-Regular", "Bold" "Carlito-Bold", "Italic" "Carlito-Italic", "Bold Italic" "Carlito-BoldItalic");
static CALADEA: [EmbeddedFace; 4] = faces!("Caladea":
    "Regular" "Caladea-Regular", "Bold" "Caladea-Bold", "Italic" "Caladea-Italic", "Bold Italic" "Caladea-BoldItalic");

/// The face that stands for the font whose [`crate::embedding::face_key`] is `key`, or that it is.
pub(crate) fn face(key: &str) -> Option<&'static EmbeddedFace> {
    let families = [("calibri", &CARLITO), ("carlito", &CARLITO), ("cambria", &CALADEA), ("caladea", &CALADEA)];
    let (style, faces) = families.into_iter().find_map(|(name, faces)| Some((key.strip_prefix(name)?, faces)))?;
    let at = match style {
        "" | "regular" | "light" => 0,
        "bold" => 1,
        "italic" | "lightitalic" => 2,
        "bolditalic" => 3,
        // Cambria Math, say, is another font.
        _ => return None,
    };
    faces.get(at)
}

#[cfg(test)]
mod tests {
    use crate::embedding::{covers, matching_faces};

    #[test]
    fn word_s_fonts_have_a_face_of_the_same_measures() {
        for (font, face) in [
            ("ABCDEF+Calibri", "Carlito Regular"),
            ("Calibri,Bold", "Carlito Bold"),
            ("Calibri-LightItalic", "Carlito Italic"),
            ("BCDEEE+Cambria-BoldItalic", "Caladea Bold Italic"),
            ("Carlito-Bold", "Carlito Bold"),
        ] {
            let found = matching_faces(font);
            assert_eq!(found.iter().map(|f| f.name()).collect::<Vec<_>>(), [face], "{font}");
            assert!(found.iter().all(|f| covers(f.bytes, "Één café, € 12 ñ")), "{font}");
        }
        for other in ["CambriaMath", "Arial", "Calibrio"] {
            assert!(!matching_faces(other).iter().any(|f| f.family == "Carlito" || f.family == "Caladea"), "{other}");
        }
    }
}
