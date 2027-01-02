//! Scan & OCR ▸ Recognize text in the real shell (egui_kittest): the dialog, the run and its
//! result (skipped without the OCR models: `cargo xtask models`).

use std::sync::Arc;

use crate::support::AppHarness as _;
use craft::host::{InlineJobs, Picked, ScriptedFiles};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use pdfcraft_engine::ocr::{OcrPage, OcrSettings, PlacedWord};
use pdfcraft_engine::{AddedText, Edit, Session, export};
use pdfcraft_ui_egui::PdfCraftApp;

/// The app on a host whose jobs run at once and whose pickers answer from `files`.
fn app_on(files: Arc<ScriptedFiles>) -> PdfCraftApp {
    crate::support::test_app(crate::support::host_with(Arc::new(InlineJobs), files))
}

/// Sets a field of the open dialog as the user editing that control would.
fn set_field(h: &mut Harness<'_, PdfCraftApp>, field: &str, value: serde_json::Value) {
    let ctx = h.ctx.clone();
    // PLAN: assumed `OpenDialog::id` and `DialogHost::open_dialogs`/`set_json_field` as listed in the framework's `DialogHost`.
    let id = h.state().dialogs.open_dialogs().first().expect("the dialog is open").id;
    h.state_mut().dialogs.set_json_field(&ctx, id, field, value).unwrap();
    h.run_steps(2);
}

/// Presses OK of the open Recognize Text dialog.
fn confirm_recognize(h: &mut Harness<'_, PdfCraftApp>) {
    use craft::ui::dialog::{HeldOk, dialog_id};
    let ctx = h.ctx.clone();
    let id = dialog_id("ocr.recognize");
    // Recognize Text holds OK until the app has accepted the request. The first
    // confirmation files it rather than closing the dialog.
    assert!(!h.state_mut().dialogs.confirm_by_id(&ctx, id), "held OK must not close before the app answers");
    assert_eq!(h.state().dialogs.held_state(id), Some(HeldOk::Waiting), "OK was enabled and filed");
    h.run_steps(3);
    assert!(!h.state().dialogs.open_dialogs().iter().any(|dialog| dialog.id == id), "the accepted dialog closed");
}

/// The text of the notice on screen.
fn notice(h: &Harness<'_, PdfCraftApp>) -> String {
    // PLAN: assumed `support::shown_notice(&Harness) -> Option<String>` (pdf-chrome-w9).
    crate::support::shown_notice(h).unwrap_or_default()
}

/// A one-page PDF that is only a picture of a sentence.
fn scan() -> Vec<u8> {
    let mut s = Session::new();
    let text = s.create_from_text("t", "Recognize these scanned words").unwrap();
    let id = s.open("text.pdf", None, text, None).unwrap();
    let png = export::Exporter::new(s.get(id).unwrap()).png(0, 150.0).unwrap();
    s.create_from_images(&[("scan.png".into(), png)]).unwrap().to_vec()
}

/// A one-page PDF of real text, no picture.
fn text_page() -> Vec<u8> {
    Session::new().create_from_text("t", "Real text, no picture").unwrap().to_vec()
}

#[test]
fn recognize_text_dialog_adds_searchable_text() {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = app_on(Arc::new(ScriptedFiles::new()));
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "scan.pdf", None, scan()).unwrap();
            app
        }
    });
    h.run_steps(4);
    assert!(h.execute("ocr.recognize"));
    h.run_steps(2);
    h.get_by_label("Current page (1)");
    h.get_by_label("Document language");
    h.get_by_label("Output");
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    confirm_recognize(&mut h);
    h.run_steps(3);
    assert!(h.state().ocr_run.is_none(), "finished");
    let toast = notice(&h);
    assert!(toast.starts_with("Recognized ") && toast.contains("on 1 page"), "{toast}");
    let app = h.state();
    let id = app.active_ids().unwrap().1;
    assert_eq!(app.session.get(id).unwrap().can_undo(), Some("Recognize text"));
}

#[test]
fn recognize_text_in_multiple_files_writes_searchable_copies() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("pdfcraft-ocr-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The folder pick is answered by the script; the copies are written through the host's files.
    let files = Arc::new(ScriptedFiles::answering([Picked::Paths(vec![dir.clone()])]));
    let service = files.clone();
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = app_on(service);
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app
        }
    });
    h.run_steps(2);
    let ctx_h = h.ctx.clone();
    h.state_mut().use_files(&ctx_h, pdfcraft_ui_egui::FilePurpose::Ocr, vec![("one.pdf".into(), scan()), ("two.pdf".into(), scan())]);
    h.run_steps(4);
    assert!(h.state().ocr_batch.is_none(), "finished");
    let toast = notice(&h);
    assert!(toast.starts_with("Recognized ") && toast.ends_with("in 2 files"), "{toast}");
    for name in ["one.pdf", "two.pdf"] {
        let bytes = files.file(&dir.join(name)).expect("the copy was written");
        assert!(bytes.len() > scan().len(), "an incremental update was appended");
    }
}

/// #1028: "Also recognize pages that already have text" reads a picture on a page that has its own
/// text, without adding that text a second time.
#[test]
fn recognize_text_can_read_pictures_on_pages_with_text() {
    let hybrid = {
        let mut s = Session::new();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(scan()), None).unwrap();
        let (w, h) = {
            let p = &s.get(id).unwrap().info.pages[0];
            (p.width as f64, p.height as f64)
        };
        let note =
            AddedText { rect: [w * 0.1, h * 0.75, w * 0.9, h * 0.85], text: "Invoice reference 4711".into(), size: 18.0, ..Default::default() };
        s.apply(id, Edit::AddText { page: 0, text: note }).unwrap();
        s.save_bytes(id).unwrap().to_vec()
    };
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = app_on(Arc::new(ScriptedFiles::new()));
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "hybrid.pdf", None, hybrid).unwrap();
            app
        }
    });
    h.run_steps(4);
    assert!(h.execute("ocr.recognize"));
    h.run_steps(2);
    assert!(h.state().ocr_draft.settings().skip_text_pages, "pages with text are skipped by default");
    // The draft takes the dialog's values when it is confirmed.
    set_field(&mut h, "skip_text_pages", serde_json::json!(false));
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    confirm_recognize(&mut h);
    h.run_steps(3);
    assert!(!h.state().ocr_draft.settings().skip_text_pages, "the confirmed choice reached the draft");
    assert!(h.state().ocr_run.is_none(), "finished");
    let toast = notice(&h);
    assert!(toast.starts_with("Recognized ") && toast.ends_with("on 1 page"), "{toast}");
    let app = h.state();
    let id = app.active_ids().unwrap().1;
    let doc = app.session.get(id).unwrap();
    assert_eq!(doc.can_undo(), Some("Recognize text"));
    let mut r = pdfcraft_render::PageRenderer::new(doc.bytes.clone(), Default::default());
    let text = r.render(pdfcraft_render::RenderRequest { page: 0, kind: pdfcraft_render::RequestKind::Text, scale: 1.0, ..Default::default() });
    let text = text.text.unwrap().plain_text().to_lowercase();
    assert_eq!((text.matches("invoice").count(), text.matches("scanned").count()), (1, 1), "{text}");
}

/// Edit text & images on a scanned page: an OCR word (invisible text over the scan) opens for
/// editing on a click, stays open when the pointer leaves it, and its editor hides the scanned
/// word instead of showing it through.
#[test]
fn an_ocr_word_opens_for_editing_and_stays_open() {
    use pdfcraft_engine::ocr::PlacedWord;
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "scan.pdf", None, scan()).unwrap();
            let id = app.views[0].id;
            let ph = app.session.get(id).unwrap().info.pages[0].height as f64;
            let words = vec![PlacedWord {
                bold: false,
                text: "Recognize".into(),
                origin: [72.0, ph - 100.0],
                across: [80.0, 0.0],
                up: [0.0, 14.0],
                confidence: None,
                source: "ocrs".into(),
                look: Default::default(),
            }];
            app.session.apply(id, Edit::AddOcrText { page: 0, words }).unwrap();
            app.set_option(&egui::Context::default(), "zoom", "100").unwrap();
            assert!(app.execute(&egui::Context::default(), "edit.edit_text"));
            app
        }
    });
    crate::support::settle(&mut h);
    let (r, k) = {
        let app = h.state();
        let d = app.session.get(app.views[0].id).unwrap();
        assert!(d.text_blocks(0).first().is_some_and(|b| b.invisible));
        let r = app.views[0].page_screen_rect(0).unwrap();
        (r, r.width() / d.info.pages[0].width)
    };
    // The word, 100 pt from the top of the page.
    let p = r.min + egui::vec2(100.0, 93.0) * k;
    h.hover_at(p);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
    }
    h.run_steps(4);
    let opened = |h: &Harness<'_, PdfCraftApp>| h.state().views[0].session.line_editor.as_ref().map(|e| e.text.clone());
    assert_eq!(opened(&h).as_deref(), Some("Recognize"));
    assert!(h.state().views[0].session.image_selection.is_none(), "the scan under the word isn't selected");
    h.hover_at(r.min + egui::vec2(300.0, 400.0) * k);
    h.run_steps(4);
    assert_eq!(opened(&h).as_deref(), Some("Recognize"), "moving the pointer away keeps the word open");
}

fn edit_harness(pdf: Vec<u8>) -> Harness<'static, PdfCraftApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(move |cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = app_on(Arc::new(ScriptedFiles::new()));
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "doc.pdf", None, pdf).unwrap();
            app
        }
    });
    h.run_steps(4);
    h
}

/// Like Acrobat's "Converting scanned page to Editable Text and Images": turning Edit on for a
/// scanned page recognizes its words first (one undoable "Recognize text" step), once. Undoing it
/// is not undone again by the next frame.
#[test]
fn editing_a_scanned_page_recognizes_its_text_first_and_only_once() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let mut h = edit_harness(scan());
    let id = h.state().active_ids().unwrap().1;
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None, "nothing is recognized before Edit");
    assert!(h.execute("edit.edit_text"));
    h.run_steps(4);
    assert!(h.state().ocr_run.is_none(), "finished");
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), Some("Recognize text"));
    // Undo takes the text layer away and Edit does not put it back.
    let ctx = h.ctx.clone();
    h.state_mut().undo(&ctx);
    h.run_steps(4);
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None);
    h.run_steps(4);
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None, "recognized only once per page");
}

/// #6655: undoing the recognition Edit ran by itself leaves the scan without editable text, and
/// Edit won't read it again, so the notice says how to get it back.
#[test]
fn undoing_edits_own_recognition_says_how_to_get_the_text_back() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let mut h = edit_harness(scan());
    let id = h.state().active_ids().unwrap().1;
    assert!(h.execute("edit.edit_text"));
    h.run_steps(4);
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), Some("Recognize text"));
    h.undo();
    h.run_steps(2);
    assert_eq!(
        notice(&h),
        "Undid Recognize text, which Edit ran on this scanned page. Redo makes its text editable again. Scan & OCR ▸ Recognize text reads the page again."
    );
}

/// #6655: undoing any other step says only what it undid. This needs no OCR models.
#[test]
fn undoing_a_plain_step_says_only_what_it_undid() {
    let mut h = edit_harness(text_page());
    let id = h.state().active_ids().unwrap().1;
    h.state_mut().session.apply(id, Edit::InsertBlankPage { at: 1, width: 595.0, height: 842.0 }).unwrap();
    h.undo();
    h.run_steps(2);
    assert_eq!(notice(&h), "Undid Insert blank page");
}

/// The Edit tab (its tool panel) turns Edit on without picking Edit text & images, and Acrobat's
/// conversion happens there too.
#[test]
fn the_edit_panel_recognizes_a_scanned_page_too() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let mut h = edit_harness(scan());
    let id = h.state().active_ids().unwrap().1;
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None);
    h.set_option("tool", "edit").unwrap();
    h.run_steps(4);
    assert!(h.state().ocr_run.is_none(), "finished");
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), Some("Recognize text"));
}

/// A scan with only a comment (a text box) over it is still a scan: Edit reads the picture. The
/// comment's own words are not read into the layer, and it counts as no page text.
#[test]
fn editing_a_scan_with_a_comment_over_it_recognizes_the_picture() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let with_comment = {
        let mut s = Session::new();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(scan()), None).unwrap();
        let (w, h) = {
            let p = &s.get(id).unwrap().info.pages[0];
            (p.width as f64, p.height as f64)
        };
        let shape = pdfcraft_engine::Shape::TextBox { rect: [w * 0.1, h * 0.75, w * 0.9, h * 0.85], font_size: 18.0 };
        let style = pdfcraft_engine::Style::default_for(&shape);
        let note = pdfcraft_engine::NewAnnotation { page: 0, shape, style, contents: "Invoice reference 4711".into(), author: "Test".into() };
        s.apply(id, Edit::AddAnnotation(note)).unwrap();
        s.save_bytes(id).unwrap().to_vec()
    };
    let mut h = edit_harness(with_comment);
    let id = h.state().active_ids().unwrap().1;
    assert!(h.execute("edit.edit_text"));
    h.run_steps(4);
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), Some("Recognize text"));
}

/// A born-digital page with a full-page background picture and real text (a flyer, a slide
/// export) must not change just because Edit is turned on (maintainer review of #1609).
#[test]
fn editing_a_page_with_text_over_a_background_picture_changes_nothing() {
    let hybrid = {
        let mut s = Session::new();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(scan()), None).unwrap();
        let (w, h) = {
            let p = &s.get(id).unwrap().info.pages[0];
            (p.width as f64, p.height as f64)
        };
        let note =
            AddedText { rect: [w * 0.1, h * 0.75, w * 0.9, h * 0.85], text: "Invoice reference 4711".into(), size: 18.0, ..Default::default() };
        s.apply(id, Edit::AddText { page: 0, text: note }).unwrap();
        s.save_bytes(id).unwrap().to_vec()
    };
    let mut h = edit_harness(hybrid);
    let id = h.state().active_ids().unwrap().1;
    assert!(h.execute("edit.edit_text"));
    h.run_steps(6);
    assert!(h.state().ocr_run.is_none());
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None, "nothing was recognized or marked modified");
    assert!(!h.state().session.get(id).unwrap().dirty, "the file is not marked modified");
    // And Edit says nothing about recognizing: no progress, no "0 words ... already had text".
    let toast = notice(&h);
    assert!(!toast.contains("ecogniz") && !toast.contains("already had text"), "{toast:?}");
}

/// A filled-in form (a scan of the printed form with the filled-in values typed over it as real
/// text) is read by Edit all the same: the picture holds most of the page's words, so it is no
/// flyer with a background picture. The typed values are not read twice.
#[test]
fn editing_a_scanned_form_with_typed_values_recognizes_the_scan() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let filled = {
        let mut s = Session::new();
        let scan = include_bytes!("../../../../packaging/web/caripdf/e2e/proefscan.pdf").to_vec();
        let id = s.open("scan.pdf", None, std::sync::Arc::new(scan), None).unwrap();
        let (w, h) = {
            let p = &s.get(id).unwrap().info.pages[0];
            (p.width as f64, p.height as f64)
        };
        let value = AddedText { rect: [w * 0.55, h * 0.1, w * 0.9, h * 0.2], text: "Kralendijk 4711".into(), size: 60.0, ..Default::default() };
        s.apply(id, Edit::AddText { page: 0, text: value }).unwrap();
        s.save_bytes(id).unwrap().to_vec()
    };
    let mut h = edit_harness(filled);
    let id = h.state().active_ids().unwrap().1;
    assert!(h.execute("edit.edit_text"));
    crate::support::settle(&mut h);
    let doc = h.state().session.get(id).unwrap();
    assert_eq!(doc.can_undo(), Some("Recognize text"), "the scan under the typed values is read");
    let blocks: Vec<String> = doc.text_blocks(0).into_iter().map(|b| b.text).collect();
    assert!(blocks.iter().any(|t| t.contains("Holder")) && blocks.iter().any(|t| t.contains("NORTHWIND")), "{blocks:?}");
    assert_eq!(blocks.iter().filter(|t| t.contains("Kralendijk")).count(), 1, "the typed value once: {blocks:?}");
}

/// A page that is not a scan when Edit looks at it is looked at again after the document changes:
/// adding a picture of text that covers it turns it into a scan, and Edit then reads it (and does
/// so once).
#[test]
fn a_page_that_becomes_a_scan_while_edit_is_on_is_recognized() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let png = {
        let mut s = Session::new();
        let text = s.create_from_text("t", "Recognize these scanned words").unwrap();
        let id = s.open("text.pdf", None, text, None).unwrap();
        export::Exporter::new(s.get(id).unwrap()).png(0, 150.0).unwrap()
    };
    let blank = Session::new().create_blank(595.0, 842.0, 1).unwrap().to_vec();
    let mut h = edit_harness(blank);
    let id = h.state().active_ids().unwrap().1;
    assert!(h.execute("edit.edit_text"));
    h.run_steps(4);
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), None, "a blank page is no scan: nothing happened");
    // The same page, now with a picture of text over all of it.
    h.state_mut()
        .session
        .apply(id, Edit::AddImage { page: 0, rect: Some([0.0, 0.0, 595.0, 842.0]), name: "scan.png".into(), bytes: std::sync::Arc::new(png) })
        .unwrap();
    h.run_steps(6);
    assert!(h.state().ocr_run.is_none(), "finished");
    assert_eq!(h.state().session.get(id).unwrap().can_undo(), Some("Recognize text"));
}

/// Edit changes the document only while the user is editing: not in Read mode (which leaves the Edit
/// tool picked), and not beneath a dialog. The page is recognized once those are gone.
#[test]
fn edit_recognizes_a_scan_only_outside_read_mode_and_beneath_no_dialog() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    let mut h = edit_harness(scan());
    let id = h.state().active_ids().unwrap().1;
    let undo = |h: &Harness<'static, PdfCraftApp>| -> Option<String> { h.state().session.get(id).unwrap().can_undo().map(String::from) };
    // Read mode with the Edit tool still picked.
    assert!(h.execute("edit.edit_text"));
    h.set_option("mode", "read").unwrap();
    h.run_steps(5);
    assert_eq!(undo(&h), None, "not in Read mode");
    // A dialog over the window.
    h.set_option("mode", "edit").unwrap();
    assert!(h.execute("tools.js_console"));
    h.run_steps(5);
    assert_eq!(undo(&h), None, "not beneath a dialog");
    // Both gone: it is read now.
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    assert_eq!(undo(&h).as_deref(), Some("Recognize text"));
}

/// A placed word the review can hold (its box sits where a real one would).
fn placed(text: &str, confidence: f32) -> PlacedWord {
    PlacedWord {
        bold: false,
        text: text.into(),
        origin: [40.0, 40.0],
        across: [50.0, 0.0],
        up: [0.0, 12.0],
        confidence: Some(confidence),
        source: "ocrs".into(),
        look: Default::default(),
    }
}

/// The OCR Verify screen (Scan & OCR ▸ Correct recognized text) in the real shell: every
/// control is live, the keyboard walks the uncertain words, the inspector removes and restores
/// through clicks, and Accept applies the review as one undoable step. The recognition is
/// loaded directly, so this runs without the OCR models.
#[test]
fn ocr_verify_screen_controls_keyboard_and_accept() {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "scan.pdf", None, scan()).unwrap();
            app
        }
    });
    h.run_steps(4);
    assert!(h.execute("ocr.correct"));
    h.run_steps(3);
    // The screen's controls are all present (no dead controls).
    h.get_by_label("Run OCR");
    h.get_by_label("Reject");
    h.get_by_label("Next uncertain");
    h.get_by_label("Previous uncertain");
    h.get_by_label("Page verified");
    h.get_by_label("Exit");
    use pdfcraft_ui_egui::Phase;
    assert_eq!(h.state().ocr_verify.phase, Phase::Idle);
    // The guards hold in the real UI: Reject outside ReviewReady is ignored, not acted on.
    h.get_by_label("Reject").click();
    h.run_steps(2);
    assert_eq!(h.state().ocr_verify.phase, Phase::Idle);
    // A recognition result, as the worker would deliver it.
    {
        let app = h.state_mut();
        let id = app.active_ids().unwrap().1;
        let job = app.session.ocr_job(id, &[0], OcrSettings::default()).unwrap();
        let page = OcrPage {
            already_on_page: 0,
            replaces: false,
            page: 0,
            words: vec![placed("Helo", 40.0), placed("wrold", 95.0)],
            skipped: None,
            notes: Vec::new(),
        };
        app.ocr_verify.load(id, job.guard.clone(), vec![page]);
    }
    h.run_steps(3);
    assert_eq!(h.state().ocr_verify.phase, Phase::ReviewReady);
    // F8 walks to the Low-band word; the inspector shows it.
    h.key_press(egui::Key::F8);
    h.run_steps(2);
    assert_eq!(h.state().ocr_verify.selected, Some((0, 0)));
    h.get_by_label("Remove").click();
    h.run_steps(2);
    assert!(h.state().ocr_verify.is_removed((0, 0)), "Remove strikes the word out");
    h.get_by_label("Restore").click();
    h.run_steps(2);
    assert!(!h.state().ocr_verify.is_removed((0, 0)), "Restore brings it back");
    // Ctrl+T marks the page reviewed (the checkbox flips).
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
    h.run_steps(2);
    assert!(h.state().ocr_verify.review.verified_pages.contains(&0), "Ctrl+T marks the page verified");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
    h.run_steps(2);
    assert!(!h.state().ocr_verify.review.verified_pages.contains(&0));
    // Accept applies the whole review as ONE undoable step on the open document.
    h.get_by_label("Accept").click();
    h.run_steps(3);
    assert_eq!(h.state().ocr_verify.phase, Phase::Idle, "a successful accept ends the review");
    let app = h.state();
    let id = app.active_ids().unwrap().1;
    assert_eq!(app.session.get(id).unwrap().can_undo(), Some("Recognize text"));
    let toast = notice(&h);
    assert!(toast.contains("one undoable step"), "{toast}");
}

/// F8 with nothing to review is a no-op: the walk never invents a selection. The recognition is
/// loaded directly (no models needed).
#[test]
fn ocr_verify_screen_empty_walk() {
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.open_bytes(&egui::Context::default(), "scan.pdf", None, scan()).unwrap();
            app
        }
    });
    h.run_steps(4);
    assert!(h.execute("ocr.correct"));
    h.run_steps(3);
    {
        let app = h.state_mut();
        let id = app.active_ids().unwrap().1;
        let job = app.session.ocr_job(id, &[0], OcrSettings::default()).unwrap();
        let page = OcrPage { already_on_page: 0, replaces: false, page: 0, words: vec![placed("Fine", 95.0)], skipped: None, notes: Vec::new() };
        app.ocr_verify.load(id, job.guard.clone(), vec![page]);
    }
    h.run_steps(3);
    // Nothing asks for review: F8 selects nothing instead of wrapping into an error.
    h.key_press(egui::Key::F8);
    h.run_steps(2);
    assert_eq!(h.state().ocr_verify.selected, None);
}

/// On a scan, after one OCR word was edited and closed by a click beside the page, another OCR word
/// still moves by dragging it.
#[test]
fn an_ocr_word_still_moves_after_another_was_edited() {
    use pdfcraft_engine::ocr::PlacedWord;
    let mut h = Harness::builder().with_size(egui::vec2(1400.0, 900.0)).build_eframe(|cc| {
        crate::support::install_runtime(&cc.egui_ctx);
        {
            let mut app = crate::control::new_app();
            app.set_option(&egui::Context::default(), "language", "en").unwrap();
            app.open_bytes(&egui::Context::default(), "scan.pdf", None, scan()).unwrap();
            let id = app.views[0].id;
            let ph = app.session.get(id).unwrap().info.pages[0].height as f64;
            // As on the form: the label and the (bold) value on one row.
            let word = |text: &str, x: f64, w: f64, bold: bool| PlacedWord {
                bold,
                text: text.into(),
                origin: [x, ph - 100.0],
                across: [w, 0.0],
                up: [0.0, 14.0],
                confidence: None,
                source: "ocrs".into(),
                look: Default::default(),
            };
            app.session
                .apply(
                    id,
                    Edit::AddOcrText {
                        page: 0,
                        words: vec![word("Holder", 72.0, 60.0, false), word("NORTHWIND", 250.0, 110.0, true), word("TRADING", 370.0, 90.0, true)],
                    },
                )
                .unwrap();
            app.set_option(&egui::Context::default(), "zoom", "30").unwrap();
            assert!(app.execute(&egui::Context::default(), "edit.edit_text"));
            app
        }
    });
    crate::support::settle(&mut h);
    let blocks = |h: &Harness<'_, PdfCraftApp>| {
        let app = h.state();
        app.session.get(app.views[0].id).unwrap().text_blocks(0)
    };
    let (r, k, ph) = {
        let app = h.state();
        let d = app.session.get(app.views[0].id).unwrap();
        let r = app.views[0].page_screen_rect(0).unwrap();
        (r, r.width() / d.info.pages[0].width, d.info.pages[0].height)
    };
    // The middle of a word's box, on screen.
    let at =
        |b: &pdfcraft_engine::TextBlock| r.min + egui::vec2(((b.rect[0] + b.rect[2]) / 2.0) as f32, ph - ((b.rect[1] + b.rect[3]) / 2.0) as f32) * k;
    let click = |h: &mut Harness<'static, PdfCraftApp>, p: egui::Pos2| {
        h.hover_at(p);
        h.run_steps(2);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        }
        h.run_steps(4);
    };
    let north = blocks(&h).into_iter().find(|b| b.text.starts_with("NORTHWIND")).unwrap();
    click(&mut h, at(&north));
    assert_eq!(h.state().views[0].session.line_editor.as_ref().map(|e| e.text.as_str()), Some("NORTHWIND TRADING"));
    // Typed, as a user does: select all, then the new word.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text("Contoso".into()));
    h.run_steps(4);
    assert_eq!(h.state().views[0].session.line_editor.as_ref().map(|e| e.text.as_str()), Some("Contoso"), "typed");
    // Beside the page, on the canvas.
    let beside = if r.right() + 40.0 < 1390.0 { egui::pos2(r.right() + 30.0, r.top() + 100.0) } else { egui::pos2(r.center().x, r.bottom() + 30.0) };
    assert!(beside.y < 890.0, "{r:?}");
    click(&mut h, beside);
    crate::support::settle(&mut h);
    assert!(h.state().views[0].session.line_editor.is_none(), "the click beside closes it");
    assert!(blocks(&h).iter().any(|b| b.text == "Contoso"), "the edit is applied: {:?}", blocks(&h).iter().map(|b| &b.text).collect::<Vec<_>>());
    let before = blocks(&h).into_iter().find(|b| b.text == "Holder").unwrap();
    let from = at(&before);
    let to = from + egui::vec2(0.0, 60.0 * k);
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=5 {
        h.hover_at(from + (to - from) * (i as f32 / 5.0));
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(4);
    crate::support::settle(&mut h);
    assert!(h.state().views[0].session.line_editor.is_none(), "the drag opens nothing");
    let after = blocks(&h).into_iter().find(|b| b.text == "Holder").unwrap();
    assert!((after.rect[1] - (before.rect[1] - 60.0)).abs() < 2.0, "Holder moves 60 pt down: {:?} → {:?}", before.rect, after.rect);
}

/// As [`an_ocr_word_still_moves_after_another_was_edited`], with the words read by OCR when Edit
/// opens the scan, as the web build does.
#[test]
fn a_recognized_word_still_moves_after_another_was_edited() {
    if !pdfcraft_engine::ocr::available() {
        eprintln!("skipped: OCR models not installed");
        return;
    }
    // The web e2e test's synthetic form: a 300 dpi scan of a made-up form, no text layer.
    let pdf = include_bytes!("../../../../packaging/web/caripdf/e2e/proefscan.pdf").to_vec();
    let mut h = edit_harness(pdf);
    h.state_mut().set_option(&egui::Context::default(), "zoom", "30").unwrap();
    assert!(h.execute("edit.edit_text"));
    crate::support::settle(&mut h);
    let blocks = |h: &Harness<'_, PdfCraftApp>| {
        let app = h.state();
        app.session.get(app.views[0].id).unwrap().text_blocks(0)
    };
    let (r, k, ph) = {
        let app = h.state();
        let d = app.session.get(app.views[0].id).unwrap();
        let r = app.views[0].page_screen_rect(0).unwrap();
        (r, r.width() / d.info.pages[0].width, d.info.pages[0].height)
    };
    let at =
        |b: &pdfcraft_engine::TextBlock| r.min + egui::vec2(((b.rect[0] + b.rect[2]) / 2.0) as f32, ph - ((b.rect[1] + b.rect[3]) / 2.0) as f32) * k;
    let click = |h: &mut Harness<'static, PdfCraftApp>, p: egui::Pos2| {
        h.hover_at(p);
        h.run_steps(2);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        }
        h.run_steps(4);
    };
    let north = blocks(&h).into_iter().find(|b| b.text.starts_with("NORTHWIND")).expect("NORTHWIND is read");
    click(&mut h, at(&north));
    assert!(h.state().views[0].session.line_editor.is_some(), "the click opens it");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.event(egui::Event::Text("CONTOSO".into()));
    h.run_steps(4);
    // Under the page, on the canvas.
    let beside = egui::pos2(r.center().x, r.bottom() + 60.0);
    assert!(beside.y < 890.0, "{r:?}");
    click(&mut h, beside);
    crate::support::settle(&mut h);
    assert!(h.state().views[0].session.line_editor.is_none(), "the click beside closes it");
    let before = blocks(&h).into_iter().find(|b| b.text == "Holder").expect("Holder is read");
    let from = at(&before);
    let to = from + egui::vec2(0.0, 60.0 * k);
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=5 {
        h.hover_at(from + (to - from) * (i as f32 / 5.0));
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(4);
    crate::support::settle(&mut h);
    let after = blocks(&h).into_iter().find(|b| b.text == "Holder").unwrap();
    assert!((after.rect[1] - (before.rect[1] - 60.0)).abs() < 2.0, "Holder moves 60 pt down: {:?} → {:?}", before.rect, after.rect);
}
