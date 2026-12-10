use crate::git::{BranchInfo, FileChangeKind, GitStatus, RemoteOp};
use egui_phosphor::regular;

/// The inline branch dialog shown under the BRANCHES header, if any.
enum BranchDialog {
    None,
    Create { from: String },
    Rename { old: String },
    Delete { name: String, merged: bool },
}

pub struct GitPanel {
    pub commit_message: String,
    branch_dialog: BranchDialog,
    /// Text field shared by the create and rename dialogs.
    branch_input: String,
    /// "Checkout" checkbox of the create dialog.
    checkout_new_branch: bool,
    /// Give the dialog's text field focus on its first frame.
    focus_branch_input: bool,
    /// Optional message for the next "Stash changes".
    pub stash_message: String,
    /// The PULL REQUESTS section.
    pub pulls: crate::ui::pr_list::PrList,
}

impl GitPanel {
    pub fn new() -> Self {
        Self {
            commit_message: String::new(),
            branch_dialog: BranchDialog::None,
            branch_input: String::new(),
            checkout_new_branch: true,
            focus_branch_input: false,
            stash_message: String::new(),
            pulls: crate::ui::pr_list::PrList::new(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        git: &mut GitStatus,
        github_token: &str,
    ) -> Option<String> {
        // Branch + ahead/behind
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(format!("⎇ {}", git.branch)).strong());
            if git.ahead > 0 || git.behind > 0 {
                ui.label(
                    egui::RichText::new(format!("↑{} ↓{}", git.ahead, git.behind))
                        .color(unicorns_ui::kit::readable(
                            ui,
                            unicorns_ui::Palette::of(ui).warning,
                        ))
                        .small(),
                );
            }
        });
        ui.separator();

        // Commit message + buttons
        ui.label("Commit message:");
        ui.add(
            egui::TextEdit::multiline(&mut self.commit_message)
                .desired_rows(3)
                .desired_width(f32::INFINITY)
                .hint_text("Enter commit message…"),
        );
        ui.horizontal(|ui| {
            let can_commit = git.has_staged_files() && !self.commit_message.trim().is_empty();
            if ui
                .add_enabled(can_commit, egui::Button::new("Commit"))
                .clicked()
            {
                let msg = self.commit_message.trim().to_string();
                match git.commit(&msg) {
                    Ok(()) => {
                        self.commit_message.clear();
                        git.last_error = None;
                    }
                    Err(e) => git.last_error = Some(e),
                }
            }
            // Network operations run on their own thread: the editor stays
            // responsive however long the network or a credential prompt takes.
            git.poll_remote();
            let idle = git.remote_busy().is_none();
            let mut start = None;
            if ui.add_enabled(idle, egui::Button::new("Push")).clicked() {
                start = Some(RemoteOp::Push);
            }
            if ui.add_enabled(idle, egui::Button::new("Pull")).clicked() {
                start = Some(RemoteOp::Pull);
            }
            if ui
                .add_enabled(idle, egui::Button::new("Fetch"))
                .on_hover_text("Fetch origin and update ahead/behind counts")
                .clicked()
            {
                start = Some(RemoteOp::Fetch);
            }
            if let Some(op) = start {
                git.last_error = None;
                git.start_remote(op);
            }
            if let Some(op) = git.remote_busy() {
                ui.spinner();
                ui.label(egui::RichText::new(op.label()).small());
                // Keep polling for the result while nothing else repaints.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
        });

        // Error display
        if let Some(err) = &git.last_error.clone() {
            ui.separator();
            ui.label(
                egui::RichText::new(format!("Error: {err}"))
                    .color(error_text(ui))
                    .small(),
            );
        }

        ui.separator();
        self.show_branches(ui, git);
        ui.separator();
        self.show_stashes(ui, git);
        ui.separator();
        self.pulls.show(ui, git, github_token);
        ui.separator();

        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                // --- STAGED CHANGES ---
                let staged: Vec<String> = git
                    .files
                    .iter()
                    .filter(|f| f.index_status != FileChangeKind::None)
                    .map(|f| f.path.clone())
                    .collect();

                if !staged.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("STAGED CHANGES").strong().small());
                        if ui.small_button("Unstage All").clicked() {
                            git.unstage_all();
                        }
                    });
                    let mut unstage_path: Option<String> = None;
                    for path in &staged {
                        let kind = git
                            .files
                            .iter()
                            .find(|f| &f.path == path)
                            .map(|f| &f.index_status)
                            .cloned()
                            .unwrap_or(FileChangeKind::None);
                        let (icon, color) = file_kind_icon(&kind);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(icon)
                                    .color(unicorns_ui::kit::readable(ui, color))
                                    .monospace()
                                    .small(),
                            );
                            ui.label(egui::RichText::new(path).small());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(
                                            egui::RichText::new("−").color(error_text(ui)),
                                        )
                                        .on_hover_text("Unstage")
                                        .clicked()
                                    {
                                        unstage_path = Some(path.clone());
                                    }
                                },
                            );
                        });
                    }
                    if let Some(p) = unstage_path {
                        git.unstage_file(&p);
                    }
                    ui.add_space(4.0);
                }

                // --- UNSTAGED CHANGES ---
                let unstaged: Vec<String> = git
                    .files
                    .iter()
                    .filter(|f| f.wt_status != FileChangeKind::None)
                    .map(|f| f.path.clone())
                    .collect();

                if !unstaged.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("CHANGES").strong().small());
                        if ui.small_button("Stage All").clicked() {
                            git.stage_all();
                        }
                    });
                    let mut stage_path: Option<String> = None;
                    for path in &unstaged {
                        let kind = git
                            .files
                            .iter()
                            .find(|f| &f.path == path)
                            .map(|f| &f.wt_status)
                            .cloned()
                            .unwrap_or(FileChangeKind::None);
                        let (icon, color) = file_kind_icon(&kind);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(icon)
                                    .color(unicorns_ui::kit::readable(ui, color))
                                    .monospace()
                                    .small(),
                            );
                            ui.label(egui::RichText::new(path).small());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .small_button(egui::RichText::new("+").color(
                                            unicorns_ui::kit::readable(
                                                ui,
                                                unicorns_ui::Palette::of(ui).success,
                                            ),
                                        ))
                                        .on_hover_text("Stage")
                                        .clicked()
                                    {
                                        stage_path = Some(path.clone());
                                    }
                                },
                            );
                        });
                    }
                    if let Some(p) = stage_path {
                        git.stage_file(&p);
                    }
                }

                if staged.is_empty() && unstaged.is_empty() {
                    ui.label(
                        egui::RichText::new("No changes")
                            .color(weak_text(ui))
                            .small(),
                    );
                }
            });

        // Show conflicts section and return any clicked conflict file path
        self.show_conflicts(ui, git)
    }

    fn open_branch_dialog(&mut self, dialog: BranchDialog) {
        self.branch_input = match &dialog {
            BranchDialog::Rename { old } => old.clone(),
            _ => String::new(),
        };
        self.focus_branch_input = true;
        self.branch_dialog = dialog;
    }

    fn show_branches(&mut self, ui: &mut egui::Ui, git: &mut GitStatus) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("BRANCHES").strong().small());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(
                        git.repo_path.is_some(),
                        egui::Button::new(format!("{} New branch", regular::PLUS)).small(),
                    )
                    .on_hover_text("Create a branch from HEAD")
                    .clicked()
                {
                    self.open_branch_dialog(BranchDialog::Create {
                        from: "HEAD".to_string(),
                    });
                }
            });
        });

        self.show_branch_dialog(ui, git);

        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .id_salt("branches")
            .max_height(250.0)
            .show(ui, |ui| {
                // Pending actions collected during UI to execute after loop
                let mut checkout_name: Option<String> = None;
                let mut merge_name: Option<String> = None;
                let mut delete_name: Option<String> = None;
                let mut create_from: Option<String> = None;
                let mut rename_old: Option<String> = None;

                // --- Commit graph section ---
                let graph_entries = git.graph_entries.clone();
                if !graph_entries.is_empty() {
                    egui::CollapsingHeader::new(egui::RichText::new("Graph").small())
                        .default_open(true)
                        .show(ui, |ui| {
                            let row_height = 18.0;
                            let dot_x = 10.0;
                            let line_x = dot_x;

                            for (i, entry) in graph_entries.iter().enumerate() {
                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), row_height),
                                    egui::Sense::click(),
                                );
                                response.context_menu(|ui| {
                                    if ui.button("Create branch here…").clicked() {
                                        create_from = Some(entry.short_hash.clone());
                                        ui.close();
                                    }
                                });

                                if ui.is_rect_visible(rect) {
                                    let painter = ui.painter();

                                    // Dot color
                                    let dot_color = if entry.is_head {
                                        egui::Color32::from_rgb(80, 200, 80)
                                    } else if !entry.branches.is_empty() {
                                        egui::Color32::from_rgb(80, 140, 220)
                                    } else {
                                        egui::Color32::from_gray(130)
                                    };

                                    let dot_center =
                                        egui::pos2(rect.left() + dot_x, rect.center().y);

                                    // Draw vertical line (skip last entry)
                                    if i + 1 < graph_entries.len() {
                                        painter.line_segment(
                                            [
                                                egui::pos2(
                                                    rect.left() + line_x,
                                                    dot_center.y + 4.0,
                                                ),
                                                egui::pos2(rect.left() + line_x, rect.bottom()),
                                            ],
                                            egui::Stroke::new(1.5_f32, weak_text(ui)),
                                        );
                                    }

                                    // Draw dot
                                    painter.circle_filled(dot_center, 4.0, dot_color);
                                    painter.circle_stroke(
                                        dot_center,
                                        4.0,
                                        egui::Stroke::new(
                                            1.0_f32,
                                            unicorns_ui::Palette::of(ui).border,
                                        ),
                                    );

                                    // Text: hash + message + branch tags
                                    let text_x = rect.left() + dot_x * 2.0 + 6.0;
                                    let mut text =
                                        format!("{} {}", entry.short_hash, entry.message);
                                    if !entry.branches.is_empty() {
                                        let tags: Vec<String> = entry
                                            .branches
                                            .iter()
                                            .map(|b| format!("[{}]", b))
                                            .collect();
                                        text = format!("{} {}", text, tags.join(" "));
                                    }
                                    painter.text(
                                        egui::pos2(text_x, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        text,
                                        egui::FontId::monospace(10.0),
                                        unicorns_ui::Palette::of(ui).text,
                                    );
                                }
                            }
                        });
                }

                // Clone branch data upfront to avoid borrow conflicts during mutation
                let local: Vec<BranchInfo> = git
                    .branches
                    .iter()
                    .filter(|b| !b.is_remote)
                    .cloned()
                    .collect();
                let remote: Vec<BranchInfo> = git
                    .branches
                    .iter()
                    .filter(|b| b.is_remote)
                    .cloned()
                    .collect();

                // Local branches
                if !local.is_empty() {
                    egui::CollapsingHeader::new(egui::RichText::new("Local").small())
                        .default_open(true)
                        .show(ui, |ui| {
                            for branch in &local {
                                let icon = if branch.is_current { "●" } else { "○" };
                                let color = unicorns_ui::kit::readable(
                                    ui,
                                    if branch.is_current {
                                        egui::Color32::GREEN
                                    } else {
                                        egui::Color32::from_rgb(80, 140, 220)
                                    },
                                );
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(icon).color(color).small());
                                    let label =
                                        egui::RichText::new(&branch.name).small().color(color);
                                    let response = ui.selectable_label(branch.is_current, label);
                                    if response.clicked() && !branch.is_current {
                                        checkout_name = Some(branch.name.clone());
                                    }
                                    let branch_name = branch.name.clone();
                                    let is_current = branch.is_current;
                                    response.context_menu(|ui| {
                                        if !is_current {
                                            if ui.button("Checkout").clicked() {
                                                checkout_name = Some(branch_name.clone());
                                                ui.close();
                                            }
                                            if ui.button("Merge into current").clicked() {
                                                merge_name = Some(branch_name.clone());
                                                ui.close();
                                            }
                                        }
                                        if ui.button("Create new branch from here…").clicked() {
                                            create_from = Some(branch_name.clone());
                                            ui.close();
                                        }
                                        if ui.button("Rename…").clicked() {
                                            rename_old = Some(branch_name.clone());
                                            ui.close();
                                        }
                                        if !is_current {
                                            ui.separator();
                                            if ui
                                                .button(
                                                    egui::RichText::new("Delete…")
                                                        .color(error_text(ui)),
                                                )
                                                .clicked()
                                            {
                                                delete_name = Some(branch_name.clone());
                                                ui.close();
                                            }
                                        }
                                    });
                                    // Same actions as the context menu, as visible buttons.
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !is_current
                                                && icon_button(ui, regular::TRASH, "Delete…")
                                                    .clicked()
                                            {
                                                delete_name = Some(branch.name.clone());
                                            }
                                            if icon_button(ui, regular::PENCIL_SIMPLE, "Rename…")
                                                .clicked()
                                            {
                                                rename_old = Some(branch.name.clone());
                                            }
                                            if !is_current
                                                && icon_button(
                                                    ui,
                                                    regular::GIT_MERGE,
                                                    "Merge into current",
                                                )
                                                .clicked()
                                            {
                                                merge_name = Some(branch.name.clone());
                                            }
                                            if icon_button(
                                                ui,
                                                regular::GIT_BRANCH,
                                                "Create new branch from here…",
                                            )
                                            .clicked()
                                            {
                                                create_from = Some(branch.name.clone());
                                            }
                                        },
                                    );
                                });
                            }
                        });
                }

                // Remote branches
                if !remote.is_empty() {
                    egui::CollapsingHeader::new(egui::RichText::new("Remote").small())
                        .default_open(false)
                        .show(ui, |ui| {
                            for branch in &remote {
                                let color = weak_text(ui);
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new("○").color(color).small());
                                    let response = ui.label(
                                        egui::RichText::new(&branch.name).small().color(color),
                                    );
                                    response.context_menu(|ui| {
                                        if ui.button("Create new branch from here…").clicked() {
                                            create_from = Some(branch.name.clone());
                                            ui.close();
                                        }
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                regular::GIT_BRANCH,
                                                "Create local branch from here…",
                                            )
                                            .clicked()
                                            {
                                                create_from = Some(branch.name.clone());
                                            }
                                        },
                                    );
                                });
                            }
                        });
                }

                if local.is_empty() && remote.is_empty() {
                    ui.label(
                        egui::RichText::new("No branches")
                            .color(weak_text(ui))
                            .small(),
                    );
                }

                // Execute pending actions
                if let Some(name) = checkout_name {
                    if let Err(e) = git.checkout_branch(&name) {
                        git.last_error = Some(e);
                    }
                }
                if let Some(name) = merge_name {
                    if let Err(e) = git.merge_branch(&name) {
                        git.last_error = Some(e);
                    }
                }
                if let Some(name) = delete_name {
                    match git.is_branch_merged(&name) {
                        Ok(merged) => {
                            self.open_branch_dialog(BranchDialog::Delete { name, merged })
                        }
                        Err(e) => git.last_error = Some(e),
                    }
                }
                if let Some(from) = create_from {
                    self.open_branch_dialog(BranchDialog::Create { from });
                }
                if let Some(old) = rename_old {
                    self.open_branch_dialog(BranchDialog::Rename { old });
                }
            });
    }

    /// Inline create / rename / delete-confirmation row under the header.
    fn show_branch_dialog(&mut self, ui: &mut egui::Ui, git: &mut GitStatus) {
        let error_color = error_text(ui);
        let mut close = false;
        match &self.branch_dialog {
            BranchDialog::None => return,
            BranchDialog::Create { from } | BranchDialog::Rename { old: from } => {
                let is_rename = matches!(self.branch_dialog, BranchDialog::Rename { .. });
                let from = from.clone();
                let name = self.branch_input.trim().to_string();
                // Renaming to the same name is a no-op, not an error worth showing.
                let validation = if is_rename && name == from {
                    Err(None)
                } else {
                    git.validate_branch_name(&name).map_err(Some)
                };
                let title = if is_rename {
                    format!("Rename '{from}' to:")
                } else if from == "HEAD" {
                    "New branch from HEAD:".to_string()
                } else {
                    format!("New branch from '{from}':")
                };
                ui.label(egui::RichText::new(title).small());
                let mut submit = false;
                ui.horizontal(|ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut self.branch_input)
                            .desired_width(140.0)
                            .hint_text("branch-name"),
                    );
                    if std::mem::take(&mut self.focus_branch_input) {
                        response.request_focus();
                    }
                    if response.lost_focus() {
                        if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            submit = true;
                        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            close = true;
                        }
                    }
                    if !is_rename {
                        ui.checkbox(&mut self.checkout_new_branch, "Checkout")
                            .on_hover_text("Switch to the new branch once created");
                    }
                    let label = if is_rename { "Rename" } else { "Create" };
                    if ui
                        .add_enabled(validation.is_ok(), egui::Button::new(label).small())
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.small_button("✕").on_hover_text("Cancel").clicked() {
                        close = true;
                    }
                });
                if let Err(Some(e)) = &validation {
                    if !name.is_empty() {
                        ui.label(egui::RichText::new(e).color(error_color).small());
                    }
                }
                if submit && validation.is_ok() {
                    let result = if is_rename {
                        git.rename_branch(&from, &name)
                    } else {
                        git.create_branch(&name, &from).and_then(|()| {
                            if self.checkout_new_branch {
                                git.checkout_branch(&name)
                            } else {
                                Ok(())
                            }
                        })
                    };
                    git.last_error = result.err();
                    close = true;
                }
            }
            BranchDialog::Delete { name, merged } => {
                let (name, merged) = (name.clone(), *merged);
                ui.label(egui::RichText::new(format!("Delete branch '{name}'?")).small());
                if !merged {
                    ui.label(
                        egui::RichText::new("⚠ Not merged into HEAD: its commits will be lost.")
                            .color(error_color)
                            .small(),
                    );
                }
                ui.horizontal(|ui| {
                    if ui
                        .button(egui::RichText::new("Delete").color(error_color).small())
                        .clicked()
                    {
                        git.last_error = git.delete_branch(&name).err();
                        close = true;
                    }
                    if ui.small_button("Cancel").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        close = true;
                    }
                });
            }
        }
        if close {
            self.branch_dialog = BranchDialog::None;
            self.branch_input.clear();
        }
    }

    fn show_stashes(&mut self, ui: &mut egui::Ui, git: &mut GitStatus) {
        egui::CollapsingHeader::new(
            egui::RichText::new(format!("STASHES ({})", git.stashes.len()))
                .strong()
                .small(),
        )
        .id_salt("stashes")
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.stash_message)
                        .desired_width(140.0)
                        .hint_text("Stash message (optional)"),
                );
                if ui
                    .add_enabled(!git.files.is_empty(), egui::Button::new("Stash changes"))
                    .on_hover_text("Stash staged, unstaged and untracked changes")
                    .clicked()
                {
                    match git.stash_save(&self.stash_message) {
                        Ok(()) => {
                            self.stash_message.clear();
                            git.last_error = None;
                        }
                        Err(e) => git.last_error = Some(e),
                    }
                }
            });

            enum StashAction {
                Apply,
                Pop,
                Drop,
            }
            let mut action: Option<(StashAction, usize)> = None;
            for entry in &git.stashes {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("stash@{{{}}}", entry.index))
                            .monospace()
                            .small()
                            .color(weak_text(ui)),
                    );
                    ui.label(egui::RichText::new(&entry.message).small());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button(egui::RichText::new("Drop").color(error_text(ui)))
                            .on_hover_text("Delete this stash")
                            .clicked()
                        {
                            action = Some((StashAction::Drop, entry.index));
                        }
                        if ui
                            .small_button("Pop")
                            .on_hover_text("Apply and remove")
                            .clicked()
                        {
                            action = Some((StashAction::Pop, entry.index));
                        }
                        if ui
                            .small_button("Apply")
                            .on_hover_text("Apply and keep")
                            .clicked()
                        {
                            action = Some((StashAction::Apply, entry.index));
                        }
                    });
                });
            }
            if git.stashes.is_empty() {
                ui.label(
                    egui::RichText::new("No stashes")
                        .color(weak_text(ui))
                        .small(),
                );
            }
            if let Some((action, index)) = action {
                let result = match action {
                    StashAction::Apply => git.stash_apply(index),
                    StashAction::Pop => git.stash_pop(index),
                    StashAction::Drop => git.stash_drop(index),
                };
                git.last_error = result.err();
            }
        });
    }

    pub fn show_conflicts(&mut self, ui: &mut egui::Ui, git: &mut GitStatus) -> Option<String> {
        // Git's own unmerged state: always current after a reload, and a file
        // that merely contains `<<<<<<<` is not a conflict.
        let conflict_files = conflicted_paths(git);

        if conflict_files.is_empty() {
            return None;
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("CONFLICTS")
                    .strong()
                    .small()
                    .color(error_text(ui)),
            );
        });

        let mut open_path: Option<String> = None;
        for path in &conflict_files {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("!")
                        .color(error_text(ui))
                        .monospace()
                        .small(),
                );
                if ui
                    .selectable_label(false, egui::RichText::new(path).small())
                    .clicked()
                {
                    open_path = Some(path.clone());
                }
            });
        }
        open_path
    }
}

/// Paths git reports as unmerged.
fn conflicted_paths(git: &GitStatus) -> Vec<String> {
    git.files
        .iter()
        .filter(|f| f.conflicted)
        .map(|f| f.path.clone())
        .collect()
}

/// Text in the error color, readable on the panel.
fn error_text(ui: &egui::Ui) -> egui::Color32 {
    unicorns_ui::kit::readable(ui, unicorns_ui::Palette::of(ui).error)
}

/// Secondary text: hashes, remote branches.
fn weak_text(ui: &egui::Ui) -> egui::Color32 {
    unicorns_ui::Palette::of(ui).text_weak
}

/// Small frameless icon button with a tooltip, for per-row actions.
fn icon_button(ui: &mut egui::Ui, icon: &str, tooltip: &str) -> egui::Response {
    ui.add(egui::Button::new(egui::RichText::new(icon).small()).frame(false))
        .on_hover_text(tooltip)
}

fn file_kind_icon(kind: &FileChangeKind) -> (&'static str, egui::Color32) {
    match kind {
        FileChangeKind::Modified => ("M", egui::Color32::YELLOW),
        FileChangeKind::Added => ("A", egui::Color32::GREEN),
        FileChangeKind::Deleted => ("D", egui::Color32::RED),
        FileChangeKind::Renamed => ("R", egui::Color32::from_rgb(100, 150, 255)),
        FileChangeKind::Untracked => ("U", egui::Color32::from_rgb(100, 200, 100)),
        FileChangeKind::None => ("·", egui::Color32::GRAY),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{BranchGraphEntry, FileStatus, StashEntry};
    use crate::test_frame::{RunFrame, ShowCtx};
    use egui::epaint::text::ByteRangeExt as _;

    /// Every painted text section: its text and color.
    fn sections(out: &egui::FullOutput) -> Vec<(String, egui::Color32)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, egui::Color32)>) {
            match shape {
                egui::Shape::Text(t) => {
                    for s in &t.galley.job.sections {
                        let text = t.galley.job.text[s.byte_range.as_usize()].to_string();
                        out.push((text, s.format.color));
                    }
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut found);
        }
        found
    }

    #[test]
    fn the_panels_texts_read_on_the_light_palette() {
        let light = unicorns_ui::Palette::family(egui::Theme::Light);
        let mut git = GitStatus::new();
        git.branch = "main".into();
        git.ahead = 1;
        git.behind = 2;
        git.last_error = Some("boom".into());
        let file = |path: &str, index, wt| FileStatus {
            path: path.into(),
            index_status: index,
            wt_status: wt,
            ..Default::default()
        };
        use FileChangeKind as K;
        git.files = vec![
            file("staged.rs", K::Added, K::None),
            file("changed.rs", K::None, K::Modified),
            file("gone.rs", K::None, K::Deleted),
            file("new.rs", K::None, K::Untracked),
            file("moved.rs", K::Renamed, K::None),
            FileStatus {
                conflicted: true,
                ..file("clash.rs", K::None, K::Modified)
            },
        ];
        git.graph_entries = vec![BranchGraphEntry {
            short_hash: "abc1234".into(),
            message: "graph message".into(),
            branches: vec!["main".into()],
            is_head: true,
        }];
        let branch = |name: &str, is_remote, is_current| BranchInfo {
            name: name.into(),
            is_remote,
            is_current,
        };
        git.branches = vec![branch("main", false, true), branch("topic", false, false)];
        git.stashes = vec![StashEntry {
            index: 0,
            message: "wip".into(),
            oid: git2::Oid::zero(),
        }];
        let mut panel = GitPanel::new();
        let ctx = egui::Context::default();
        unicorns_ui::install_visuals(
            &ctx,
            &unicorns_ui::Palettes::family(),
            egui::ThemePreference::Light,
        );
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 2000.0),
            )),
            ..Default::default()
        };
        let mut out = None;
        for _ in 0..2 {
            out = Some(ctx.run_test(raw.clone(), |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    panel.show(ui, &mut git, "");
                });
            }));
        }
        let painted = sections(&out.unwrap());
        let expected = [
            "\u{2191}1 \u{2193}2",
            "Error: boom",
            "abc1234 graph message [main]",
            "main",
            "topic",
            "A",
            "M",
            "D",
            "U",
            "R",
            "\u{2212}",
            "+",
            "CONFLICTS",
            "!",
        ];
        for text in expected {
            let colors: Vec<_> = painted.iter().filter(|(t, _)| t == text).collect();
            assert!(!colors.is_empty(), "{text:?} painted: {painted:?}");
            for (_, c) in colors {
                let ratio = unicorns_ui::color::contrast(*c, light.panel);
                assert!(
                    ratio >= 4.5,
                    "{text:?}: {c:?} on {:?}: {ratio:.2}",
                    light.panel
                );
            }
        }
    }
}
