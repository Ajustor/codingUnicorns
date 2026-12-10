//! The title bar: the app's icon, the File / View / Git / Help menus, the
//! project and its branch, the window's buttons, on the theme's gradient
//! (unicorns-ui's `TitleBar`).

use std::path::{Path, PathBuf};

use crate::app::CodingUnicorns;
use crate::ui::layout::SidebarTab;

/// The bar's height, in points.
pub const HEIGHT: f32 = 36.0;

/// What a menu entry asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    NewFile,
    OpenFolder,
    /// The Open Recent list is shown: drop the folders that vanished.
    PruneRecent,
    OpenRecent(PathBuf),
    ClearRecent,
    OpenFile,
    Save,
    Quit,
    ToggleSidebar,
    ToggleTerminal,
    CommandPalette,
    ToggleMarkdownPreview,
    Settings,
    GitRefresh,
    ReportIssue,
    WelcomeTour,
    Shortcuts,
}

/// Draw the title bar at the top of the window and do what was asked in it.
pub fn show(app: &mut CodingUnicorns, ui: &mut egui::Ui) {
    let ctx = &ui.ctx().clone();
    let p = app.palette.ui;
    let icon = app.app_icon.clone();
    let recent = app.config.recent_workspaces.clone();
    let project = project_name(app.workspace_path.as_deref());
    let branch = app.git_status.branch.clone();
    let current = app.editor.current_path.as_deref();
    let can_preview = is_markdown(current) || crate::ui::csv_view::is_csv(current);
    let preview_on = app.show_md_preview;
    let mut actions = Vec::new();
    let mut open_git = false;
    egui::Panel::top("title_bar")
        .exact_size(HEIGHT)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ui, |ui| {
            unicorns_ui::TitleBar::new(&p)
                .icon(icon.as_ref())
                .height(HEIGHT)
                .show(ui, |ui| {
                    actions = menus(ui, &recent);
                    ui.add_space(12.0);
                    open_git = project_and_branch(ui, project.as_deref(), &branch);
                    if can_preview && preview_toggle(ui, preview_on, &p) {
                        actions.push(MenuAction::ToggleMarkdownPreview);
                    }
                });
        });
    if open_git {
        app.show_sidebar = true;
        app.sidebar_tab = SidebarTab::Git;
    }
    for action in actions {
        run(app, ctx, action);
    }
}

/// The menus, as before in the menu bar. Returns what was picked.
pub fn menus(ui: &mut egui::Ui, recent: &[String]) -> Vec<MenuAction> {
    let mut actions = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button("File", |ui| file_menu(ui, recent, &mut actions));
        ui.menu_button("View", |ui| view_menu(ui, &mut actions));
        ui.menu_button("Git", |ui| {
            item(ui, "Refresh Status", MenuAction::GitRefresh, &mut actions);
        });
        ui.menu_button("Help", |ui| {
            item(
                ui,
                "Report an Issue…",
                MenuAction::ReportIssue,
                &mut actions,
            );
            ui.separator();
            item(ui, "Welcome Tour", MenuAction::WelcomeTour, &mut actions);
            item(
                ui,
                "Keyboard Shortcuts  F1",
                MenuAction::Shortcuts,
                &mut actions,
            );
        });
    });
    actions
}

/// A menu entry: clicked, it asks for `action` and closes the menu.
fn item(ui: &mut egui::Ui, label: &str, action: MenuAction, actions: &mut Vec<MenuAction>) {
    if ui.button(label).clicked() {
        actions.push(action);
        ui.close();
    }
}

fn file_menu(ui: &mut egui::Ui, recent: &[String], actions: &mut Vec<MenuAction>) {
    use crate::keybinds::platform_label as label;
    item(
        ui,
        &label("New File          Ctrl+N"),
        MenuAction::NewFile,
        actions,
    );
    ui.separator();
    item(
        ui,
        &label("Open Folder…     Ctrl+O"),
        MenuAction::OpenFolder,
        actions,
    );
    ui.menu_button("Open Recent", |ui| {
        // Entries whose folder vanished are dropped when the list is shown.
        actions.push(MenuAction::PruneRecent);
        if recent.is_empty() {
            ui.add_enabled(false, egui::Button::new("No recent folders"));
        }
        for ws in recent {
            item(ui, ws, MenuAction::OpenRecent(PathBuf::from(ws)), actions);
        }
        ui.separator();
        let clear = ui
            .add_enabled(!recent.is_empty(), egui::Button::new("Clear Recent"))
            .clicked();
        if clear {
            actions.push(MenuAction::ClearRecent);
            ui.close();
        }
    });
    item(
        ui,
        &label("Open File…  Ctrl+Shift+O"),
        MenuAction::OpenFile,
        actions,
    );
    ui.separator();
    item(
        ui,
        &label("Save              Ctrl+S"),
        MenuAction::Save,
        actions,
    );
    ui.separator();
    item(ui, "Quit", MenuAction::Quit, actions);
}

fn view_menu(ui: &mut egui::Ui, actions: &mut Vec<MenuAction>) {
    use crate::keybinds::platform_label as label;
    item(
        ui,
        &label("Toggle Sidebar  Ctrl+B"),
        MenuAction::ToggleSidebar,
        actions,
    );
    item(
        ui,
        &label("Toggle Terminal  Ctrl+`"),
        MenuAction::ToggleTerminal,
        actions,
    );
    item(
        ui,
        &label("Command Palette  Ctrl+P"),
        MenuAction::CommandPalette,
        actions,
    );
    item(
        ui,
        &label("Preview           Ctrl+Shift+V"),
        MenuAction::ToggleMarkdownPreview,
        actions,
    );
    ui.separator();
    item(
        ui,
        &label("Settings   Ctrl+,"),
        MenuAction::Settings,
        actions,
    );
}

/// `project · ⎇ branch`; nothing without a project, the project alone
/// outside a repository. Returns whether the branch was clicked.
pub fn project_and_branch(ui: &mut egui::Ui, project: Option<&str>, branch: &str) -> bool {
    let Some(project) = project else {
        return false;
    };
    ui.label(egui::RichText::new(project).strong());
    if branch.is_empty() {
        return false;
    }
    ui.label("·");
    let text = format!("{} {branch}", egui_phosphor::regular::GIT_BRANCH);
    ui.add(egui::Button::new(text).frame(false))
        .on_hover_text("Open the Git panel")
        .clicked()
}

/// The name of the workspace folder (the path itself for a root).
pub fn project_name(workspace: Option<&Path>) -> Option<String> {
    let ws = workspace?;
    Some(ws.file_name().map_or_else(
        || ws.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    ))
}

/// Whether `path` is a Markdown file, which can be previewed.
pub fn is_markdown(path: Option<&Path>) -> bool {
    path.and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|e| {
            matches!(
                e.to_lowercase().as_str(),
                "md" | "markdown" | "mdown" | "mkd"
            )
        })
}

/// The preview toggle (Markdown, CSV) on the chrome of `p`, lit when on. True
/// when clicked.
fn preview_toggle(ui: &mut egui::Ui, on: bool, p: &unicorns_ui::Palette) -> bool {
    let color = if on {
        p.chrome_text
    } else {
        p.chrome_text_weak
    };
    ui.add(egui::Button::new(egui::RichText::new("👁 Preview").small().color(color)).frame(false))
        .on_hover_text(crate::keybinds::platform_label(
            "Toggle preview (Ctrl+Shift+V)",
        ))
        .clicked()
}

/// Do what a menu entry asked, as the menu bar did.
fn run(app: &mut CodingUnicorns, ctx: &egui::Context, action: MenuAction) {
    match action {
        MenuAction::NewFile => app.open_new_file(),
        MenuAction::OpenFolder => app.folder_pending = Some(app.trigger_open_folder()),
        MenuAction::PruneRecent => {
            if app.config.prune_recent_workspaces() {
                app.config.save();
            }
        }
        MenuAction::OpenRecent(path) => app.open_recent_workspace(path),
        MenuAction::ClearRecent => app.clear_recent_workspaces(),
        MenuAction::OpenFile => app.file_pending = Some(app.trigger_open_file()),
        MenuAction::Save => {
            if app.save_editor_guarded(true) {
                app.toast("Saved");
            }
        }
        MenuAction::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        MenuAction::ToggleSidebar => app.show_sidebar = !app.show_sidebar,
        MenuAction::ToggleTerminal => app.show_terminal = !app.show_terminal,
        MenuAction::CommandPalette => app.command_palette.toggle(),
        MenuAction::ToggleMarkdownPreview => app.show_md_preview = !app.show_md_preview,
        MenuAction::Settings => {
            app.tab_manager.open_settings();
            app.settings_panel.open = true;
        }
        MenuAction::GitRefresh => app.git_status.refresh(),
        MenuAction::ReportIssue => app.report_dialog.open(),
        MenuAction::WelcomeTour => app.tour.start(),
        MenuAction::Shortcuts => app.shortcuts_help.toggle(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_frame::{RunFrame, ShowCtx};

    /// A headless window drawing `body` in a central panel.
    struct Bar {
        ctx: egui::Context,
        texts: Vec<(String, egui::Rect)>,
    }

    impl Bar {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                texts: vec![],
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>, body: &mut dyn FnMut(&mut egui::Ui)) {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1000.0, 600.0),
                )),
                events,
                ..Default::default()
            };
            let out = self.ctx.run_test(raw, |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| body(ui));
            });
            self.texts.clear();
            for c in &out.shapes {
                collect_texts(&c.shape, &mut self.texts);
            }
        }

        fn click(&mut self, text: &str, body: &mut dyn FnMut(&mut egui::Ui)) {
            self.frame(vec![], body);
            let pos = self
                .texts
                .iter()
                .find(|(t, _)| t == text)
                .map(|(_, r)| r.center())
                .unwrap_or_else(|| panic!("{text:?} not drawn in {:?}", self.texts));
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(pos), button(true)], body);
            self.frame(vec![button(false)], body);
        }
    }

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.visual_bounding_rect()))
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
            _ => {}
        }
    }

    #[test]
    fn the_view_menu_toggles_the_sidebar() {
        let mut bar = Bar::new();
        let mut asked = Vec::new();
        let mut body = |ui: &mut egui::Ui| asked.extend(menus(ui, &[]));
        bar.click("View", &mut body);
        bar.click(
            &crate::keybinds::platform_label("Toggle Sidebar  Ctrl+B"),
            &mut body,
        );
        assert!(asked.contains(&MenuAction::ToggleSidebar), "{asked:?}");
    }

    #[test]
    fn every_menu_entry_asks_for_its_action() {
        use crate::keybinds::platform_label as label;
        let table = [
            (
                "File",
                label("New File          Ctrl+N"),
                MenuAction::NewFile,
            ),
            (
                "File",
                label("Open Folder…     Ctrl+O"),
                MenuAction::OpenFolder,
            ),
            (
                "File",
                label("Open File…  Ctrl+Shift+O"),
                MenuAction::OpenFile,
            ),
            ("File", label("Save              Ctrl+S"), MenuAction::Save),
            ("File", "Quit".into(), MenuAction::Quit),
            (
                "View",
                label("Toggle Sidebar  Ctrl+B"),
                MenuAction::ToggleSidebar,
            ),
            (
                "View",
                label("Toggle Terminal  Ctrl+`"),
                MenuAction::ToggleTerminal,
            ),
            (
                "View",
                label("Command Palette  Ctrl+P"),
                MenuAction::CommandPalette,
            ),
            (
                "View",
                label("Preview           Ctrl+Shift+V"),
                MenuAction::ToggleMarkdownPreview,
            ),
            ("View", label("Settings   Ctrl+,"), MenuAction::Settings),
            ("Git", "Refresh Status".into(), MenuAction::GitRefresh),
            ("Help", "Report an Issue…".into(), MenuAction::ReportIssue),
            ("Help", "Welcome Tour".into(), MenuAction::WelcomeTour),
            (
                "Help",
                "Keyboard Shortcuts  F1".into(),
                MenuAction::Shortcuts,
            ),
        ];
        for (menu, entry, action) in table {
            let mut bar = Bar::new();
            let mut asked = Vec::new();
            let mut body = |ui: &mut egui::Ui| asked.extend(menus(ui, &[]));
            bar.click(menu, &mut body);
            bar.click(&entry, &mut body);
            assert_eq!(asked, [action], "{menu} > {entry}");
        }
    }

    #[test]
    fn the_preview_toggle_uses_the_palette_it_is_given() {
        let p = unicorns_ui::Palette {
            chrome_text: egui::Color32::from_rgb(250, 10, 10),
            chrome_text_weak: egui::Color32::from_rgb(10, 10, 250),
            ..unicorns_ui::Palette::family(egui::Theme::Dark)
        };
        for (on, expected) in [(true, p.chrome_text), (false, p.chrome_text_weak)] {
            let ctx = egui::Context::default();
            let out = ctx.run_test(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    preview_toggle(ui, on, &p);
                });
            });
            let mut colors = Vec::new();
            for c in &out.shapes {
                if let egui::Shape::Text(t) = &c.shape {
                    colors.extend(t.galley.job.sections.iter().map(|s| s.format.color));
                }
            }
            assert_eq!(colors, [expected], "on: {on}");
        }
    }

    #[test]
    fn open_recent_lists_the_folders_and_opens_the_one_picked() {
        let recent = vec!["/work/a".to_string(), "/work/b".to_string()];
        let mut bar = Bar::new();
        let mut asked = Vec::new();
        let mut body = |ui: &mut egui::Ui| asked.extend(menus(ui, &recent));
        bar.click("File", &mut body);
        bar.click("Open Recent", &mut body);
        bar.click("/work/b", &mut body);
        assert!(asked.contains(&MenuAction::PruneRecent));
        assert!(
            asked.contains(&MenuAction::OpenRecent(PathBuf::from("/work/b"))),
            "{asked:?}"
        );
    }

    #[test]
    fn the_branch_opens_the_git_panel() {
        let mut bar = Bar::new();
        let mut clicked = false;
        let mut body =
            |ui: &mut egui::Ui| clicked |= project_and_branch(ui, Some("writingUnicorns"), "main");
        bar.frame(vec![], &mut body);
        assert!(bar.texts.iter().any(|(t, _)| t == "writingUnicorns"));
        bar.click(
            &format!("{} main", egui_phosphor::regular::GIT_BRANCH),
            &mut body,
        );
        assert!(clicked);
    }

    #[test]
    fn without_a_project_nothing_is_shown() {
        let mut bar = Bar::new();
        let mut body = |ui: &mut egui::Ui| {
            assert!(!project_and_branch(ui, None, "main"));
        };
        bar.frame(vec![], &mut body);
        assert!(bar.texts.is_empty(), "{:?}", bar.texts);
        // A folder outside git: the project alone.
        let mut body = |ui: &mut egui::Ui| {
            project_and_branch(ui, Some("notes"), "");
        };
        bar.frame(vec![], &mut body);
        let texts: Vec<&str> = bar.texts.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(texts, ["notes"]);
    }

    #[test]
    fn the_project_is_the_workspace_folders_name() {
        assert_eq!(project_name(None), None);
        assert_eq!(
            project_name(Some(Path::new("/work/writingUnicorns"))).as_deref(),
            Some("writingUnicorns")
        );
        assert_eq!(project_name(Some(Path::new("/"))).as_deref(), Some("/"));
    }

    #[test]
    fn only_markdown_files_have_a_preview() {
        assert!(is_markdown(Some(Path::new("README.md"))));
        assert!(is_markdown(Some(Path::new("notes.MARKDOWN"))));
        assert!(!is_markdown(Some(Path::new("main.rs"))));
        assert!(!is_markdown(None));
    }
}
