//! Git blame of the editor's file, computed off the UI thread for the gutter
//! (Ctrl+Shift+B) and the end of the caret's line.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::CodingUnicorns;
use crate::git::BlameEntry;

/// Wait after the last edit before blaming the new text again.
const EDIT_PAUSE: Duration = Duration::from_millis(600);

/// What a blame was computed for: the file, the editor's text version and
/// the HEAD commit (a commit turns "uncommitted" lines into commits).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct BlameKey {
    path: PathBuf,
    version: i32,
    head: String,
}

#[derive(Default)]
pub(super) struct BlameJobs {
    /// The blame being computed.
    running: Option<(BlameKey, mpsc::Receiver<Vec<BlameEntry>>)>,
    /// The key the editor's blame should match, and since when.
    wanted: Option<(BlameKey, Instant)>,
    /// The key of the editor's current blame.
    done: Option<BlameKey>,
}

impl CodingUnicorns {
    /// Start a blame when the file, its text or HEAD changed, and hand a
    /// finished one to the editor.
    pub(super) fn update_blame(&mut self, ctx: &egui::Context) {
        if let Some((key, rx)) = &self.blame_jobs.running {
            match rx.try_recv() {
                Ok(entries) => {
                    if self.editor.current_path.as_ref() == Some(&key.path) {
                        self.editor.blame_data = entries;
                        self.editor.blame_path = Some(key.path.clone());
                        self.editor.blame_version = key.version;
                    }
                    self.blame_jobs.done = Some(key.clone());
                    self.blame_jobs.running = None;
                }
                Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(EDIT_PAUSE),
                Err(mpsc::TryRecvError::Disconnected) => self.blame_jobs.running = None,
            }
        }

        let wanted = self.editor.show_blame || self.config.editor.inline_blame;
        let Some(path) = self
            .editor
            .current_path
            .clone()
            .filter(|_| wanted && !self.editor.large_file)
        else {
            self.blame_jobs.wanted = None;
            return;
        };
        let key = BlameKey {
            path,
            version: self.editor.content_version,
            head: self
                .git_status
                .graph_entries
                .iter()
                .find(|e| e.is_head)
                .map(|e| e.short_hash.clone())
                .unwrap_or_default(),
        };
        // The editor's blame was reset (file reloaded): blame again.
        if self.editor.blame_path.is_none() {
            self.blame_jobs.done = None;
        }
        if self.blame_jobs.done.as_ref() == Some(&key)
            || self.blame_jobs.running.as_ref().map(|(k, _)| k) == Some(&key)
        {
            return;
        }
        let since = match &self.blame_jobs.wanted {
            Some((k, t)) if *k == key => *t,
            _ => {
                let now = Instant::now();
                self.blame_jobs.wanted = Some((key.clone(), now));
                now
            }
        };
        // Another file is blamed at once; an edited one once typing pauses.
        let edited = self
            .blame_jobs
            .done
            .as_ref()
            .is_some_and(|d| d.path == key.path);
        let wait = if edited { EDIT_PAUSE } else { Duration::ZERO };
        if since.elapsed() < wait {
            ctx.request_repaint_after(wait - since.elapsed());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let path = key.path.clone();
        let text = self.editor.buffer.to_string();
        std::thread::spawn(move || {
            let _ = tx.send(crate::git::blame_text(&path, &text));
        });
        self.blame_jobs.running = Some((key, rx));
        ctx.request_repaint_after(Duration::from_millis(50));
    }
}
