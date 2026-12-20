//! This build shows the app as CaribiPDF: texts the interface looks up name it so, and texts that
//! don't name the app come back unchanged.

use pdfcraft_ui_egui::i18n;

#[test]
fn the_app_is_shown_as_caripdf() {
    assert_eq!(i18n::shown_name("About PdfCraft"), "About CaribiPDF");
    assert_eq!(i18n::shown_name("Open a file"), "Open a file");
    // The upstream project's own pages keep its name.
    assert_eq!(i18n::shown_name("PdfCraft on GitHub"), "PdfCraft on GitHub");
    // Made once: the same text gives the same string back.
    assert!(std::ptr::eq(i18n::shown_name("Quit PdfCraft"), i18n::shown_name("Quit PdfCraft")));
    assert_eq!(i18n::tr(i18n::Lang::from_code("en").unwrap(), "Quit PdfCraft"), "Quit CaribiPDF");
}
