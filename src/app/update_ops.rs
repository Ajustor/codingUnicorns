use super::CodingUnicorns;
use crate::updater::{UpdateEvent, UpdateState, Updater};

/// Minimum width of the update dialog.
const UPDATE_DIALOG_WIDTH: f32 = 440.0;

impl CodingUnicorns {
    /// Poll the background updater and show the update dialog when relevant.
    pub(crate) fn update_updater(&mut self, ctx: &egui::Context) {
        if let Some(ev) = self.updater.poll() {
            match ev {
                UpdateEvent::UpToDate => self.toast(format!(
                    "Coding Unicorns {} is up to date",
                    Updater::current_version()
                )),
                UpdateEvent::Available(v) => self.toast(format!("Update available: v{v}")),
                UpdateEvent::Ready => {}
                UpdateEvent::Error(e) => self.toast(format!("Update failed: {e}")),
            }
        }

        if self.updater.dismissed {
            return;
        }
        let info = match &self.updater.state {
            UpdateState::Available(i) | UpdateState::Downloading(i) | UpdateState::Ready(i) => {
                i.clone()
            }
            _ => return,
        };

        let mut install = false;
        let mut later = false;
        let mut skip = false;
        let mut restart = false;
        // Escape or a click beside it only hides it: no choice is made for
        // the user (Later would also install on quit). Nothing has the focus
        // either: an Enter typed at startup must not install.
        let subtitle = format!(
            "Coding Unicorns v{} · you have v{}",
            info.version,
            Updater::current_version()
        );
        let dialog = unicorns_ui::Dialog::new("update_dialog", "Update available")
            .icon(egui_phosphor::regular::ARROW_CIRCLE_UP)
            .subtitle(&subtitle)
            // It announces rather than asks: browsingUnicorns' update look.
            .banner()
            .width(UPDATE_DIALOG_WIDTH)
            .show(ctx, |ui| {
                if !info.notes.trim().is_empty() {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical()
                        .max_height(180.0)
                        .max_width(420.0)
                        .show(ui, |ui| {
                            egui_commonmark::CommonMarkViewer::new().show(
                                ui,
                                &mut self.md_cache,
                                &info.notes,
                            );
                        });
                }
                ui.hyperlink_to("Download page", &info.page_url);
                unicorns_ui::dialog::buttons(ui, |ui| match &self.updater.state {
                    UpdateState::Available(_) => {
                        install = unicorns_ui::kit::primary_button(ui, "Install", true).clicked();
                        later = ui.button("Later").clicked();
                        skip = ui.button("Skip this version").clicked();
                    }
                    UpdateState::Downloading(_) => {
                        ui.spinner();
                        ui.label("Downloading…");
                    }
                    UpdateState::Ready(_) => {
                        ui.label("Update ready: it installs when you quit.");
                        restart =
                            unicorns_ui::kit::primary_button(ui, "Restart now", true).clicked();
                        later = ui.button("Later").clicked();
                    }
                    _ => {}
                });
            });
        if dialog.dismissed {
            self.updater.dismissed = true;
        }

        if install {
            self.updater.install(ctx);
        }
        if later {
            self.updater.schedule_on_quit();
            self.updater.dismissed = true;
        }
        if skip {
            self.config.skipped_update_version = Some(info.version.to_string());
            self.config.save();
            self.updater.dismissed = true;
        }
        if restart {
            // Goes through the normal close path, so the unsaved-files prompt still applies.
            // The relaunch / installer run happens in `on_exit`.
            self.updater.schedule_restart();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
