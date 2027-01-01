//! File pickers through the host's file service ([`Files`]): a pick never blocks the frame, and
//! what is done with the choice is a continuation that runs on the pass that takes the answer.
//!
//! Work that depends on the choice (writing the chosen file, then closing the tab; deleting
//! extracted pages once their folder is chosen) happens in that continuation and nowhere else.
//! One picker shows at a time and later requests wait in order: that is the file service's rule,
//! not this module's.

use std::collections::BTreeMap;
use std::path::PathBuf;

use craft::host::{PickId, PickKind, PickRequest, Picked};

use crate::PdfCraftApp;
use crate::files::PickTarget;

/// What runs with a pick's answer, given the context of the pass that takes it.
type Then = Box<dyn FnOnce(&mut PdfCraftApp, &egui::Context, Picked)>;

/// The picks asked for and not answered yet, each with the document it acts on and its
/// continuation. Keyed by ticket, in the order they were asked (tickets grow).
#[derive(Default)]
pub struct Picks {
    waiting: BTreeMap<PickId, (Option<PickTarget>, Then)>,
    /// Saves in a browser, which asks nothing: the name each downloads under, for the next pass.
    named: Vec<(Option<PickTarget>, Then, PathBuf)>,
}

impl std::fmt::Debug for Picks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picks").field("waiting", &self.waiting.keys().collect::<Vec<_>>()).finish()
    }
}

impl PdfCraftApp {
    /// Ask the host's file service for `request`, and run `then` with the answer on the pass that
    /// takes it ([`Self::process_picks`]), cancelled or not.
    ///
    /// With `target` ([`Self::pick_target`]), a choice that arrives once that document is no
    /// longer the active one, or has been edited, is dropped and the user is told
    /// ([`Self::still_pick_target`]): use it whenever `then` edits the active document or refers
    /// to its pages or objects by position. A cancelled answer reaches `then` whatever the target.
    ///
    /// A browser has no picker for where to save: there a save is answered on the next pass with
    /// the suggested file name, and writing to it through the file service downloads the file.
    pub(crate) fn pick_file(
        &mut self,
        request: PickRequest,
        target: Option<PickTarget>,
        then: impl FnOnce(&mut PdfCraftApp, &egui::Context, Picked) + 'static,
    ) {
        if request.kind == PickKind::Save && self.host.files().browser_saves() {
            let name = craft::docpath::names::safe_file_name(request.file_name.as_deref().unwrap_or_default(), "document");
            self.picks.named.push((target, Box::new(then), PathBuf::from(name)));
            self.wake.wake();
            return;
        }
        let id = self.host.files().pick(request);
        self.picks.waiting.insert(id, (target, Box::new(then)));
    }

    /// [`Self::pick_file`] for one path: `then` gets the first chosen path, and nothing runs when
    /// the picker is cancelled. On the web the path is the browser's file name.
    pub(crate) fn pick_first(
        &mut self,
        request: PickRequest,
        target: Option<PickTarget>,
        then: impl FnOnce(&mut PdfCraftApp, &egui::Context, PathBuf) + 'static,
    ) {
        self.pick_file(request, target, move |app, ctx, picked| {
            if let Some(path) = picked.first_path() {
                then(app, ctx, path);
            }
        });
    }

    /// Run the continuations of the picks answered since the last call, oldest first. Called each
    /// pass. It reads the file service's answers, not the frame's input, so a second pass in one
    /// frame finds only what was answered since the first and nothing runs twice. A continuation
    /// that asks again gets a new ticket, taken on a later pass.
    pub(crate) fn process_picks(&mut self, ctx: &egui::Context) {
        let asked: Vec<PickId> = self.picks.waiting.keys().copied().collect();
        for id in asked {
            let Some(picked) = self.host.files().take_answer(id) else { continue };
            let Some((target, then)) = self.picks.waiting.remove(&id) else { continue };
            if let Picked::Unavailable(cause) = &picked {
                self.notify_fmt("Couldn't show the file picker: {e}", &[("e", cause.as_str())]);
            }
            self.answer_pick(ctx, target, then, picked);
        }
        for (target, then, name) in std::mem::take(&mut self.picks.named) {
            self.answer_pick(ctx, target, then, Picked::Paths(vec![name]));
        }
    }

    /// Runs `then` with `picked`, unless it is a choice for a document that has changed since.
    fn answer_pick(&mut self, ctx: &egui::Context, target: Option<PickTarget>, then: Then, picked: Picked) {
        let chosen = matches!(picked, Picked::Paths(_) | Picked::Saved { .. } | Picked::Contents(_));
        if chosen && !self.still_pick_target(target) {
            return;
        }
        // Last-resort guard (AGENTS.md §4), as for commands: this work runs on behalf of the
        // command that asked, and a panic in it must not take the app down.
        if let Err(m) = pdfcraft_engine::guard(|| then(self, ctx, picked)) {
            self.notify_fmt("That didn't work: an internal error stopped it ({m}).", &[("m", m.as_str())]);
        }
    }

    /// A picker is on screen or waiting: opens and full-screen prompts hold back meanwhile.
    pub(crate) fn picks_pending(&self) -> bool {
        !self.picks.waiting.is_empty() || !self.picks.named.is_empty() || self.host.files().pending_pick().is_some()
    }
}

/// In a browser every export and copy downloads under its suggested name, and every file the app
/// asks for arrives as contents. All of these said they couldn't show a file picker, or that they
/// were still to come, or read a path that a browser doesn't have.
#[cfg(test)]
mod browser_tests {
    use std::path::Path;
    use std::sync::Arc;

    use craft::host::{AppInfo, Host, Picked, ScriptedFiles};

    use crate::PdfCraftApp;

    /// A two-page document open in an app whose files are a browser's, answering its open pickers
    /// with `picks`.
    fn browser(picks: Vec<Picked>) -> (PdfCraftApp, Arc<ScriptedFiles>, egui::Context) {
        let files = Arc::new(ScriptedFiles::answering(picks).in_browser());
        let host = Host::builder(AppInfo { id: "pdfcraft", name: "PdfCraft", version: "0" }).files(files.clone()).build();
        let mut app = PdfCraftApp::for_unit_tests_on(Arc::new(host));
        let ctx = egui::Context::default();
        app.set_option(&ctx, "language", "en").unwrap();
        app.open_bytes(&ctx, "report.pdf", None, include_bytes!("../../tests/data/form.pdf").to_vec()).unwrap();
        (app, files, ctx)
    }

    /// The names of the files downloaded so far.
    fn downloads(files: &ScriptedFiles) -> Vec<String> {
        files.written().iter().map(|p| p.display().to_string()).collect()
    }

    /// A one-pixel PNG.
    fn png() -> Vec<u8> {
        pdfcraft_engine::export::encode_png(1, 1, &[255, 0, 0, 255]).unwrap()
    }

    #[test]
    fn exports_download_under_their_suggested_names() {
        let (mut app, files, ctx) = browser(Vec::new());
        for command in ["export.docx", "export.html", "export.rtf", "export.pptx", "form.export_data", "measure.export"] {
            assert!(app.execute(&ctx, command), "{command} runs");
            app.process_picks(&ctx);
        }
        assert_eq!(downloads(&files), ["report.docx", "report.html", "report.rtf", "report.pptx", "report.xfdf", "measurements.csv"]);
        assert!(files.file(Path::new("report.docx")).unwrap().starts_with(b"PK"), "a Word file is a zip");
        assert!(files.requests().is_empty(), "no save picker is asked for");
        assert!(!app.picks_pending());
    }

    #[test]
    fn an_image_picked_in_a_browser_is_placed_on_the_page() {
        let (mut app, _, ctx) = browser(vec![Picked::Contents(vec![("logo.png".into(), png())])]);
        let undo = |app: &PdfCraftApp| app.session.get(app.active_ids().unwrap().1).unwrap().undo_depth();
        let before = undo(&app);
        app.add_image_dialog();
        app.process_picks(&ctx);
        assert_eq!(undo(&app), before + 1, "the image is one edit");
    }

    #[test]
    fn a_file_is_attached_and_saved_again_in_a_browser() {
        let (mut app, files, ctx) = browser(vec![Picked::Contents(vec![("notes.txt".into(), b"hello".to_vec())])]);
        app.attach_file_dialog();
        app.process_picks(&ctx);
        let (_, id) = app.active_ids().unwrap();
        assert_eq!(app.session.get(id).unwrap().info.attachments.len(), 1);
        app.attachment_action(&ctx, id, 0, false);
        app.process_picks(&ctx);
        assert_eq!(files.file(Path::new("notes.txt")).as_deref(), Some(&b"hello"[..]));
    }
}
