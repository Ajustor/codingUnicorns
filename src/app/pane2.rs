//! The split view's right pane: its own editor and tab bar, guarded like the
//! main pane so its unsaved changes are never dropped silently.
//!
//! The right pane keeps one document: switching its tab away from a modified
//! file is refused until it is saved (the main pane parks documents instead).
//! Closing a modified tab or the whole split asks first, quitting saves it
//! with "Save All & Quit", and a save never overwrites a change made to the
//! file since the pane loaded it (from the main pane or outside the app).

use std::path::PathBuf;

use super::file_watch::{disk_matches, FileStamp};
use super::CodingUnicorns;
use crate::tabs::TabManager;

/// What the right pane's bulk close did.
#[derive(Debug, Default, PartialEq)]
struct BulkClosed {
    /// The file the pane shows next, when the one it showed was closed.
    next: Option<PathBuf>,
    /// Tabs kept open for their unsaved changes.
    kept: usize,
}

/// Apply the bulk close requested from `tm2`'s tab menu (Close Others / to
/// the Right / Saved / All), if any: the tabs it covers are closed but the
/// unsaved one, as in the main pane; the tab the menu was opened on takes
/// over when the shown one closed.
fn take_bulk_close(tm2: &mut TabManager) -> Option<BulkClosed> {
    let (scope, anchor) = tm2.bulk_close.take()?;
    let active_before = tm2.active_tab;
    let mut done = BulkClosed::default();
    for id in tm2.ids_in_scope(scope, Some(anchor)) {
        if tm2.tabs.iter().any(|t| t.id == id && t.is_modified) {
            done.kept += 1;
        } else {
            tm2.close(id);
        }
    }
    if tm2.active_tab != active_before {
        if tm2.tabs.iter().any(|t| t.id == anchor) {
            tm2.active_tab = Some(anchor);
        }
        done.next = tm2
            .active_tab
            .and_then(|a| tm2.tabs.iter().find(|t| t.id == a))
            .map(|t| t.path.clone());
    }
    Some(done)
}

/// What closing the right pane's unsaved file was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane2Close {
    /// Its tab (by id in `tab_manager2`).
    Tab(usize),
    /// The whole split view.
    Split,
}

impl CodingUnicorns {
    /// The right pane has unsaved changes.
    pub fn pane2_modified(&self) -> bool {
        self.editor2.as_ref().is_some_and(|e| e.is_modified)
    }

    /// Remember the on-disk state of the file the right pane just loaded or saved.
    pub(super) fn record_pane2_stamp(&mut self) {
        self.pane2_stamp = self
            .editor2
            .as_ref()
            .and_then(|e| e.current_path.as_deref())
            .and_then(FileStamp::of);
    }

    /// True when the right pane's file changed on disk since the pane loaded or
    /// saved it, to something else than what it shows.
    fn pane2_changed_on_disk(&self) -> bool {
        let Some(e2) = &self.editor2 else {
            return false;
        };
        let Some(path) = &e2.current_path else {
            return false;
        };
        let now = FileStamp::of(path);
        now.is_some() && now != self.pane2_stamp && !disk_matches(path, &e2.buffer.to_string())
    }

    /// Ctrl+S in the right pane: false (the save is swallowed) when it would
    /// overwrite a newer version of the file.
    pub(super) fn pane2_save_allowed(&mut self) -> bool {
        if !self.pane2_changed_on_disk() {
            return true;
        }
        self.toast(
            "The file changed since the right pane opened it (saved from the left pane?): \
             reopen it there before saving",
        );
        false
    }

    /// Save the right pane's file (quit's "Save All", the close dialog). False
    /// when it changed on disk meanwhile or can't be written.
    pub fn save_pane2(&mut self) -> bool {
        if !self.pane2_modified() {
            return true;
        }
        if !self.pane2_save_allowed() {
            return false;
        }
        let Some(e2) = self.editor2.as_mut() else {
            return true;
        };
        if let Err(e) = e2.save() {
            self.toast(format!("Could not save the right pane: {e}"));
            return false;
        }
        self.record_pane2_stamp();
        true
    }

    /// Open `path` in the right pane, unless that would drop its unsaved changes.
    pub fn open_file_in_pane2(&mut self, path: PathBuf) {
        let shown = self.editor2.as_ref().and_then(|e| e.current_path.clone());
        if shown.as_ref() == Some(&path) {
            if let Some(tm2) = self.tab_manager2.as_mut() {
                tm2.open(path, String::new());
            }
            return;
        }
        if self.pane2_modified() {
            self.toast("Save the right pane's file before opening another one there");
            return;
        }
        if let Ok((content, lossy)) = crate::editor::text_format::read_text_file(&path) {
            if let Some(ref mut tm2) = self.tab_manager2 {
                tm2.open(path.clone(), content.clone());
            }
            if let Some(ref mut e2) = self.editor2 {
                e2.set_content(content, Some(path));
                e2.decoded_lossy = lossy;
            }
            self.record_pane2_stamp();
        }
    }

    /// The bulk close asked from the right pane's tab menu: its tabs closed
    /// and the next one shown (no tab left: the split closes on the next
    /// frame).
    pub(super) fn pane2_bulk_close(&mut self) {
        let Some(done) = self.tab_manager2.as_mut().and_then(take_bulk_close) else {
            return;
        };
        if let Some(path) = done.next {
            self.open_file_in_pane2(path);
        }
        if done.kept > 0 {
            let s = if done.kept == 1 { "" } else { "s" };
            self.toast(format!(
                "{} tab{s} with unsaved changes kept open",
                done.kept
            ));
        }
    }

    /// Per frame: keep the right pane's tab flag, close requests and file in
    /// step, and show the close dialog.
    pub(super) fn tick_pane2(&mut self, ctx: &egui::Context) {
        let Some(e2) = self.editor2.as_ref() else {
            self.pane2_close_pending = None;
            return;
        };
        let modified = e2.is_modified;
        if let Some(tm2) = self.tab_manager2.as_mut() {
            if let Some(id) = tm2.active_tab {
                if let Some(tab) = tm2.tabs.iter_mut().find(|t| t.id == id) {
                    tab.is_modified = modified;
                }
            }
            if self.pane2_close_pending.is_none() {
                self.pane2_close_pending = tm2.close_request.take().map(Pane2Close::Tab);
            }
        }
        // Saved since (by this pane, or by the main one with the same file):
        // adopt the new stamp, reloading only when the text differs.
        if !modified {
            let path = e2.current_path.clone();
            let changed = path
                .as_deref()
                .is_some_and(|p| FileStamp::of(p).is_some_and(|s| Some(s) != self.pane2_stamp));
            if changed {
                if self.pane2_changed_on_disk() {
                    self.reload_pane2();
                }
                self.record_pane2_stamp();
            }
        }
        self.show_pane2_close_dialog(ctx);
    }

    /// Re-read the right pane's (unmodified) file, keeping its cursor.
    fn reload_pane2(&mut self) {
        let Some(e2) = self.editor2.as_mut() else {
            return;
        };
        let Some(path) = e2.current_path.clone() else {
            return;
        };
        if let Ok((content, lossy)) = crate::editor::text_format::read_text_file(&path) {
            let (row, col) = e2.cursor.position();
            e2.set_content(content, Some(path));
            e2.decoded_lossy = lossy;
            let row = row.min(e2.buffer.num_lines().saturating_sub(1));
            let col = col.min(e2.buffer.line_len(row));
            e2.cursor.set_position(row, col);
        }
    }

    /// Close tab `id` of the right pane and show the next one (or close the
    /// split when it was the last).
    fn close_pane2_tab(&mut self, id: usize) {
        if let Some(e2) = self.editor2.as_mut() {
            e2.is_modified = false; // discarded or saved by now
        }
        let next = self.tab_manager2.as_mut().and_then(|tm2| {
            tm2.close(id);
            tm2.active_tab
                .and_then(|a| tm2.tabs.iter().find(|t| t.id == a))
                .map(|t| t.path.clone())
        });
        if let Some(path) = next {
            self.open_file_in_pane2(path);
        }
        // No tab left: the layout closes the split on the next frame.
    }

    fn show_pane2_close_dialog(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pane2_close_pending else {
            return;
        };
        let name = self
            .editor2
            .as_ref()
            .and_then(|e| e.current_path.as_ref())
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut choice = None;
        let mut cancel = false;
        let dialog = unicorns_ui::Dialog::new("pane2-close", "Close tab")
            .icon(egui_phosphor::regular::WARNING)
            .subtitle(&name)
            .show(ctx, |ui| {
                ui.label(format!("\"{name}\" has unsaved changes in the right pane."));
                unicorns_ui::dialog::buttons(ui, |ui| {
                    if unicorns_ui::kit::primary_button(ui, "Save & Close", true).clicked() {
                        choice = Some(true);
                    }
                    if unicorns_ui::kit::danger_button(ui, "Discard & Close", true).clicked() {
                        choice = Some(false);
                    }
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if cancel || (choice.is_none() && dialog.dismissed) {
            self.pane2_close_pending = None;
        }
        let Some(save) = choice else {
            return;
        };
        self.pane2_close_pending = None;
        if save && !self.save_pane2() {
            return;
        }
        match pending {
            Pane2Close::Tab(id) => self.close_pane2_tab(id),
            Pane2Close::Split => {
                if let Some(e2) = self.editor2.as_mut() {
                    e2.is_modified = false;
                }
                self.toggle_split();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::CloseScope;

    fn pane(paths: &[&str]) -> (TabManager, Vec<usize>) {
        let mut tm = TabManager::new();
        let ids = paths
            .iter()
            .map(|p| tm.open(PathBuf::from(p), String::new()))
            .collect();
        (tm, ids)
    }

    fn paths(tm: &TabManager) -> Vec<String> {
        tm.tabs
            .iter()
            .map(|t| t.path.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn without_a_request_nothing_closes() {
        let (mut tm, _) = pane(&["a.rs", "b.rs"]);
        assert_eq!(take_bulk_close(&mut tm), None);
        assert_eq!(paths(&tm), ["a.rs", "b.rs"]);
    }

    #[test]
    fn close_others_keeps_the_anchor_and_shows_it() {
        let (mut tm, ids) = pane(&["a.rs", "b.rs", "c.rs"]);
        assert_eq!(tm.active_tab, Some(ids[2]));
        tm.bulk_close = Some((CloseScope::Others, ids[0]));
        let done = take_bulk_close(&mut tm).unwrap();
        assert_eq!(paths(&tm), ["a.rs"]);
        assert_eq!(tm.active_tab, Some(ids[0]));
        assert_eq!(done.next, Some(PathBuf::from("a.rs")));
        assert_eq!(done.kept, 0);
        assert!(tm.bulk_close.is_none(), "the request is consumed");
    }

    #[test]
    fn the_unsaved_tab_is_kept_and_counted() {
        let (mut tm, ids) = pane(&["a.rs", "b.rs", "c.rs"]);
        tm.tabs[2].is_modified = true; // the shown one
        tm.bulk_close = Some((CloseScope::All, ids[0]));
        let done = take_bulk_close(&mut tm).unwrap();
        assert_eq!(paths(&tm), ["c.rs"]);
        assert_eq!(tm.active_tab, Some(ids[2]));
        assert_eq!(done.next, None, "the shown file stays");
        assert_eq!(done.kept, 1);
    }

    #[test]
    fn close_to_the_right_and_saved() {
        let (mut tm, ids) = pane(&["a.rs", "b.rs", "c.rs"]);
        tm.active_tab = Some(ids[0]);
        tm.bulk_close = Some((CloseScope::ToTheRight, ids[1]));
        let done = take_bulk_close(&mut tm).unwrap();
        assert_eq!(paths(&tm), ["a.rs", "b.rs"]);
        assert_eq!(done, BulkClosed::default(), "the shown tab is still open");

        tm.bulk_close = Some((CloseScope::All, ids[1]));
        let done = take_bulk_close(&mut tm).unwrap();
        assert!(tm.tabs.is_empty());
        assert_eq!(done.next, None, "no tab left: the split closes");
    }
}
