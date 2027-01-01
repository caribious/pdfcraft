//! A browser's file service that can read again what the user picked.
//!
//! A browser gives a picked file's contents once, with its name and no path. A dialog's Browse…
//! keeps only the name, as a path (a list of files to number, a list of words to redact), and
//! reads it when its button is pressed; in a browser there was nothing to read by then.
//! [`PageFiles`] keeps the contents, under their names, while the page is open.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use craft::host::{FileError, FileHandle, Files, PendingPick, PickId, PickRequest, Picked, WriteIntent};

/// The most bytes kept; the files picked longest ago go first.
const MAX_KEPT: usize = 256 << 20;

/// `inner`, with the files it picked still readable by name.
pub struct PageFiles {
    inner: Arc<dyn Files>,
    /// The picked files, the latest last.
    kept: Mutex<Vec<(PathBuf, Vec<u8>)>>,
}

impl PageFiles {
    /// Wraps a browser's file service.
    pub fn new(inner: Arc<dyn Files>) -> Self {
        Self { inner, kept: Mutex::new(Vec::new()) }
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Vec<(PathBuf, Vec<u8>)>> {
        self.kept.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn keep(&self, files: &[(String, Vec<u8>)]) {
        let mut kept = self.kept();
        for (name, bytes) in files {
            let name = PathBuf::from(name);
            kept.retain(|(n, _)| *n != name);
            if bytes.len() > MAX_KEPT {
                continue;
            }
            let mut total = kept.iter().fold(bytes.len(), |sum, (_, b)| sum.saturating_add(b.len()));
            while total > MAX_KEPT && !kept.is_empty() {
                total = total.saturating_sub(kept.remove(0).1.len());
            }
            kept.push((name, bytes.clone()));
        }
    }
}

impl Files for PageFiles {
    fn pick(&self, request: PickRequest) -> PickId {
        self.inner.pick(request)
    }

    fn pick_with_read_limit(&self, request: PickRequest, limit: usize) -> PickId {
        self.inner.pick_with_read_limit(request, limit)
    }

    fn take_answer(&self, id: PickId) -> Option<Picked> {
        let answer = self.inner.take_answer(id);
        if let Some(Picked::Contents(files)) = &answer {
            self.keep(files);
        }
        answer
    }

    fn take_handles(&self, id: PickId) -> Option<Vec<FileHandle>> {
        self.inner.take_handles(id)
    }

    fn forget(&self, id: PickId) {
        self.inner.forget(id);
    }

    fn pending_pick(&self) -> Option<PendingPick> {
        self.inner.pending_pick()
    }

    fn read_metadata(&self, path: &Path) -> Result<(bool, u64), FileError> {
        let size = self.kept().iter().find(|(n, _)| n == path).map(|(_, b)| b.len() as u64);
        size.map_or_else(|| self.inner.read_metadata(path), |size| Ok((true, size)))
    }

    fn read(&self, path: &Path) -> Result<Vec<u8>, FileError> {
        let bytes = self.kept().iter().find(|(n, _)| n == path).map(|(_, b)| b.clone());
        bytes.map_or_else(|| self.inner.read(path), Ok)
    }

    fn write(&self, path: &Path, bytes: &[u8], intent: WriteIntent) -> Result<bool, FileError> {
        self.inner.write(path, bytes, intent)
    }

    // Not a picked file: a download of that name replaces nothing.
    fn exists(&self, path: &Path) -> bool {
        self.inner.exists(path)
    }

    fn last_folder(&self, purpose: &str) -> Option<PathBuf> {
        self.inner.last_folder(purpose)
    }

    fn save(&self, request: PickRequest, bytes: Vec<u8>) -> PickId {
        self.inner.save(request, bytes)
    }

    fn can_pick(&self) -> bool {
        self.inner.can_pick()
    }

    fn browser_saves(&self) -> bool {
        self.inner.browser_saves()
    }

    fn saves_to_page(&self) -> bool {
        self.inner.saves_to_page()
    }

    fn answer_next(&self, picked: Picked) -> Result<(), FileError> {
        self.inner.answer_next(picked)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use craft::host::ScriptedFiles;

    #[test]
    fn a_picked_file_is_read_again_by_its_name() {
        let picked = |bytes: &[u8]| Picked::Contents(vec![("a.pdf".to_string(), bytes.to_vec())]);
        let files = PageFiles::new(Arc::new(ScriptedFiles::answering([picked(b"one"), picked(b"two")]).in_browser()));
        assert!(files.read(Path::new("a.pdf")).is_err(), "nothing picked yet");
        for bytes in [b"one", b"two"] {
            let id = files.pick(PickRequest::open("dialog"));
            files.take_answer(id).unwrap();
            assert_eq!(files.read(Path::new("a.pdf")).unwrap(), bytes, "the file picked last");
        }
        assert!(!files.exists(Path::new("a.pdf")), "a copy of that name would replace nothing");
    }

    #[test]
    fn the_oldest_files_go_when_too_much_is_kept() {
        let files = PageFiles::new(Arc::new(ScriptedFiles::new().in_browser()));
        let half = MAX_KEPT / 2;
        files.keep(&[("a".into(), vec![0; half]), ("b".into(), vec![0; half]), ("c".into(), vec![0; 1])]);
        let names: Vec<PathBuf> = files.kept().iter().map(|(n, _)| n.clone()).collect();
        assert_eq!(names, [PathBuf::from("b"), PathBuf::from("c")]);
    }
}
