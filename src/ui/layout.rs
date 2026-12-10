use crate::app::file_ops::is_image_file;
use crate::app::CodingUnicorns;
use crate::terminal::Terminal;
use crate::ui::run_panel::RunPanelAction;
use crate::ui::statusbar::LspStatus;
use egui::{Align, CentralPanel, Color32, Layout, Panel, RichText, Stroke};

#[derive(Debug, Clone, PartialEq, Default)]
pub enum SidebarTab {
    #[default]
    Explorer,
    Search,
    Git,
    Extensions,
    Run,
    Outline,
    Debug,
    /// Sidebar panel of an extension module (its `[[panels]]` id).
    Module(String),
}

/// A pane's tabs on the panel color, `trailing` (the split button) after
/// them. Returns the file to open, as [`crate::tabs::TabManager::show`].
fn pane_tabs(
    ui: &mut egui::Ui,
    tabs: &mut crate::tabs::TabManager,
    pane: usize,
    p: &unicorns_ui::Palette,
    trailing: impl FnOnce(&mut egui::Ui),
) -> Option<std::path::PathBuf> {
    egui::Frame::new()
        .fill(p.panel)
        .inner_margin(egui::Margin {
            left: 4,
            right: 4,
            top: 4,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            tabs.show(ui, egui::Id::unique("editor_tabs").with(pane), p, trailing)
        })
        .inner
}

/// An icon button after a pane's tabs. True when clicked.
fn pane_button(ui: &mut egui::Ui, icon: &str, tooltip: &str) -> bool {
    unicorns_ui::kit::icon_button(ui, RichText::new(icon).size(15.0), tooltip).clicked()
}

/// Activity bar button: hover/active background, active border, icon.
fn activity_button(
    ui: &mut egui::Ui,
    icon: &str,
    tooltip: &str,
    is_active: bool,
    p: &unicorns_ui::Palette,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(48.0, 48.0), egui::Sense::click());
    let response = response.on_hover_text(tooltip);
    let painter = ui.painter();
    // The controls' hover: the rows' (`hover`) hardly shows on the side fill
    // of the light theme.
    if response.hovered() {
        painter.rect_filled(rect, 0.0, p.control_hover);
    }
    if is_active {
        painter.line_segment(
            [rect.left_top(), rect.left_bottom()],
            Stroke::new(2.0_f32, p.accent),
        );
    }
    let icon_color = if is_active || response.hovered() {
        p.text
    } else {
        p.text_weak
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(22.0),
        icon_color,
    );
    response
}

pub fn render(app: &mut CodingUnicorns, ui: &mut egui::Ui) {
    let ctx = &ui.ctx().clone();
    let (palette, spacing) = crate::ui::theme::apply_theme(ctx, &app.config);
    app.palette = palette;
    app.spacing = spacing;
    // Panels record where they are drawn below; hidden ones stay `None`.
    app.tour.anchors = Default::default();

    // ── Auto-save (2-second inactivity), only when enabled in the settings ───
    if app.editor.content_version != app.last_edit_version_seen {
        app.last_edit_version_seen = app.editor.content_version;
        app.last_edit_instant = Some(std::time::Instant::now());
    }
    if !app.config.editor.auto_save {
        // Edits made while it is off don't start a countdown for when it's on.
        app.last_edit_instant = None;
    }
    if let Some(t) = app.last_edit_instant {
        if t.elapsed().as_secs() >= 2 {
            if app.editor.is_modified {
                app.save_editor_guarded(false);
            }
            app.last_edit_instant = None;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    // ── File tree refresh on window focus ────────────────────────────────────
    {
        let focused_now = ctx.input(|i| i.focused);
        static LAST_FOCUSED: std::sync::atomic::AtomicBool =
            std::sync::atomic::AtomicBool::new(false);
        let was_focused = LAST_FOCUSED.swap(focused_now, std::sync::atomic::Ordering::Relaxed);
        if focused_now && !was_focused {
            // Window just gained focus — reload file tree to pick up external changes.
            app.file_tree.reload_children();
        }
    }

    // ── Ctrl+Tab / Ctrl+Shift+Tab — cycle tabs ────────────────────────────────
    if ctx.input(|i| i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::Tab)) {
        app.cycle_tab_next();
    }
    if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::Tab)) {
        app.cycle_tab_prev();
    }

    // Drain pending folder/file picked by dialog threads
    if let Some(rx) = app.folder_pending.take() {
        match rx.try_recv() {
            Ok(path) => app.open_folder(path),
            Err(std::sync::mpsc::TryRecvError::Empty) => app.folder_pending = Some(rx),
            Err(_) => {}
        }
    }
    if let Some(rx) = app.file_pending.take() {
        match rx.try_recv() {
            Ok(path) => app.open_file(path),
            Err(std::sync::mpsc::TryRecvError::Empty) => app.file_pending = Some(rx),
            Err(_) => {}
        }
    }
    if std::mem::take(&mut app.editor.save_as_requested) {
        app.request_save_as();
    }
    if let Some(e) = app.editor.save_error.take() {
        app.toast(format!("Could not save: {e}"));
    }
    if let Some(rx) = app.save_as_pending.take() {
        match rx.try_recv() {
            Ok(path) => app.finish_save_as(path),
            Err(std::sync::mpsc::TryRecvError::Empty) => app.save_as_pending = Some(rx),
            Err(_) => {} // dialog cancelled
        }
    }

    // Unsaved edits of a closed tab are discarded with it.
    app.prune_parked_docs();

    // Sync editor modified state → active tab. Only a file tab: while a
    // settings, module or pull request tab is shown, the editor still holds
    // the last file, whose changes must not mark that tab modified.
    if let Some(active_id) = app.tab_manager.active_tab {
        if let Some(tab) = app
            .tab_manager
            .tabs
            .iter_mut()
            .find(|t| t.id == active_id && t.is_file())
        {
            tab.is_modified = app.editor.is_modified;
        }
    }

    // Update window title to show modified indicator (● prefix)
    {
        let filename = app
            .editor
            .current_path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Coding Unicorns".to_string());
        let title = if app.editor.is_modified {
            format!("● {} — Coding Unicorns", filename)
        } else {
            format!("{} — Coding Unicorns", filename)
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
    }

    crate::ui::title_bar::show(app, ui);

    let status = Panel::bottom("status_bar")
        .exact_size(22.0)
        .frame(
            egui::Frame::new()
                .fill(app.palette.ui.night_deep)
                .inner_margin(egui::Margin::symmetric(8, 2)),
        )
        .show(ui, |ui| {
            let lsp_status = {
                let ext = app
                    .editor
                    .current_path
                    .as_deref()
                    .and_then(crate::language::language_key)
                    .unwrap_or_default();
                match app.lsp.get(&ext) {
                    None => LspStatus::Inactive,
                    Some(c) if !c.is_connected => match c.waiting_for() {
                        Some(addr) => LspStatus::Waiting(addr.to_string()),
                        None => LspStatus::Connecting,
                    },
                    Some(c) if c.is_busy() => LspStatus::Loading,
                    Some(_) => LspStatus::Ready,
                }
            };
            let counts = app.problems_panel.counts();
            let problems = (lsp_status != LspStatus::Inactive
                || counts.errors + counts.warnings > 0)
                .then_some((counts.errors, counts.warnings));
            if app.status_bar.show(
                ui,
                &app.editor,
                &app.git_status,
                lsp_status,
                problems,
                app.palette,
            ) {
                app.problems_panel.open = !app.problems_panel.open;
            }
        });
    app.tour.anchors.status_bar = Some(status.response.rect);

    if app.show_terminal {
        let panel_response = Panel::bottom("terminal_panel")
            .resizable(true)
            .min_size(80.0)
            .default_size(app.terminal_height)
            .frame(
                egui::Frame::new()
                    .fill(app.palette.bg)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

                // Tab bar — one tab per terminal instance
                let tab_bg = app.palette.ui.panel;
                let tab_height = 35.0;
                let (tab_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), tab_height),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(tab_rect, 0.0, tab_bg);

                let mut tab_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(tab_rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );

                tab_ui.add_space(8.0);

                // Panel icon + label
                tab_ui.label(
                    egui::RichText::new(format!("{} TERMINAL", egui_phosphor::regular::TERMINAL))
                        .size(11.0)
                        .color(app.palette.text_muted),
                );

                tab_ui.add_space(6.0);
                tab_ui.separator();
                tab_ui.add_space(4.0);

                // One clickable tab per terminal
                let mut close_idx: Option<usize> = None;
                for i in 0..app.terminals.len() {
                    let is_active = i == app.active_terminal;
                    let shell = app.terminals[i].shell_name.clone();
                    let tab_color = if is_active {
                        app.palette.text
                    } else {
                        app.palette.text_muted
                    };
                    let active_bar = app.palette.accent;

                    // Draw tab background if active
                    let tab_label_response = tab_ui.add(
                        egui::Button::new(
                            egui::RichText::new(format!(
                                "{} {}",
                                egui_phosphor::regular::TERMINAL,
                                shell
                            ))
                            .size(11.0)
                            .color(tab_color),
                        )
                        .frame(false)
                        .selected(is_active),
                    );
                    if tab_label_response.clicked() {
                        app.active_terminal = i;
                    }
                    // Draw active top-border indicator
                    if is_active {
                        let r = tab_label_response.rect;
                        tab_ui.painter().line_segment(
                            [r.left_top(), r.right_top()],
                            egui::Stroke::new(2.0_f32, active_bar),
                        );
                    }

                    // Close button (only show if >1 terminal)
                    if app.terminals.len() > 1
                        && tab_ui
                            .add(
                                egui::Button::new(egui::RichText::new("×").size(12.0)).frame(false),
                            )
                            .clicked()
                    {
                        close_idx = Some(i);
                    }
                    tab_ui.add_space(4.0);
                }

                // Remove closed terminal after the loop
                if let Some(idx) = close_idx {
                    app.terminals.remove(idx);
                    if app.active_terminal >= app.terminals.len() {
                        app.active_terminal = app.terminals.len().saturating_sub(1);
                    }
                }

                // New terminal (+) button
                if tab_ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(egui_phosphor::regular::PLUS).size(14.0),
                        )
                        .frame(false),
                    )
                    .on_hover_text("New terminal")
                    .clicked()
                {
                    app.terminals.push(Terminal::new(
                        &app.config.shell,
                        app.workspace_path.as_deref(),
                    ));
                    app.active_terminal = app.terminals.len() - 1;
                }

                // Right-aligned close-panel button
                let available = tab_ui.available_width();
                tab_ui.add_space((available - 30.0).max(0.0));
                if tab_ui
                    .add(egui::Button::new(egui::RichText::new("×").size(16.0)).frame(false))
                    .on_hover_text("Close terminal panel")
                    .clicked()
                {
                    app.show_terminal = false;
                }

                // Drain EVERY terminal's PTY each frame (not just the visible one) so none
                // stalls waiting on an unanswered query like ESC[6n — fixes 2nd+ terminals.
                for term in app.terminals.iter_mut() {
                    term.update();
                }
                // Terminal content
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                if let Some(term) = app.terminals.get_mut(app.active_terminal) {
                    // PTY output wakes the UI by itself (`terminal::set_output_waker`),
                    // so it's drained promptly without redrawing every frame.
                    term.show_content(ui, &app.palette.ui);
                }
            });
        app.tour.anchors.terminal = Some(panel_response.response.rect);

        // Persist the panel height so it survives hide/show cycles and app restarts.
        let new_height = panel_response.response.rect.height();
        if (new_height - app.terminal_height).abs() > 0.5 {
            app.terminal_height = new_height;
            app.config.terminal_height = new_height;
            app.config.save();
        }
    }

    // Activity bar (always visible, far left)
    {
        let p = app.palette.ui;

        let activity = Panel::left("activity_bar")
            .exact_size(48.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(p.side)
                    .inner_margin(egui::Margin::ZERO),
            )
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

                struct ActivityItem {
                    icon: &'static str,
                    tooltip: &'static str,
                    tab: SidebarTab,
                }

                let items = [
                    ActivityItem {
                        icon: egui_phosphor::regular::FILES,
                        tooltip: "Explorer",
                        tab: SidebarTab::Explorer,
                    },
                    ActivityItem {
                        icon: egui_phosphor::regular::MAGNIFYING_GLASS,
                        tooltip: "Search",
                        tab: SidebarTab::Search,
                    },
                    ActivityItem {
                        icon: egui_phosphor::regular::GIT_BRANCH,
                        tooltip: "Git",
                        tab: SidebarTab::Git,
                    },
                    ActivityItem {
                        icon: egui_phosphor::regular::PUZZLE_PIECE,
                        tooltip: "Extensions",
                        tab: SidebarTab::Extensions,
                    },
                    ActivityItem {
                        icon: egui_phosphor::regular::PLAY,
                        tooltip: "Run",
                        tab: SidebarTab::Run,
                    },
                    ActivityItem {
                        icon: egui_phosphor::regular::LIST,
                        tooltip: "Outline",
                        tab: SidebarTab::Outline,
                    },
                    ActivityItem {
                        icon: egui_phosphor::regular::BUG,
                        tooltip: "Debug",
                        tab: SidebarTab::Debug,
                    },
                ];

                // Built-in views, then the sidebar panels of extension modules.
                let module_items: Vec<(String, &'static str, String, SidebarTab)> = app
                    .plugin_manager
                    .ui_panels()
                    .into_iter()
                    .filter(|p| p.location == crate::extension::manifest::PanelLocation::Sidebar)
                    .map(|p| {
                        let icon = p.icon.as_deref().unwrap_or("puzzle");
                        let icon = crate::extension::ui_host::icon_glyph(icon).to_string();
                        (icon, "", p.title, SidebarTab::Module(p.id))
                    })
                    .collect();
                let all_items = items
                    .iter()
                    .map(|i| (i.icon.to_string(), i.tooltip, String::new(), i.tab.clone()))
                    .chain(module_items);
                for (icon, tooltip, title, tab) in all_items {
                    let is_active = app.show_sidebar && app.sidebar_tab == tab;
                    let tooltip = if tooltip.is_empty() {
                        title.as_str()
                    } else {
                        tooltip
                    };
                    let response = activity_button(ui, &icon, tooltip, is_active, &p);
                    if response.clicked() {
                        if is_active {
                            app.show_sidebar = false;
                        } else {
                            app.show_sidebar = true;
                            app.sidebar_tab = tab;
                        }
                    }
                }

                // Databases: opens storingUnicorns, a separate app.
                let databases = activity_button(
                    ui,
                    egui_phosphor::regular::DATABASE,
                    "Databases (storingUnicorns)",
                    false,
                    &p,
                );
                if databases.clicked() {
                    app.open_databases();
                }

                // Bottom-aligned settings gear
                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let response =
                        activity_button(ui, egui_phosphor::regular::GEAR, "Settings", false, &p);
                    if response.clicked() {
                        app.tab_manager.open_settings();
                        app.settings_panel.open = true;
                    }
                });
            });
        app.tour.anchors.activity_bar = Some(activity.response.rect);
    }

    if app.show_sidebar {
        let sidebar = Panel::left("sidebar")
            .frame(egui::Frame::side_top_panel(&ctx.global_style()).fill(app.palette.ui.side))
            .resizable(true)
            .min_size(150.0)
            .default_size(app.sidebar_width)
            .show(ui, |ui| {
                let section_title = match &app.sidebar_tab {
                    SidebarTab::Explorer => "EXPLORER".to_string(),
                    SidebarTab::Search => "SEARCH".to_string(),
                    SidebarTab::Git => "GIT".to_string(),
                    SidebarTab::Extensions => "EXTENSIONS".to_string(),
                    SidebarTab::Run => "RUN".to_string(),
                    SidebarTab::Outline => "OUTLINE".to_string(),
                    SidebarTab::Debug => "DEBUG".to_string(),
                    SidebarTab::Module(id) => app
                        .plugin_manager
                        .ui_panels()
                        .into_iter()
                        .find(|p| &p.id == id)
                        .map(|p| p.title.to_uppercase())
                        .unwrap_or_default(),
                };
                let mut toggle_gitignored = false;
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(section_title)
                            .size(11.0)
                            .color(Color32::from_gray(150))
                            .strong(),
                    );
                    if app.sidebar_tab == SidebarTab::Explorer {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let shown = app.config.editor.show_gitignored;
                            let (icon, tip) = if shown {
                                (egui_phosphor::regular::EYE, "Hide gitignored files")
                            } else {
                                (
                                    egui_phosphor::regular::EYE_SLASH,
                                    "Show gitignored files (dimmed)",
                                )
                            };
                            let resp = ui
                                .add(egui::Button::new(icon).frame(false).selected(shown))
                                .on_hover_text(tip);
                            toggle_gitignored = resp.clicked();
                        });
                    }
                });
                if toggle_gitignored {
                    app.toggle_gitignored();
                }
                ui.add_space(2.0);

                match app.sidebar_tab.clone() {
                    SidebarTab::Module(id) => {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, true])
                            .id_salt(("module-panel", id.as_str()))
                            .show(ui, |ui| {
                                app.ext_ui.show(ui, &id, &app.plugin_manager, app.palette);
                            });
                    }
                    SidebarTab::Explorer => {
                        app.file_tree.sync_git_marks(&app.git_status.files);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                if let Some(path) = app.file_tree.show(ui) {
                                    if app.active_pane == 1 && app.editor2.is_some() {
                                        app.open_file_in_pane2(path);
                                    } else {
                                        app.open_file(path);
                                    }
                                }
                            });
                        // Handle context menu actions from the file tree
                        if let Some(action) = app.file_tree.context_action.take() {
                            use crate::filetree::FileTreeAction;
                            match action {
                                FileTreeAction::OpenFile(path) => app.open_file(path),
                                FileTreeAction::Delete(path) => {
                                    app.pending_delete = vec![path];
                                }
                                FileTreeAction::DeleteMany(paths) => {
                                    app.pending_delete = paths;
                                }
                                FileTreeAction::CopyPaths(paths) => {
                                    let text: Vec<String> = paths
                                        .iter()
                                        .map(|p| p.to_string_lossy().into_owned())
                                        .collect();
                                    ctx.copy_text(text.join("\n"));
                                }
                                FileTreeAction::DuplicateMany(files, dir) => {
                                    let mut copies = 0;
                                    for src in &files {
                                        // Into the folder pasted in, or beside itself.
                                        let Some(dir) = dir.as_deref().or_else(|| src.parent())
                                        else {
                                            continue;
                                        };
                                        let dest = crate::filetree::copy_destination(src, dir);
                                        match std::fs::copy(src, &dest) {
                                            Ok(_) => copies += 1,
                                            Err(e) => app.toast(format!(
                                                "Could not copy {}: {e}",
                                                src.display()
                                            )),
                                        }
                                    }
                                    app.file_tree.reload_children();
                                    if copies > 0 {
                                        app.toast(format!("{copies} files duplicated"));
                                    }
                                }
                                FileTreeAction::Rename(old_path, new_name) => {
                                    app.rename_path(&old_path, &new_name);
                                    app.file_tree.reload_children();
                                    if app.pending_new_file.as_ref() == Some(&old_path) {
                                        app.pending_new_file = None;
                                        // Under its new name, or its old one if
                                        // the rename was refused (the name taken).
                                        app.open_file(if old_path.exists() {
                                            old_path
                                        } else {
                                            old_path.with_file_name(&new_name)
                                        });
                                    }
                                }
                                FileTreeAction::NewFile(parent) => {
                                    // Created under a free name, typed over inline;
                                    // opened once the name is in.
                                    let new_path = find_free_path(&parent, "untitled", false);
                                    let _ = std::fs::write(&new_path, "");
                                    app.file_tree.reload_children();
                                    app.file_tree.expand_to(&parent);
                                    let name = new_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    app.file_tree.rename_state = Some((new_path.clone(), name));
                                    app.pending_new_file = Some(new_path);
                                }
                                FileTreeAction::NewFolder(parent) => {
                                    let new_path = find_free_path(&parent, "new_folder", true);
                                    let _ = std::fs::create_dir(&new_path);
                                    app.file_tree.reload_children();
                                    app.file_tree.expand_to(&parent);
                                    let name = new_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_default();
                                    app.file_tree.rename_state = Some((new_path, name));
                                }
                                FileTreeAction::CopyPath(path) => {
                                    ctx.copy_text(path.to_string_lossy().to_string());
                                }
                                FileTreeAction::Duplicate(src, dir) => {
                                    let dest = crate::filetree::copy_destination(&src, &dir);
                                    match std::fs::copy(&src, &dest) {
                                        Ok(_) => {
                                            app.file_tree.reload_children();
                                            app.file_tree.selected = Some(dest.clone());
                                            // Show the copy, not the file it came from.
                                            if app.active_pane == 1 && app.editor2.is_some() {
                                                app.open_file_in_pane2(dest);
                                            } else {
                                                app.open_file(dest);
                                            }
                                        }
                                        Err(e) => {
                                            app.toast(format!("Could not copy the file: {e}"))
                                        }
                                    }
                                }
                                FileTreeAction::RevealInExplorer(path) => {
                                    if let Err(e) = crate::filetree::reveal(&path) {
                                        app.toast(format!("Could not open the file manager: {e}"));
                                    }
                                }
                            }
                        }
                        // The name of a new file left as it was (Escape): open it.
                        if app.file_tree.rename_state.is_none() {
                            if let Some(path) = app.pending_new_file.take() {
                                app.open_file(path);
                            }
                        }
                    }
                    SidebarTab::Search => {
                        if let Some((path, line)) =
                            app.workspace_search.show(ui, app.workspace_path.as_ref())
                        {
                            app.push_nav_and_goto(path, line);
                        }
                    }
                    SidebarTab::Git => {
                        let merge_file =
                            app.git_panel
                                .show(ui, &mut app.git_status, &app.config.github_token);
                        if let Some((repo, pull)) = app.git_panel.pulls.open_request.take() {
                            app.open_pull_request(repo, pull);
                        }
                        if let Some(file_path) = merge_file {
                            // Status paths are relative to the repository root.
                            if let Some(root) = app.git_status.workdir() {
                                let full_path = root.join(&file_path);
                                app.merge_view = crate::ui::merge_panel::MergeView::open(full_path);
                            }
                        }
                    }
                    SidebarTab::Extensions => {
                        app.extensions_panel.show(
                            ui,
                            &mut app.extension_registry,
                            &app.config.extensions.registry_url,
                        );
                    }
                    SidebarTab::Run => {
                        let is_running = app.runner.is_running;
                        let action: RunPanelAction = app.run_panel.show(
                            ui,
                            &mut app.runner,
                            app.workspace_path.as_ref(),
                            app.editor.current_path.as_ref(),
                            is_running,
                        );
                        if action.run_clicked {
                            app.run_active_config();
                        }
                        if action.stop_clicked {
                            app.runner.is_running = false;
                            if let Some(term) = app.terminals.get_mut(app.active_terminal) {
                                term.send_input("\x03");
                            }
                        }
                    }
                    SidebarTab::Debug => {
                        let action = app.debugger_panel.show(
                            ui,
                            &mut app.dap,
                            app.workspace_path.as_deref(),
                        );
                        if action.start_or_continue {
                            if app.dap.is_paused() {
                                if let Some(tid) = app.dap.paused_thread_id() {
                                    if let Some(sess) = app.dap.active_mut() {
                                        sess.continue_execution(tid);
                                    }
                                }
                            } else if app.dap.can_start() {
                                app.start_debug_session();
                            }
                        }
                        if action.stop {
                            app.dap.stop_session();
                        }
                        if action.step_over {
                            if let Some(tid) = app.dap.paused_thread_id() {
                                if let Some(sess) = app.dap.active_mut() {
                                    sess.next_step(tid);
                                }
                            }
                        }
                        if action.step_in {
                            if let Some(tid) = app.dap.paused_thread_id() {
                                if let Some(sess) = app.dap.active_mut() {
                                    sess.step_in(tid);
                                }
                            }
                        }
                        if action.step_out {
                            if let Some(tid) = app.dap.paused_thread_id() {
                                if let Some(sess) = app.dap.active_mut() {
                                    sess.step_out(tid);
                                }
                            }
                        }
                        if action.pause {
                            if let Some(sess) = app.dap.active_mut() {
                                sess.pause(1);
                            }
                        }
                        if let Some((path, line)) = action.navigate_to {
                            app.push_nav_and_goto(path, line);
                        }
                    }
                    SidebarTab::Outline => {
                        let current_path = app.editor.current_path.clone();
                        let symbols = app.outline_symbols.clone();
                        if symbols.is_empty() {
                            ui.label(
                                egui::RichText::new("No symbols found").color(egui::Color32::GRAY),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    let mut nav_to: Option<(std::path::PathBuf, usize)> = None;
                                    for sym in &symbols {
                                        let icon = match sym.kind.as_str() {
                                            "Function" | "Method" => "ƒ",
                                            "Class" | "Struct" => "◻",
                                            "Enum" => "⊞",
                                            "Variable" | "Constant" => "≡",
                                            "Interface" => "Ι",
                                            _ => "•",
                                        };
                                        let label = format!("{} {} ({})", icon, sym.name, sym.kind);
                                        if ui.selectable_label(false, label).clicked() {
                                            if let Some(ref path) = current_path {
                                                nav_to = Some((path.clone(), sym.line as usize));
                                            }
                                        }
                                    }
                                    if let Some((path, line)) = nav_to {
                                        app.push_nav_and_goto(path, line);
                                    }
                                });
                        }
                    }
                }
            });
        app.tour.anchors.sidebar = Some(sidebar.response.rect);
    }

    // Problems panel (bottom, Ctrl+Shift+M)
    if app.problems_panel.open {
        let target = Panel::bottom("problems_panel")
            .resizable(true)
            .min_size(80.0)
            .default_size(180.0)
            .show(ui, |ui| {
                app.problems_panel
                    .show(ui, app.workspace_path.as_deref(), app.palette)
            })
            .inner;
        if let Some((path, line, col)) = target {
            app.goto_location(path, line, col);
        }
    }

    // References panel (bottom)
    if app.show_references {
        Panel::bottom("references_panel")
            .resizable(true)
            .min_size(80.0)
            .default_size(150.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("REFERENCES ({})", app.references_result.len()))
                            .size(11.0)
                            .color(Color32::from_gray(150))
                            .strong(),
                    );
                    if ui.button("✕").clicked() {
                        app.show_references = false;
                    }
                });
                ui.separator();
                let refs = app.references_result.clone();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut nav_to: Option<(std::path::PathBuf, usize)> = None;
                    for (path, line, preview) in &refs {
                        let filename = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default();
                        let label = format!("{}:{} {}", filename, line + 1, preview);
                        if ui.selectable_label(false, label).clicked() {
                            nav_to = Some((path.clone(), *line as usize));
                        }
                    }
                    if let Some((path, line)) = nav_to {
                        app.push_nav_and_goto(path, line);
                    }
                });
            });
    }

    if app.show_claude {
        egui::Panel::right("claude_panel")
            .resizable(true)
            .default_size(360.0)
            .min_size(260.0)
            .show(ui, |ui| {
                let pending = app.claude_pending.as_ref();
                let account = app.claude_account.as_deref();
                let action = app
                    .claude_panel
                    .show(ui, &app.claude_session, pending, account);
                match action {
                    claude::panel::ClaudeAction::Send(text) => {
                        if text.starts_with('/') {
                            app.handle_claude_slash(text);
                        } else {
                            app.start_claude_turn(text);
                        }
                    }
                    claude::panel::ClaudeAction::NewConversation => {
                        app.claude_session.reset();
                        app.claude_pending = None;
                        app.claude_turn = None;
                    }
                    claude::panel::ClaudeAction::Cancel => {
                        if let Some(turn) = &mut app.claude_turn {
                            turn.cancel();
                        }
                        app.claude_turn = None;
                        app.claude_session.running = false;
                        app.claude_pending = None;
                    }
                    claude::panel::ClaudeAction::Permission(decision) => {
                        if let Some(req) = app.claude_pending.take() {
                            let _ = req.reply.send(decision);
                        }
                    }
                    claude::panel::ClaudeAction::OpenInteractive => {
                        // Launch the real interactive `claude` in a terminal tab so
                        // its built-in commands work, rooted at the workspace.
                        let cwd = app.workspace_path.clone();
                        let term = crate::terminal::Terminal::new_command(
                            &app.config.claude_binary,
                            cwd.as_deref(),
                        );
                        app.terminals.push(term);
                        app.active_terminal = app.terminals.len() - 1;
                        app.show_terminal = true;
                    }
                    claude::panel::ClaudeAction::None => {}
                }
            });
    }

    // Markdown preview: rendered view on the right, source stays in the editor
    // (a source | preview split). Only for the current file when it's Markdown.
    let md_preview = app.show_md_preview
        && app
            .editor
            .current_path
            .as_ref()
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| {
                matches!(
                    e.to_lowercase().as_str(),
                    "md" | "markdown" | "mdown" | "mkd"
                )
            })
            .unwrap_or(false);
    if md_preview {
        Panel::right("md_preview")
            .resizable(true)
            .default_size(440.0)
            .min_size(240.0)
            .show(ui, |ui| {
                let md = app.editor.buffer.to_string();
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui_commonmark::CommonMarkViewer::new().show(ui, &mut app.md_cache, &md);
                    });
            });
    }

    // Use a zero-margin frame so there's no gap/padding around the editor area
    let central = CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(app.palette.bg)
                .inner_margin(egui::Margin::ZERO),
        )
        .show(ui, |ui| {
            // Remove default item spacing to avoid gaps between tab bar and editor
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

            // ── Merge tool takes over the editor area ───────────────────────
            if let Some(ref mut merge_view) = app.merge_view {
                let action = merge_view.show(ui);
                match action {
                    crate::ui::merge_panel::MergeAction::SaveAndResolve => {
                        if let Err(e) = merge_view.save() {
                            // Keep the view open: nothing was written, nothing staged.
                            let msg =
                                format!("Could not save {}: {e}", merge_view.file_path.display());
                            app.toast(msg);
                            return;
                        }
                        let path = merge_view.file_path.clone();
                        // Stage the resolved file (index paths are relative to
                        // the repository root, with `/` separators).
                        if let Some(rel_path) = app
                            .git_status
                            .workdir()
                            .and_then(|root| path.strip_prefix(&root).ok().map(|p| p.to_path_buf()))
                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                        {
                            app.git_status.stage_file(&rel_path);
                        }
                        app.merge_view = None;
                    }
                    crate::ui::merge_panel::MergeAction::Cancel => {
                        app.merge_view = None;
                    }
                    crate::ui::merge_panel::MergeAction::None => {}
                }
                return; // Don't render normal editor when merge tool is active
            }

            let is_split = app.editor2.is_some();

            if is_split {
                // ── Split mode: left pane (full) + right pane (simplified) ──
                let available = ui.available_rect_before_wrap();
                let split_ratio = app.split_ratio;
                let left_width = (available.width() * split_ratio - 1.0).max(MIN_PANE_W);
                let right_width = (available.width() - left_width - 2.0).max(MIN_PANE_W);

                // Left pane rect
                let left_rect = egui::Rect::from_min_size(
                    available.min,
                    egui::vec2(left_width, available.height()),
                );
                // Separator rect (1px)
                let sep_rect = egui::Rect::from_min_size(
                    egui::pos2(available.min.x + left_width, available.min.y),
                    egui::vec2(2.0, available.height()),
                );
                // Right pane rect
                let right_rect = egui::Rect::from_min_size(
                    egui::pos2(available.min.x + left_width + 2.0, available.min.y),
                    egui::vec2(right_width, available.height()),
                );

                // Draw separator
                ui.painter()
                    .rect_filled(sep_rect, 0.0, app.palette.ui.border);

                // Active pane highlight border
                let active_pane = app.active_pane;
                let accent_color = app.palette.accent;
                if active_pane == 0 {
                    ui.painter().rect_stroke(
                        left_rect,
                        0.0,
                        egui::Stroke::new(1.0_f32, accent_color),
                        egui::StrokeKind::Inside,
                    );
                } else {
                    ui.painter().rect_stroke(
                        right_rect,
                        0.0,
                        egui::Stroke::new(1.0_f32, accent_color),
                        egui::StrokeKind::Inside,
                    );
                }

                // ── Left pane ──────────────────────────────────────────────
                let mut left_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                left_ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

                // Click to focus left pane
                let left_sense = left_ui.interact(
                    left_rect,
                    left_ui.scope_id().with("left_focus"),
                    egui::Sense::click(),
                );
                if left_sense.clicked() {
                    app.active_pane = 0;
                }

                if !app.tab_manager.tabs.is_empty() {
                    let p = app.palette.ui;
                    if let Some(path) = pane_tabs(&mut left_ui, &mut app.tab_manager, 0, &p, |_| {})
                    {
                        app.active_pane = 0;
                        app.open_file(path);
                    } else if app.tab_manager.tabs.is_empty() && app.editor.current_path.is_some() {
                        app.load_active_tab();
                    }
                    app.settings_panel.open = app.tab_manager.tabs.iter().any(|t| t.is_settings);
                }

                let active_is_settings = app
                    .tab_manager
                    .active_tab
                    .and_then(|id| app.tab_manager.tabs.iter().find(|t| t.id == id))
                    .map(|t| t.is_settings)
                    .unwrap_or(false);

                if let Some(number) = app.tab_manager.active_pr() {
                    show_pr_tab(app, &mut left_ui, number);
                } else if let Some(page) = app.tab_manager.active_page().map(str::to_string) {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(28, 12))
                        .show(&mut left_ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("module-page", page.as_str()))
                                .show(ui, |ui| {
                                    app.ext_ui.show(ui, &page, &app.plugin_manager, app.palette);
                                });
                        });
                } else if active_is_settings {
                    // Horizontal breathing room on the settings content.
                    let settings_changed = egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(28, 0))
                        .show(&mut left_ui, |ui| {
                            app.settings_panel.show_inline(ui, &mut app.config)
                        })
                        .inner;
                    if settings_changed {
                        app.config.save();
                        if app.file_tree.show_gitignored != app.config.editor.show_gitignored {
                            app.file_tree.show_gitignored = app.config.editor.show_gitignored;
                            app.file_tree.reload_children();
                        }
                    }
                } else if csv_table_on(app) {
                    show_csv_table(app, &mut left_ui);
                } else if app.tab_manager.active_is_document()
                    || app.editor.current_path.is_some()
                    || app.editor.buffer.rope_len() > 0
                {
                    // Breadcrumbs
                    let breadcrumb_path = app.editor.current_path.clone();
                    let breadcrumb_workspace = app.workspace_path.clone();
                    let breadcrumb_symbols = app.outline_symbols.clone();
                    let breadcrumb_line = app.editor.cursor.position().0 as u32;
                    crate::ui::breadcrumbs::render(
                        &mut left_ui,
                        app.palette,
                        breadcrumb_path.as_deref(),
                        breadcrumb_workspace.as_deref(),
                        &breadcrumb_symbols,
                        breadcrumb_line,
                    );
                    app.editor.workspace_path = app.workspace_path.clone();
                    let lsp_hover = app.lsp_hover_result.take();
                    let bp_lines: std::collections::HashSet<usize> = app
                        .editor
                        .current_path
                        .as_ref()
                        .map(|p| {
                            app.dap
                                .breakpoint_lines_for(p)
                                .iter()
                                .map(|l| l.saturating_sub(1))
                                .collect()
                        })
                        .unwrap_or_default();
                    app.editor.show(
                        &mut left_ui,
                        &app.config,
                        &app.plugin_manager,
                        lsp_hover,
                        &bp_lines,
                        app.palette,
                        app.spacing,
                    );
                } else if let Some(ws) = welcome_screen(&mut left_ui, &app.config.recent_workspaces)
                {
                    app.open_recent_workspace(ws);
                }

                // ── Right pane ─────────────────────────────────────────────
                let mut right_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                right_ui.spacing_mut().item_spacing = egui::Vec2::ZERO;

                // Click to focus right pane
                let right_sense = right_ui.interact(
                    right_rect,
                    right_ui.scope_id().with("right_focus"),
                    egui::Sense::click(),
                );
                if right_sense.clicked() {
                    app.active_pane = 1;
                }

                // Tab bar for right pane
                let mut open_path_pane2: Option<std::path::PathBuf> = None;
                let mut close_split = false;
                if let Some(ref mut tm2) = app.tab_manager2 {
                    if !tm2.tabs.is_empty() {
                        let p = app.palette.ui;
                        let close_tip = crate::keybinds::platform_label("Close split (Ctrl+\\)");
                        if let Some(path) = pane_tabs(&mut right_ui, tm2, 1, &p, |ui| {
                            close_split =
                                pane_button(ui, egui_phosphor::regular::X_SQUARE, &close_tip);
                        }) {
                            app.active_pane = 1;
                            open_path_pane2 = Some(path);
                        }
                    }
                }
                if close_split {
                    app.toggle_split();
                }
                // Load file into right editor if tab was clicked
                if let Some(path) = open_path_pane2 {
                    app.open_file_in_pane2(path);
                }
                // Close split if right pane has no tabs
                let pane2_empty = app
                    .tab_manager2
                    .as_ref()
                    .map(|tm| tm.tabs.is_empty())
                    .unwrap_or(true);
                if pane2_empty {
                    app.editor2 = None;
                    app.tab_manager2 = None;
                    app.active_pane = 0;
                } else {
                    // Render right editor
                    if let Some(ref mut e2) = app.editor2 {
                        let bp_lines: std::collections::HashSet<usize> = e2
                            .current_path
                            .as_ref()
                            .map(|p| {
                                app.dap
                                    .breakpoint_lines_for(p)
                                    .iter()
                                    .map(|l| l.saturating_sub(1)) // 1-based → 0-based
                                    .collect()
                            })
                            .unwrap_or_default();
                        e2.show(
                            &mut right_ui,
                            &app.config,
                            &app.plugin_manager,
                            None,
                            &bp_lines,
                            app.palette,
                            app.spacing,
                        );
                    }
                }
                // The bar between the panes: dragged, it resizes them; double
                // clicked, it splits in half. Registered after the panes so it
                // wins the pointer over their edges.
                let bar = ui.interact(
                    sep_rect.expand2(egui::vec2(3.0, 0.0)),
                    ui.scope_id().with("split_bar"),
                    egui::Sense::click_and_drag(),
                );
                if bar.hovered() || bar.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    ui.painter().rect_filled(sep_rect, 0.0, app.palette.accent);
                }
                if bar.double_clicked() {
                    app.split_ratio = 0.5;
                } else if bar.dragged() {
                    app.split_ratio =
                        dragged_split_ratio(app.split_ratio, bar.drag_delta().x, available.width());
                }
                // The active pane is the one being typed in: clicks land on the
                // editors, so the panes' own click sensors rarely see them.
                if app.editor2.as_ref().is_some_and(|e| e.has_focus) {
                    app.active_pane = 1;
                } else if app.editor.has_focus {
                    app.active_pane = 0;
                }
            } else {
                // ── Single pane (existing behavior) ────────────────────────
                if !app.tab_manager.tabs.is_empty() {
                    let p = app.palette.ui;
                    let split_tip = crate::keybinds::platform_label("Split editor (Ctrl+\\)");
                    let mut split = false;
                    if let Some(path) = pane_tabs(ui, &mut app.tab_manager, 0, &p, |ui| {
                        split = pane_button(
                            ui,
                            egui_phosphor::regular::SQUARE_SPLIT_HORIZONTAL,
                            &split_tip,
                        );
                    }) {
                        app.open_file(path);
                    } else if app.tab_manager.tabs.is_empty() && app.editor.current_path.is_some() {
                        // Last tab was closed via × — clear the editor so the welcome screen appears.
                        app.load_active_tab();
                    }
                    if split {
                        app.toggle_split();
                    }
                    // Keep settings_panel.open in sync with whether a settings tab exists
                    app.settings_panel.open = app.tab_manager.tabs.iter().any(|t| t.is_settings);
                }

                let active_is_settings = app
                    .tab_manager
                    .active_tab
                    .and_then(|id| app.tab_manager.tabs.iter().find(|t| t.id == id))
                    .map(|t| t.is_settings)
                    .unwrap_or(false);

                if let Some(number) = app.tab_manager.active_pr() {
                    show_pr_tab(app, ui, number);
                } else if let Some(page) = app.tab_manager.active_page().map(str::to_string) {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(28, 12))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt(("module-page", page.as_str()))
                                .show(ui, |ui| {
                                    app.ext_ui.show(ui, &page, &app.plugin_manager, app.palette);
                                });
                        });
                } else if active_is_settings {
                    let settings_changed = egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(28, 0))
                        .show(ui, |ui| app.settings_panel.show_inline(ui, &mut app.config))
                        .inner;
                    if settings_changed {
                        app.config.save();
                        if app.file_tree.show_gitignored != app.config.editor.show_gitignored {
                            app.file_tree.show_gitignored = app.config.editor.show_gitignored;
                            app.file_tree.reload_children();
                        }
                    }
                } else if app
                    .editor
                    .current_path
                    .as_ref()
                    .map(|p| is_image_file(p))
                    .unwrap_or(false)
                {
                    // ── Image viewer ─────────────────────────────────────────────
                    // Create the egui texture from raw pixel data on the first frame.
                    if app.image_texture.is_none() {
                        if let Some(ref img_data) = app.pending_image {
                            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                                [img_data.width as usize, img_data.height as usize],
                                &img_data.pixels,
                            );
                            let texture = ui.ctx().load_texture(
                                "image_preview",
                                color_image,
                                // Crisp pixels when zoomed in, smooth when shrunk.
                                egui::TextureOptions {
                                    magnification: egui::TextureFilter::Nearest,
                                    ..egui::TextureOptions::LINEAR
                                },
                            );
                            let size = egui::vec2(img_data.width as f32, img_data.height as f32);
                            app.image_texture = Some((texture, size));
                        }
                    }

                    if let (Some((texture, _)), Some(data)) =
                        (&app.image_texture, &app.pending_image)
                    {
                        crate::ui::image_viewer::show(
                            ui,
                            &mut app.image_view,
                            texture,
                            data,
                            app.palette,
                        );
                    } else {
                        // Image failed to load — show a placeholder.
                        ui.centered_and_justified(|ui| {
                            ui.label(
                                egui::RichText::new("Unable to load image")
                                    .color(egui::Color32::GRAY),
                            );
                        });
                    }
                } else if csv_table_on(app) {
                    show_csv_table(app, ui);
                } else if app.tab_manager.active_is_document()
                    || app.editor.current_path.is_some()
                    || app.editor.buffer.rope_len() > 0
                {
                    // An empty untitled buffer (Ctrl+N) has neither a path nor
                    // text, but is still edited here rather than the welcome screen.
                    // ── Breadcrumbs bar ───────────────────────────────────────────
                    let breadcrumb_path = app.editor.current_path.clone();
                    let breadcrumb_workspace = app.workspace_path.clone();
                    let breadcrumb_symbols = app.outline_symbols.clone();
                    let breadcrumb_line = app.editor.cursor.position().0 as u32;
                    crate::ui::breadcrumbs::render(
                        ui,
                        app.palette,
                        breadcrumb_path.as_deref(),
                        breadcrumb_workspace.as_deref(),
                        &breadcrumb_symbols,
                        breadcrumb_line,
                    );

                    app.editor.workspace_path = app.workspace_path.clone();
                    let lsp_hover = app.lsp_hover_result.take();
                    // Compute breakpoint lines for the current file (1-based from DAP, 0-based for gutter).
                    let bp_lines: std::collections::HashSet<usize> = app
                        .editor
                        .current_path
                        .as_ref()
                        .map(|p| {
                            app.dap
                                .breakpoint_lines_for(p)
                                .iter()
                                .map(|l| l.saturating_sub(1)) // convert 1-based → 0-based
                                .collect()
                        })
                        .unwrap_or_default();
                    app.editor.show(
                        ui,
                        &app.config,
                        &app.plugin_manager,
                        lsp_hover,
                        &bp_lines,
                        app.palette,
                        app.spacing,
                    );
                } else if let Some(ws) = welcome_screen(ui, &app.config.recent_workspaces) {
                    app.open_recent_workspace(ws);
                }
            }
        });
    app.tour.anchors.editor = Some(central.response.rect);

    if app.storing_install_prompt {
        if let Some(open) = crate::ui::widgets::action_dialog(
            ctx,
            app.palette,
            "storing_install_modal",
            "storingUnicorns is not installed",
            "Databases are managed with storingUnicorns, the Unicorns' database client \
             (PostgreSQL, MySQL, SQLite, SQL Server). Open its download page?",
            "Open download page",
        ) {
            if open {
                ctx.open_url(egui::OpenUrl::new_tab(crate::storing::INSTALL_PAGE));
            }
            app.storing_install_prompt = false;
        }
    }

    if !app.pending_delete.is_empty() {
        let message = delete_question(&app.pending_delete);
        match crate::ui::widgets::confirm_dialog(ctx, app.palette, "Confirm delete", &message) {
            Some(true) => {
                let paths = std::mem::take(&mut app.pending_delete);
                let mut failed = 0;
                for path in deletion_roots(&paths) {
                    let done = if path.is_dir() {
                        std::fs::remove_dir_all(path)
                    } else {
                        std::fs::remove_file(path)
                    };
                    failed += usize::from(done.is_err());
                }
                if failed > 0 {
                    app.toast(format!("{failed} items could not be deleted"));
                }
                app.file_tree.marked.clear();
                app.file_tree.reload_children();
            }
            Some(false) => app.pending_delete.clear(),
            None => {}
        }
    }

    // Toast on explicit Ctrl+S save (handled inside the editor, signalled via a flag).
    {
        let mut saved = false;
        if app.editor.just_saved {
            app.editor.just_saved = false;
            saved = true;
        }
        if let Some(e2) = app.editor2.as_mut() {
            if e2.just_saved {
                e2.just_saved = false;
                saved = true;
            }
        }
        if saved {
            app.toast("Saved");
        }
    }

    if crate::ui::widgets::render_toasts(ctx, app.palette, app.spacing, &mut app.toasts) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    // Without the system's frame, the window is resized from its edges
    // (Windows, Linux; a no-op on macOS, maximized or full screen).
    unicorns_ui::window::resize_edges(ctx);
}

/// Draw the tab of pull request `number` and apply what it asks for.
fn show_pr_tab(app: &mut CodingUnicorns, ui: &mut egui::Ui, number: u64) {
    let Some(view) = app.pr_views.get_mut(&number) else {
        ui.label("This pull request is not loaded any more: open it again from the Git panel.");
        return;
    };
    if let Some(action) = view.show(
        ui,
        app.palette,
        Some(&app.plugin_manager),
        &mut app.md_cache,
    ) {
        app.apply_pr_action(number, action);
    }
}

/// Welcome screen; lists existing recent workspaces as links and returns the
/// one the user clicked, if any.
fn welcome_screen(ui: &mut egui::Ui, recent: &[String]) -> Option<std::path::PathBuf> {
    let mut picked = None;
    ui.vertical_centered(|ui| {
        ui.add_space(80.0);
        ui.label(
            egui::RichText::new("🦄 Coding Unicorns")
                .size(32.0)
                .color(egui::Color32::from_rgb(180, 130, 255))
                .strong(),
        );
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new("A lightweight IDE")
                .size(16.0)
                .color(egui::Color32::GRAY),
        );
        ui.add_space(40.0);
        ui.label(
            egui::RichText::new(crate::keybinds::platform_label("Ctrl+P  — Command Palette"))
                .color(egui::Color32::GRAY),
        );
        ui.label(
            egui::RichText::new(crate::keybinds::platform_label("Ctrl+B  — Toggle Sidebar"))
                .color(egui::Color32::GRAY),
        );
        ui.label(
            egui::RichText::new(crate::keybinds::platform_label("Ctrl+`  — Toggle Terminal"))
                .color(egui::Color32::GRAY),
        );
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new("File → Open Folder to get started")
                .color(egui::Color32::from_rgb(150, 200, 150)),
        );
        let existing: Vec<&String> = recent
            .iter()
            .filter(|p| std::path::Path::new(p).is_dir())
            .collect();
        if !existing.is_empty() {
            ui.add_space(24.0);
            ui.label(egui::RichText::new("Recent").color(egui::Color32::GRAY));
            for ws in existing {
                if ui.link(ws.as_str()).clicked() {
                    picked = Some(std::path::PathBuf::from(ws));
                }
            }
        }
    });
    picked
}

/// Find a free path like `parent/base`, `parent/base1`, `parent/base2`, …
/// The question asked before deleting `paths`.
fn delete_question(paths: &[std::path::PathBuf]) -> String {
    match paths {
        [path] => {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let kind = if path.is_dir() { "folder" } else { "file" };
            format!("Delete {kind} \"{name}\"? This cannot be undone.")
        }
        many => {
            const SHOWN: usize = 5;
            let mut names: Vec<String> = many
                .iter()
                .take(SHOWN)
                .map(|p| {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
                    format!("• {}", name.unwrap_or_default())
                })
                .collect();
            if many.len() > SHOWN {
                names.push(format!("+{} more", many.len() - SHOWN));
            }
            format!(
                "Delete these {} items? This cannot be undone.\n\n{}",
                many.len(),
                names.join("\n")
            )
        }
    }
}

/// The entries of `paths` not inside another one of them: deleting a folder
/// deletes what it holds.
fn deletion_roots(paths: &[std::path::PathBuf]) -> Vec<&std::path::PathBuf> {
    paths
        .iter()
        .filter(|p| !paths.iter().any(|q| q != *p && p.starts_with(q)))
        .collect()
}

/// Whether the current file is shown as a table rather than as text: the
/// preview is on and it is a CSV / TSV file.
fn csv_table_on(app: &CodingUnicorns) -> bool {
    app.show_md_preview && crate::ui::csv_view::is_csv(app.editor.current_path.as_deref())
}

/// The current CSV file as an editable table, in place of its text. Its
/// changes go into the editor's text (so they are saved, undone and redone
/// as typed ones are), and the keys the hidden editor would take, save, undo
/// and redo, are handled here.
fn show_csv_table(app: &mut CodingUnicorns, ui: &mut egui::Ui) {
    use crate::ui::csv_view::CsvAction;
    let Some(path) = app.editor.current_path.clone() else {
        return;
    };
    let free = ui.memory(|m| m.focused().is_none());
    let (save, undo, redo) = ui.input_mut(|i| {
        let cmd = egui::Modifiers::COMMAND;
        let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
        (
            i.consume_key(cmd, egui::Key::S),
            free && i.consume_key(cmd, egui::Key::Z),
            free && (i.consume_key(cmd_shift, egui::Key::Z) || i.consume_key(cmd, egui::Key::Y)),
        )
    });
    if save {
        match app.editor.save() {
            Ok(()) => app.editor.just_saved = true,
            Err(e) => app.editor.save_error = Some(e.to_string()),
        }
    }
    if undo {
        app.editor.undo();
    }
    if redo {
        app.editor.redo();
    }
    let buffer = &app.editor.buffer;
    app.csv_view
        .update(&path, app.editor.content_version, buffer.rope_len(), || {
            buffer.to_string()
        });
    for action in app.csv_view.show(ui, &app.palette) {
        match action {
            CsvAction::Jump(pos) => {
                app.editor.cursor.clear_selection();
                app.editor.cursor.set_position(pos.line, pos.col);
                app.editor.scroll_to_cursor = true;
            }
            CsvAction::Edit(e) => {
                app.editor.apply_text_edits(vec![(
                    e.start.line as u32,
                    e.start.col as u32,
                    e.end.line as u32,
                    e.end.col as u32,
                    e.text,
                )]);
            }
        }
    }
}

fn find_free_path(parent: &std::path::Path, base: &str, _is_dir: bool) -> std::path::PathBuf {
    let candidate = parent.join(base);
    if !candidate.exists() {
        return candidate;
    }
    for i in 1..=999 {
        let name = format!("{}{}", base, i);
        let c = parent.join(&name);
        if !c.exists() {
            return c;
        }
    }
    parent.join(base) // fallback
}

/// The narrowest a pane of the split view gets.
const MIN_PANE_W: f32 = 80.0;

/// The split view's ratio once its bar is dragged by `dx` across a width of
/// `width`: both panes stay at least [`MIN_PANE_W`] wide.
fn dragged_split_ratio(ratio: f32, dx: f32, width: f32) -> f32 {
    if width < 2.0 * MIN_PANE_W {
        return 0.5;
    }
    let min = MIN_PANE_W / width;
    (ratio + dx / width).clamp(min, 1.0 - min)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_folder_and_what_it_holds_are_deleted_once() {
        use std::path::PathBuf;
        let paths: Vec<PathBuf> = ["w/src", "w/src/lib.rs", "w/readme.md", "w/srcx"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let roots: Vec<&PathBuf> = super::deletion_roots(&paths);
        assert_eq!(roots, [&paths[0], &paths[2], &paths[3]]);
    }

    #[test]
    fn the_delete_question_names_one_entry_or_counts_them() {
        use std::path::PathBuf;
        let one = super::delete_question(&[PathBuf::from("nowhere/notes.md")]);
        assert_eq!(one, "Delete file \"notes.md\"? This cannot be undone.");
        let two = super::delete_question(&[PathBuf::from("a"), PathBuf::from("b")]);
        assert_eq!(
            two,
            "Delete these 2 items? This cannot be undone.\n\n• a\n• b"
        );
        let many: Vec<PathBuf> = (0..7).map(|i| PathBuf::from(format!("f{i}"))).collect();
        let q = super::delete_question(&many);
        assert!(q.starts_with("Delete these 7 items?"), "{q}");
        assert!(q.ends_with("• f4\n+2 more"), "{q}");
    }

    use crate::test_frame::{RunFrame, ShowCtx};
    use egui::{Event, Pos2, Rect};

    #[test]
    fn dragging_the_split_bar_moves_the_ratio_by_the_drag_share() {
        let r = super::dragged_split_ratio(0.5, 100.0, 1000.0);
        assert!((r - 0.6).abs() < 1e-6, "{r}");
    }

    #[test]
    fn the_split_ratio_keeps_both_panes_at_least_minimum_wide() {
        let min = super::MIN_PANE_W / 1000.0;
        assert!((super::dragged_split_ratio(0.5, -900.0, 1000.0) - min).abs() < 1e-6);
        assert!((super::dragged_split_ratio(0.5, 900.0, 1000.0) - (1.0 - min)).abs() < 1e-6);
        // A window narrower than two panes splits in half.
        assert_eq!(super::dragged_split_ratio(0.3, 10.0, 100.0), 0.5);
    }

    /// The seed colors are the theme's input: everything else draws with
    /// the palette (the Unicorns theme ignores them).
    /// The fills painted by a hovered activity button on the side fill of
    /// `p`.
    fn hovered_activity_fills(p: unicorns_ui::Palette) -> Vec<egui::Color32> {
        let ctx = egui::Context::default();
        let at = Pos2::new(24.0, 24.0);
        let run = |events: Vec<Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 400.0))),
                events,
                ..Default::default()
            };
            ctx.run_test(raw, |ctx| {
                egui::Panel::left("activity_bar")
                    .exact_size(48.0)
                    .frame(egui::Frame::new().fill(p.side))
                    .show_ctx(ctx, |ui| {
                        super::activity_button(ui, "x", "tip", false, &p);
                    });
            })
        };
        run(vec![Event::PointerMoved(at)]);
        let out = run(vec![Event::PointerMoved(at)]);
        fn fills(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Rect(r) => out.push(r.fill),
                egui::Shape::Vec(v) => v.iter().for_each(|s| fills(s, out)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for c in &out.shapes {
            fills(&c.shape, &mut found);
        }
        found
    }

    #[test]
    fn activity_hover_shows_on_the_side_fill() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let p = unicorns_ui::Palette::family(theme);
            let fills = hovered_activity_fills(p);
            assert!(fills.contains(&p.control_hover), "{theme:?}: {fills:?}");
            assert_ne!(p.control_hover, p.side);
        }
    }

    #[test]
    fn only_the_theme_reads_the_seed_colors() {
        let files = [
            ("src/ui/layout.rs", include_str!("layout.rs")),
            ("src/editor/mod.rs", include_str!("../editor/mod.rs")),
            ("src/terminal/mod.rs", include_str!("../terminal/mod.rs")),
        ];
        for (file, source) in files {
            for field in ["background", "foreground", "accent"] {
                let seed = format!("theme.{field}");
                assert!(!source.contains(&seed), "{file} reads {seed}");
            }
        }
    }

    /// The sidebar of [`super::render`], drawn headlessly with the app's fonts
    /// and theme.
    ///
    /// egui gives a side panel the width of its content and starts the next
    /// frame from it: a row sized from `available_width()` that overflows the
    /// panel widens it a little more every frame, until it fills the window.
    struct Sidebar {
        ctx: egui::Context,
        config: crate::config::Config,
        texts: Vec<(String, Rect)>,
    }

    impl Sidebar {
        /// Default of `CodingUnicorns::sidebar_width`.
        const WIDTH: f32 = 220.0;

        fn new() -> Self {
            let ctx = egui::Context::default();
            ctx.set_fonts(crate::ui::theme::app_fonts());
            let config = crate::config::Config::default();
            // Before the first frame, as `main` does: a frame draws with the
            // style it starts with.
            crate::ui::theme::apply_theme(&ctx, &config);
            Self {
                ctx,
                config,
                texts: vec![],
            }
        }

        /// Runs one frame and returns the sidebar's width.
        fn frame(&mut self, events: Vec<Event>, content: &mut dyn FnMut(&mut egui::Ui)) -> f32 {
            let raw = egui::RawInput {
                // Tall enough to keep every Extensions section on screen.
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1280.0, 2400.0))),
                events,
                ..Default::default()
            };
            let config = &self.config;
            let mut width = 0.0;
            let out = self.ctx.run_test(raw, |ctx| {
                crate::ui::theme::apply_theme(ctx, config);
                // Same panels as `render`.
                egui::Panel::left("activity_bar")
                    .exact_size(48.0)
                    .resizable(false)
                    .show_ctx(ctx, |_| {});
                width = egui::Panel::left("sidebar")
                    .resizable(true)
                    .min_size(150.0)
                    .default_size(Self::WIDTH)
                    .show_ctx(ctx, |ui| content(ui))
                    .response
                    .rect
                    .width();
                egui::CentralPanel::default().show_ctx(ctx, |_| {});
            });
            self.texts.clear();
            for clipped in &out.shapes {
                collect_texts(&clipped.shape, &mut self.texts);
            }
            width
        }

        /// Clicks the rendered text `label`, e.g. to open a collapsing section.
        fn click(&mut self, label: &str, content: &mut dyn FnMut(&mut egui::Ui)) {
            self.frame(vec![], content);
            let pos = self
                .texts
                .iter()
                .find(|(t, _)| t == label)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{label:?} not rendered"));
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![Event::PointerMoved(pos), button(true)], content);
            self.frame(vec![button(false)], content);
            self.frame(vec![Event::PointerGone], content);
        }

        /// Shows `content` for a few frames: the sidebar must keep its width.
        fn assert_fits(&mut self, tab: &str, content: &mut dyn FnMut(&mut egui::Ui)) {
            let widths: Vec<f32> = (0..10).map(|_| self.frame(vec![], content)).collect();
            assert!(
                widths.iter().all(|&w| w <= Self::WIDTH),
                "{tab} widens the sidebar: {widths:?}"
            );
        }
    }

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
            _ => {}
        }
    }

    #[test]
    fn sidebar_tabs_do_not_widen_the_sidebar() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();

        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "").unwrap();
        let mut tree = crate::filetree::FileTree::new();
        tree.load(root.clone());
        Sidebar::new().assert_fits("Explorer", &mut |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| tree.show(ui));
        });

        let mut search = crate::ui::search::WorkspaceSearch::new();
        search.show_replace = true;
        Sidebar::new().assert_fits("Search", &mut |ui| {
            search.show(ui, Some(&root));
        });

        let mut git_panel = crate::ui::git_panel::GitPanel::new();
        let mut git = crate::git::GitStatus::new();
        git.files.push(crate::git::FileStatus {
            path: "src/main.rs".into(),
            wt_status: crate::git::FileChangeKind::Modified,
            ..Default::default()
        });
        Sidebar::new().assert_fits("Git", &mut |ui| {
            git_panel.show(ui, &mut git, "");
        });

        // PULL REQUESTS section, opened, with a long entry.
        let folder = dir.path().join("repo-a");
        let mut git_panel = crate::ui::git_panel::GitPanel::new();
        git_panel.pulls = crate::ui::pr_list::PrList::loaded_for_test(folder.clone());
        let mut git = crate::git::GitStatus::new();
        git.repo_path = Some(folder.clone());
        let mut sidebar = Sidebar::new();
        let mut show = |ui: &mut egui::Ui| {
            git_panel.show(ui, &mut git, "");
        };
        sidebar.click("PULL REQUESTS (1)", &mut show);
        sidebar.assert_fits("Git with pull requests", &mut show);
        sidebar.click(
            "A very long pull request title that cannot possibly fit in the sidebar",
            &mut show,
        );
        let (repo, pull) = git_panel.pulls.open_request.take().expect("click recorded");
        assert_eq!((repo.owner.as_str(), pull.number), ("acme", 7));
        // Another workspace: the list starts over.
        git.repo_path = Some(dir.path().join("repo-b"));
        let mut show = |ui: &mut egui::Ui| {
            git_panel.show(ui, &mut git, "");
        };
        sidebar.frame(vec![], &mut show);
        assert_eq!(git_panel.pulls.pulls_len(), 0);
        assert!(!git_panel.pulls.is_loaded_for(&folder));

        let mut run_panel = crate::ui::run_panel::RunPanel::new();
        let mut runner = crate::runner::RunManager::new();
        runner.configs.push(crate::runner::RunConfig {
            name: "cargo run".into(),
            command: "cargo run".into(),
            cwd: "${workspaceRoot}".into(),
            env: vec![],
            args: vec![],
            debug: None,
        });
        Sidebar::new().assert_fits("Run", &mut |ui| {
            run_panel.show(ui, &mut runner, None, None, false);
        });

        let mut debugger = crate::ui::debugger::DebuggerPanel::new();
        let mut dap = crate::dap::manager::DapManager::new();
        dap.add_watch("x");
        Sidebar::new().assert_fits("Debug", &mut |ui| {
            debugger.show(ui, &mut dap, None);
        });

        // Extensions with every section open. The registry URL is left empty
        // so nothing is fetched: its browser is checked on its own below.
        let ext_dir = root.join("extensions");
        std::fs::create_dir_all(ext_dir.join("acme.python")).unwrap();
        std::fs::write(
            ext_dir.join("acme.python/manifest.toml"),
            "[extension]\nid = \"acme.python\"\nname = \"Python\"\nversion = \"1.0.0\"\n",
        )
        .unwrap();
        let mut registry = crate::extension::registry::ExtensionRegistry::new_in(ext_dir);
        registry.load_installed();
        let mut extensions = crate::extension::ui::ExtensionsPanel::new();
        extensions.install_url = "https://github.com/user/extension".into();
        extensions.workspace_path = "/path/to/modules".into();
        extensions.workspace_log = vec!["⚙ Building workspace…".into()];
        extensions.git_group_url = "https://github.com/user/modules".into();
        extensions.git_group_log = vec!["✓ Done — 1/1 modules installed".into()];
        let mut sidebar = Sidebar::new();
        let mut show = |ui: &mut egui::Ui| extensions.show(ui, &mut registry, "");
        for section in [
            "INSTALLED",
            "INSTALL FROM GIT",
            "📁 Load from local folder",
            "📦 INSTALL FROM ZIP",
            "⚙ BUILD FROM SOURCES",
            "📦 GROUP FROM GIT",
            "CREATE EXTENSION",
        ] {
            sidebar.click(section, &mut show);
        }
        sidebar.assert_fits("Extensions", &mut show);

        registry.remote_index = Some(
            crate::extension::remote_registry::parse_index(&format!(
                r#"{{"schema":1,"modules":[{{"id":"acme.rust","dir":"rust","name":"Rust",
                    "version":"1.0.0","description":"Rust support","languages":["rs"],
                    "assets":{{"{}":{{"url":"https://example.invalid/rust.zip"}}}}}}]}}"#,
                crate::extension::remote_registry::platform_key()
            ))
            .unwrap(),
        );
        let mut browser = crate::extension::registry_ui::RegistryBrowser::new();
        Sidebar::new().assert_fits("Extensions registry", &mut |ui| {
            browser.show(ui, &registry, "https://example.invalid/registry.json");
        });
    }
}
