use std::path::PathBuf;

use crate::config::Config;
use crate::dap::manager::DapManager;
use crate::editor::Editor;
use crate::filetree::FileTree;
use crate::git::GitStatus;
use crate::lsp::{LspClient, LspManager};
use crate::nav_history::NavigationHistory;
use crate::plugin::builtin::word_count::WordCountPlugin;
use crate::plugin::manager::PluginManager;
use crate::plugin::PluginContext;
use crate::runner::RunManager;
use crate::tabs::{CloseScope, TabManager};
use crate::terminal::Terminal;
use crate::ui::debugger::DebuggerPanel;
use crate::ui::layout::SidebarTab;
use crate::ui::palette::CommandPalette;
use crate::ui::run_panel::RunPanel;
use crate::ui::search::WorkspaceSearch;
use crate::ui::settings::SettingsPanel;
use crate::ui::shortcuts::ShortcutsHelp;
use crate::ui::statusbar::StatusBar;

mod blame_ops;
mod claude_ops;
mod debug_ops;
pub mod file_ops;
pub mod file_watch;
pub mod lsp_ops;
mod navigation;
pub mod pane2;
mod pr_ops;
pub mod session;
mod update_ops;
mod workspace_search;

/// Everything plugins receive in `update`, except the text itself (stood in
/// for by its version): plugins only rerun when one of these changes.
#[derive(PartialEq)]
struct PluginInputKey {
    content_version: i32,
    path: Option<PathBuf>,
    cursor: (usize, usize),
    is_modified: bool,
    hovered_word: Option<String>,
}

pub struct CodingUnicorns {
    pub config: Config,
    /// Central registry for app-command shortcuts. Owns ONLY the chords that
    /// were previously hardcoded raw (Ctrl+Shift+I = toggle Claude,
    /// Ctrl+Shift+P = command palette in command-mode). Built-ins driven by
    /// `config.keybindings` (toggle sidebar/terminal, command palette, settings,
    /// shortcuts help) stay on that path to avoid double-handling.
    pub keybinds: crate::keybinds::KeybindingRegistry,
    pub tab_manager: TabManager,
    pub editor: Editor,
    /// Modified files of inactive tabs, kept in memory (tabs hold no content):
    /// switching tabs parks the editor's document here and restores it on return.
    pub parked_docs: std::collections::HashMap<PathBuf, crate::editor::ParkedDoc>,
    pub file_tree: FileTree,
    pub git_status: GitStatus,
    /// Git blame computed in the background for the editor's file.
    blame_jobs: blame_ops::BlameJobs,
    pub git_panel: crate::ui::git_panel::GitPanel,
    pub lsp: LspManager,
    pub pending_hover_id: Option<lsp_ops::PendingLsp>,
    pub lsp_hover_result: Option<String>,
    /// Pending LSP go-to-definition request id.
    pub pending_definition_id: Option<lsp_ops::PendingLsp>,
    /// Pending LSP completion request id.
    pub pending_completion_id: Option<lsp_ops::PendingLsp>,
    /// Last editor content_version sent to the LSP server (to detect changes).
    pub last_lsp_content_version: i32,
    /// `editor.save_count` the language server last heard of (`didSave`).
    pub last_lsp_save_count: u64,
    pub terminals: Vec<Terminal>,
    pub active_terminal: usize,
    pub status_bar: StatusBar,
    pub palette: crate::ui::theme::Palette,
    pub spacing: crate::ui::theme::Spacing,
    /// The app's icon in the title bar.
    pub app_icon: Option<egui::TextureHandle>,
    pub command_palette: CommandPalette,
    pub shortcuts_help: ShortcutsHelp,
    pub tour: crate::ui::tour::Tour,
    pub report_dialog: crate::ui::report::ReportDialog,
    pub settings_panel: SettingsPanel,
    pub sidebar_tab: SidebarTab,
    pub show_terminal: bool,
    pub show_claude: bool,
    pub claude_session: claude::session::ClaudeSession,
    pub claude_panel: claude::panel::ClaudePanel,
    pub claude_turn: Option<claude::process::Turn>,
    pub claude_perm: Option<claude::permission::PermissionListener>,
    pub claude_pending: Option<claude::permission::PermissionRequest>,
    /// Optional model override set via the `/model` slash command (transient).
    pub claude_model: Option<String>,
    /// Active Claude account label (e.g. "user@x · team"), fetched lazily.
    pub claude_account: Option<String>,
    /// In-flight account fetch (background `claude auth status`).
    pub claude_account_rx: Option<std::sync::mpsc::Receiver<String>>,
    /// Preview (source | rendered split) toggle, for Markdown and CSV, the
    /// Markdown render cache and the CSV table's state.
    pub show_md_preview: bool,
    pub md_cache: egui_commonmark::CommonMarkCache,
    pub csv_view: crate::ui::csv_view::CsvView,
    pub show_sidebar: bool,
    pub sidebar_width: f32,
    pub terminal_height: f32,
    pub workspace_search: WorkspaceSearch,
    pub workspace_path: Option<PathBuf>,
    pub runner: RunManager,
    pub run_panel: RunPanel,
    pub folder_pending: Option<std::sync::mpsc::Receiver<std::path::PathBuf>>,
    pub file_pending: Option<std::sync::mpsc::Receiver<std::path::PathBuf>>,
    /// "Save As" dialog for an untitled buffer, answered on another thread.
    pub save_as_pending: Option<std::sync::mpsc::Receiver<std::path::PathBuf>>,
    pub plugin_manager: PluginManager,
    pub plugin_status: Option<String>,
    /// What plugins were last updated with (see `PluginInputKey`).
    last_plugin_input: Option<PluginInputKey>,
    pub extension_registry: crate::extension::registry::ExtensionRegistry,
    pub extensions_panel: crate::extension::ui::ExtensionsPanel,
    /// Renders the panels and pages of extension modules.
    pub ext_ui: crate::extension::ui_host::UiHost,
    /// Whether the "unsaved files" quit dialog is showing.
    pub show_close_warning: bool,
    /// Set to true after user confirms quitting — lets the next close go through.
    confirmed_close: bool,
    /// Tab id pending Ctrl+W close with unsaved warning.
    pub close_tab_id_pending: Option<usize>,
    /// Document symbols for the outline panel.
    pub outline_symbols: Vec<crate::lsp::client::DocumentSymbol>,
    /// Pending LSP documentSymbol request id.
    pub pending_symbols_id: Option<lsp_ops::PendingLsp>,
    /// Content version at time of last symbol request.
    pub outline_last_version: i32,
    /// Time of last symbol request.
    pub outline_last_request: Option<std::time::Instant>,
    /// Find-all-references results: (path, line, preview).
    pub references_result: Vec<(std::path::PathBuf, u32, String)>,
    /// Pending LSP references request id.
    pub pending_references_id: Option<lsp_ops::PendingLsp>,
    /// Whether to show the references panel.
    pub show_references: bool,
    /// Rename dialog state.
    pub rename_dialog_open: bool,
    pub rename_new_name: String,
    pub rename_pending_id: Option<u64>,
    /// Code actions.
    pub code_actions: Vec<crate::lsp::client::CodeAction>,
    pub pending_code_actions_id: Option<lsp_ops::PendingLsp>,
    pub show_code_actions_menu: bool,
    pub code_actions_pos: egui::Pos2,
    pub code_actions_last_request: Option<std::time::Instant>,
    /// True when the code-actions menu should open as soon as the LSP responds — set only on
    /// an explicit Ctrl+. request, so the menu never pops up on its own (e.g. while typing).
    pub code_actions_show_pending: bool,
    /// Pending signature help request id.
    pub pending_signature_id: Option<lsp_ops::PendingLsp>,
    /// Pending LSP formatting request id.
    pub pending_format_id: Option<lsp_ops::PendingLsp>,
    /// `completionItem/resolve` of the completion just inserted: its `use`.
    pub pending_resolve_id: Option<lsp_ops::PendingLsp>,
    // ── Auto-save ────────────────────────────────────────────────────────────
    /// Last content_version seen — used to detect edits for auto-save.
    pub last_edit_version_seen: i32,
    /// When the last edit was made — drives the 2-second auto-save timer.
    pub last_edit_instant: Option<std::time::Instant>,
    // ── DAP Debugger ─────────────────────────────────────────────────────────
    pub dap: DapManager,
    pub debugger_panel: DebuggerPanel,
    // ── Navigation History ────────────────────────────────────────────────────
    pub nav_history: NavigationHistory,
    // ── Merge tool ───────────────────────────────────────────────────────────
    pub merge_view: Option<crate::ui::merge_panel::MergeView>,
    /// Views of the open pull request tabs, by pull request number.
    pub pr_views: std::collections::HashMap<u64, crate::ui::pr_view::PrView>,
    // ── Split Editor ─────────────────────────────────────────────────────────
    /// Second editor pane (None = no split).
    pub editor2: Option<Editor>,
    pub tab_manager2: Option<TabManager>,
    /// On-disk stamp of the right pane's file when it loaded or saved it.
    pub pane2_stamp: Option<file_watch::FileStamp>,
    /// Closing the right pane's unsaved file, waiting for the user's choice.
    pub pane2_close_pending: Option<pane2::Pane2Close>,
    /// Which pane is active: 0 = left/main, 1 = right/split.
    pub active_pane: usize,
    /// Split ratio (0.0 - 1.0), default 0.5.
    pub split_ratio: f32,
    // ── Image viewer ─────────────────────────────────────────────────────────
    /// Raw image data waiting to be turned into a texture during the next frame.
    pub pending_image: Option<ImageData>,
    /// Cached egui texture + original pixel size for the currently-displayed image.
    pub image_texture: Option<(egui::TextureHandle, egui::Vec2)>,
    /// Zoom / pan / rotation of the image viewer.
    pub image_view: crate::ui::image_viewer::ImageView,
    /// storingUnicorns was asked for but is not installed: offer its page.
    pub storing_install_prompt: bool,
    /// Path queued for deletion — held until the confirmation dialog resolves.
    /// Entries to delete once the user confirms; empty for none.
    pub pending_delete: Vec<std::path::PathBuf>,
    /// A file just created from the tree, whose name is being typed: opened
    /// once the name is in (opening it at once would take the focus).
    pub pending_new_file: Option<std::path::PathBuf>,
    /// Transient toast notifications (shown bottom-centre, fade out after 2 s).
    pub toasts: Vec<crate::ui::widgets::Toast>,
    /// GitHub release self-updater.
    pub updater: crate::updater::Updater,
    /// Receives files/folders opened while this window runs (Explorer, `cu <path>`).
    pub single_instance: Option<crate::single_instance::Server>,
    /// Per-workspace session (open tabs, cursor/scroll) persistence.
    pub session: session::SessionState,
    /// External file change detection (workspace watcher + save guard).
    pub file_watch: file_watch::FileWatchState,
    /// Language server commands of debug launches being prepared.
    pub debug_lsp: debug_ops::DebugLspBridge,
    /// Language server archives being downloaded (first use of a module).
    pub lsp_downloads: crate::lsp::server::ServerDownloads,
    /// Workspace-wide LSP diagnostics (bottom panel, Ctrl+Shift+M).
    pub problems_panel: crate::ui::problems::ProblemsPanel,
    /// In-flight `workspace/symbol` requests for the palette's `#` mode.
    pub palette_ws_symbol_ids: Vec<(String, u64)>,
    /// In-flight `documentSymbol` request for the palette's `@` mode.
    pub palette_doc_symbols_id: Option<(String, u64)>,
}

/// Raw RGBA pixel data for an image file opened in the editor.
pub struct ImageData {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Size of the file on disk.
    pub file_size: Option<u64>,
    /// Format name shown in the viewer ("PNG", "JPEG"…).
    pub format: String,
}

impl CodingUnicorns {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<PathBuf>) -> Self {
        let config = Config::load();
        let command_palette = CommandPalette::with_recent(config.recent_commands.clone());
        let mut plugin_manager = PluginManager::new();
        plugin_manager.register(Box::new(WordCountPlugin::new()));
        let mut extension_registry = crate::extension::registry::ExtensionRegistry::new();
        extension_registry.load_installed();
        extension_registry.publish_file_names();
        // Load installed FFI language modules into the plugin manager.
        for ext in &extension_registry.installed {
            if let Some(lib_path) = &ext.lib_path {
                match crate::extension::ffi_plugin::FfiLangPlugin::load(lib_path, &ext.manifest) {
                    Ok(plugin) => plugin_manager.register(Box::new(plugin)),
                    Err(e) => eprintln!(
                        "Failed to load extension {}: {e}",
                        ext.manifest.extension.id
                    ),
                }
            }
        }
        crate::launch_log::step(&format!(
            "{} modules loaded",
            extension_registry.installed.len()
        ));
        let initial_terminal_height = config.terminal_height;
        let shell_override = config.shell.clone();

        // Central registry for app-command shortcuts. We register ONLY the
        // commands that were previously handled by HARDCODED raw chords; the
        // others remain on `config.keybindings` (registering them here too would
        // toggle twice and cancel out). See the `keybinds` field doc.
        let mut keybinds = crate::keybinds::KeybindingRegistry::new();
        {
            use crate::keybinds::Chord;
            for (id, chord, desc) in [
                (
                    "toggle_claude",
                    Chord::ctrl_shift(egui::Key::I),
                    "Toggle Claude panel",
                ),
                (
                    "command_palette_commands",
                    Chord::ctrl_shift(egui::Key::P),
                    "Command palette (commands)",
                ),
                (
                    "toggle_md_preview",
                    Chord::ctrl_shift(egui::Key::V),
                    "Toggle preview (Markdown, CSV)",
                ),
                (
                    "toggle_problems",
                    Chord::ctrl_shift(egui::Key::M),
                    "Toggle Problems panel",
                ),
                (
                    "workspace_symbols",
                    Chord::ctrl(egui::Key::T),
                    "Go to symbol in workspace",
                ),
            ] {
                if let Some(other) = keybinds.register(id, chord, desc) {
                    log::warn!("keybinding conflict: '{id}' shares {chord} with '{other}'");
                }
            }
        }

        let palette = crate::ui::theme::Palette::from_theme(&config.theme);
        let mut app = Self {
            config,
            keybinds,
            tab_manager: TabManager::new(),
            parked_docs: std::collections::HashMap::new(),
            editor: Editor::new(),
            file_tree: FileTree::new(),
            git_status: GitStatus::new(),
            blame_jobs: Default::default(),
            git_panel: crate::ui::git_panel::GitPanel::new(),
            lsp: LspManager::new(),
            pending_hover_id: None,
            lsp_hover_result: None,
            pending_definition_id: None,
            pending_completion_id: None,
            last_lsp_content_version: 0,
            last_lsp_save_count: 0,
            // The first terminal is started below, once the workspace is known,
            // so it opens in the workspace folder.
            terminals: Vec::new(),
            active_terminal: 0,
            status_bar: StatusBar::new(),
            palette,
            spacing: crate::ui::theme::Spacing::default(),
            app_icon: crate::app_icon_texture(&cc.egui_ctx),
            command_palette,
            shortcuts_help: ShortcutsHelp::new(),
            tour: crate::ui::tour::Tour::new(),
            report_dialog: crate::ui::report::ReportDialog::new(),
            settings_panel: SettingsPanel::new(),
            sidebar_tab: SidebarTab::default(),
            show_terminal: true,
            show_claude: false,
            claude_session: claude::session::ClaudeSession::new(),
            claude_panel: claude::panel::ClaudePanel::new(),
            claude_turn: None,
            claude_perm: None,
            claude_pending: None,
            claude_model: None,
            claude_account: None,
            claude_account_rx: None,
            show_md_preview: false,
            md_cache: egui_commonmark::CommonMarkCache::default(),
            csv_view: Default::default(),
            show_sidebar: true,
            sidebar_width: 220.0,
            terminal_height: initial_terminal_height,
            workspace_search: WorkspaceSearch::new(),
            workspace_path: None,
            runner: RunManager::new(),
            run_panel: RunPanel::new(),
            folder_pending: None,
            file_pending: None,
            save_as_pending: None,
            plugin_manager,
            plugin_status: None,
            last_plugin_input: None,
            extension_registry,
            extensions_panel: crate::extension::ui::ExtensionsPanel::new(),
            ext_ui: crate::extension::ui_host::UiHost::new(),
            show_close_warning: false,
            confirmed_close: false,
            close_tab_id_pending: None,
            pr_views: std::collections::HashMap::new(),
            outline_symbols: vec![],
            pending_symbols_id: None,
            outline_last_version: -1,
            outline_last_request: None,
            references_result: vec![],
            pending_references_id: None,
            show_references: false,
            rename_dialog_open: false,
            rename_new_name: String::new(),
            rename_pending_id: None,
            code_actions: vec![],
            pending_code_actions_id: None,
            show_code_actions_menu: false,
            code_actions_pos: egui::Pos2::ZERO,
            code_actions_last_request: None,
            code_actions_show_pending: false,
            pending_signature_id: None,
            pending_format_id: None,
            pending_resolve_id: None,
            last_edit_version_seen: 0,
            last_edit_instant: None,
            dap: DapManager::new(),
            debugger_panel: DebuggerPanel::new(),
            nav_history: NavigationHistory::new(),
            merge_view: None,
            editor2: None,
            tab_manager2: None,
            pane2_stamp: None,
            pane2_close_pending: None,
            active_pane: 0,
            split_ratio: 0.5,
            pending_image: None,
            image_texture: None,
            image_view: Default::default(),
            lsp_downloads: Default::default(),
            debug_lsp: Default::default(),
            pending_delete: Vec::new(),
            pending_new_file: None,
            storing_install_prompt: false,
            toasts: Vec::new(),
            updater: crate::updater::Updater::new(),
            single_instance: {
                let ctx = cc.egui_ctx.clone();
                crate::single_instance::Server::start(move || ctx.request_repaint())
            },
            session: session::SessionState::load(),
            file_watch: file_watch::FileWatchState::new(Some(cc.egui_ctx.clone())),
            problems_panel: crate::ui::problems::ProblemsPanel::new(),
            palette_ws_symbol_ids: Vec::new(),
            palette_doc_symbols_id: None,
        };

        if let Some(path) = initial_path {
            // CLI argument takes priority — open directly, skip saved state.
            if path.is_dir() {
                app.open_folder(path);
            } else if path.is_file() {
                app.open_file(path);
            }
        } else {
            // No CLI arg: restore last workspace and its session (or the last
            // file when the workspace has no saved tabs) from config.
            let mut restored = false;
            if let Some(ws_str) = app.config.last_workspace.clone() {
                let ws_path = PathBuf::from(&ws_str);
                // Versions before 0.10.1 could save a relative path (`cu .`). Its
                // folder can't be recovered: resolving it against today's working
                // directory (the install folder for the Start menu shortcut)
                // would open the wrong one.
                if ws_path.is_absolute() && ws_path.is_dir() {
                    app.workspace_path = Some(ws_path.clone());
                    app.file_tree.show_gitignored = app.config.editor.show_gitignored;
                    app.file_tree.load(ws_path.clone());
                    app.git_status.load(ws_path.clone());
                    app.runner.load_for_workspace(&ws_path);
                    app.config.push_recent_workspace(&ws_path.to_string_lossy());
                    restored = app.restore_session(&ws_path);
                    app.start_file_watcher(&ws_path);
                }
            }
            if let Some(file_str) = app.config.last_file.clone().filter(|_| !restored) {
                let file_path = PathBuf::from(&file_str);
                if file_path.is_absolute() && file_path.is_file() {
                    // Read directly to avoid a redundant config save on startup.
                    if let Ok((content, lossy)) =
                        crate::editor::text_format::read_text_file(&file_path)
                    {
                        app.tab_manager.open(file_path.clone(), content.clone());
                        app.editor
                            .set_content(content.clone(), Some(file_path.clone()));
                        app.editor.decoded_lossy = lossy;
                        // LSP sees the normalized (LF, no BOM) buffer, like open_file.
                        let content = app.editor.buffer.to_string();
                        // Start the LSP for the restored file (mirrors open_file).
                        // Without this, resuming a session leaves the LSP cold.
                        app.ensure_lsp_for_file(&file_path);
                        if let Some(ext) = crate::language::language_key(&file_path).as_deref() {
                            let lang_id = app.extension_registry.lsp_language_id(ext);
                            let uri = crate::lsp::client::path_to_uri(&file_path);
                            if let Some(client) = app.lsp.get_mut(ext) {
                                client.did_open(&uri, &lang_id, &content);
                            }
                        }
                        app.last_lsp_content_version = 0;
                    }
                }
            }
        }

        crate::launch_log::step("workspace and session restored");

        app.terminals.push(Terminal::new(
            &shell_override,
            app.workspace_path.as_deref(),
        ));

        if !app.config.tour_seen {
            app.tour.start();
        }

        // Debug builds live in target/ — never self-update those automatically.
        if app.config.check_updates && !cfg!(debug_assertions) {
            let skipped = app.config.skipped_update_version.clone();
            app.updater.check(false, skipped.as_deref(), &cc.egui_ctx);
        }

        app
    }

    /// Open the databases in storingUnicorns: start it when installed, else
    /// offer its download page.
    pub fn open_databases(&mut self) {
        match crate::storing::locate() {
            Some(install) => match crate::storing::launch(&install) {
                Ok(()) => self.toast("Opening storingUnicorns…"),
                Err(e) => self.toast(format!("Could not start storingUnicorns: {e}")),
            },
            None => self.storing_install_prompt = true,
        }
    }

    /// Close the tabs `scope` covers around `anchor` (the active tab when
    /// `None`). Tabs with unsaved changes stay open, so nothing is lost; a
    /// toast says how many.
    pub fn close_tabs(&mut self, scope: CloseScope, anchor: Option<usize>) {
        let active_before = self.tab_manager.active_tab;
        let mut kept = 0;
        for id in self.tab_manager.ids_in_scope(scope, anchor) {
            let modified = self
                .tab_manager
                .tabs
                .iter()
                .any(|t| t.id == id && t.is_modified);
            if modified {
                kept += 1;
            } else {
                self.tab_manager.close(id);
            }
        }
        if self.tab_manager.active_tab != active_before {
            // The tab the menu was opened on takes over when it is still open.
            if let Some(a) = anchor.filter(|a| self.tab_manager.tabs.iter().any(|t| t.id == *a)) {
                self.tab_manager.active_tab = Some(a);
            }
            self.load_active_tab();
        }
        if kept > 0 {
            let s = if kept == 1 { "" } else { "s" };
            self.toast(format!("{kept} tab{s} with unsaved changes kept open"));
        }
    }

    /// Show the panel the current tour step points at.
    fn show_tour_target(&mut self) {
        use crate::ui::tour::Target;
        match self.tour.target() {
            Some(Target::Explorer) => {
                self.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Explorer;
            }
            Some(Target::Extensions) => {
                self.show_sidebar = true;
                self.sidebar_tab = SidebarTab::Extensions;
            }
            Some(Target::Terminal) => self.show_terminal = true,
            _ => {}
        }
    }

    /// The tour was finished or skipped: don't show it again on startup.
    fn end_tour(&mut self) {
        if !self.config.tour_seen {
            self.config.tour_seen = true;
            self.config.save();
        }
    }

    /// Show or hide the files `.gitignore` excludes in the explorer (shown
    /// dimmed), and remember the choice.
    pub fn toggle_gitignored(&mut self) {
        self.config.editor.show_gitignored = !self.config.editor.show_gitignored;
        self.config.save();
        self.file_tree.show_gitignored = self.config.editor.show_gitignored;
        self.file_tree.reload_children();
    }

    pub fn toast(&mut self, message: impl Into<String>) {
        self.toasts.push(crate::ui::widgets::Toast {
            message: message.into(),
            born: std::time::Instant::now(),
        });
    }

    /// Run what extension module panels asked for (see `extension::ui_host`).
    fn run_extension_actions(&mut self, ctx: &egui::Context) {
        use crate::extension::manifest::PanelLocation;
        use crate::extension::ui_host::Action;
        for action in self.ext_ui.take_actions() {
            match action {
                Action::Toast { text } => self.toast(text),
                Action::Terminal { command } => {
                    let mut term = crate::terminal::Terminal::new(
                        &self.config.shell,
                        self.workspace_path.as_deref(),
                    );
                    // `\r` is Enter for every shell (a bare `\n` does not submit
                    // in PowerShell).
                    term.send_input(&format!("{command}\r"));
                    self.terminals.push(term);
                    self.active_terminal = self.terminals.len() - 1;
                    self.show_terminal = true;
                    if self.terminal_height < 150.0 {
                        self.terminal_height = 250.0;
                    }
                }
                Action::OpenPanel { panel } => {
                    let spec = self
                        .plugin_manager
                        .ui_panels()
                        .into_iter()
                        .find(|p| p.id == panel);
                    match spec {
                        Some(p) if p.location == PanelLocation::Page => {
                            self.tab_manager.open_page(&p.id, &p.title);
                        }
                        Some(p) => {
                            self.show_sidebar = true;
                            self.sidebar_tab = crate::ui::layout::SidebarTab::Module(p.id);
                        }
                        None => log::warn!("open_panel: unknown panel {panel}"),
                    }
                }
                Action::OpenUrl { url } => ctx.open_url(egui::OpenUrl::new_tab(url)),
                Action::OpenFile { path } => {
                    let path = PathBuf::from(path);
                    let path = match &self.workspace_path {
                        Some(ws) if path.is_relative() => ws.join(path),
                        _ => path,
                    };
                    self.open_file(path);
                }
                Action::Unknown => {}
            }
        }
    }
}

impl eframe::App for CodingUnicorns {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_session();
        // Debug adapters (and the programs they run) must not outlive us.
        self.dap.shutdown();
        // Before any relaunch: the new process must not forward its path back to us.
        if let Some(server) = &self.single_instance {
            server.release();
        }
        if let Some(action) = self.updater.exit_action.take() {
            crate::updater::run_exit_action(&action, self.workspace_path.as_deref());
        }
    }

    /// Before each `ui`, and alone while the window is minimized or hidden
    /// (eframe then draws nothing): what must happen even then.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Handle window close request — warn about unsaved files
        let close_requested = ctx.input(|i| i.viewport().close_requested());
        let any_unsaved =
            self.tab_manager.tabs.iter().any(|t| t.is_modified) || self.pane2_modified();
        if close_requested && any_unsaved && !self.confirmed_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.show_close_warning = true;
            // Closed from the taskbar while minimized: show the warning.
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        // Paths sent by another launch: they bring a minimized window up.
        self.open_forwarded_paths(ctx);
        // Files changed on disk are reloaded even while the window is hidden.
        self.poll_file_watch(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        crate::launch_log::first_frame();
        self.update_updater(ctx);

        if self.tour.handle_keys(ctx) {
            self.end_tour();
        }
        self.show_tour_target();

        // App-quit unsaved-changes dialog
        if self.show_close_warning {
            // (save all, quit without saving, cancel)
            let (mut save, mut discard, mut cancel) = (false, false, false);
            let dialog = unicorns_ui::Dialog::new("quit_unsaved", "Unsaved changes")
                .icon(egui_phosphor::regular::WARNING)
                .subtitle("Some files are not saved")
                .show(ctx, |ui| {
                    ui.label("Save them before quitting?");
                    unicorns_ui::dialog::buttons(ui, |ui| {
                        save =
                            unicorns_ui::kit::primary_button(ui, "Save All & Quit", true).clicked();
                        discard = unicorns_ui::kit::danger_button(ui, "Quit Without Saving", true)
                            .clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
            if save {
                self.show_close_warning = false;
                // A file changed on disk raises the overwrite prompt instead.
                if self.save_editor_guarded(true) && self.save_parked_docs() && self.save_pane2() {
                    self.confirmed_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            } else if discard {
                self.confirmed_close = true;
                self.show_close_warning = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if cancel || dialog.dismissed {
                self.show_close_warning = false;
                // A "Restart now" from the updater shouldn't relaunch on a later
                // quit; a staged MSI is still applied then, just without relaunch.
                use crate::updater::ExitAction;
                self.updater.exit_action = match self.updater.exit_action.take() {
                    Some(ExitAction::Relaunch) => None,
                    Some(ExitAction::RunMsiThenRelaunch(msi)) => Some(ExitAction::RunMsi(msi)),
                    other => other,
                };
            }
        }

        // Close-tab unsaved-changes dialog (Ctrl+W, or × / middle-click on a tab)
        if self.close_tab_id_pending.is_none() {
            self.close_tab_id_pending = self.tab_manager.close_request.take();
        }
        if let Some(pending_id) = self.close_tab_id_pending {
            let tab_title = self
                .tab_manager
                .tabs
                .iter()
                .find(|t| t.id == pending_id)
                .map(|t| t.title.clone())
                .unwrap_or_default();
            let (mut save, mut discard, mut cancel) = (false, false, false);
            let dialog = unicorns_ui::Dialog::new("close_tab_unsaved", "Close tab")
                .icon(egui_phosphor::regular::WARNING)
                .subtitle(&tab_title)
                .show(ctx, |ui| {
                    ui.label(format!("\"{tab_title}\" has unsaved changes."));
                    unicorns_ui::dialog::buttons(ui, |ui| {
                        save = unicorns_ui::kit::primary_button(ui, "Save & Close", true).clicked();
                        discard =
                            unicorns_ui::kit::danger_button(ui, "Discard & Close", true).clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
            if save {
                self.close_tab_id_pending = None;
                if self.save_tab(pending_id) {
                    self.tab_manager.close(pending_id);
                    self.load_active_tab();
                }
            } else if discard {
                self.close_tab_id_pending = None;
                self.discard_tab(pending_id);
            } else if cancel || dialog.dismissed {
                self.close_tab_id_pending = None;
            }
        }

        // All global shortcuts in one ctx.input() call to avoid double-read
        let (
            want_open_folder,
            want_open_file,
            want_new,
            want_palette,
            want_terminal,
            want_sidebar,
            want_help,
            want_settings,
            want_search,
            want_close_tab,
            want_close_all_tabs,
            want_run,
            want_debug_f5,
            want_breakpoint_f9,
            want_step_over_f10,
            want_step_in_f11,
            want_step_out_shift_f11,
            want_goto_def,
            want_nav_back,
            want_nav_forward,
            want_split,
        ) = ctx.input(|i| {
            let mac_editor_word_keys =
                cfg!(target_os = "macos") && self.editor.has_focus && i.modifiers.alt;
            (
                self.config.keybindings.open_folder.matches(i),
                self.config.keybindings.open_file.matches(i),
                self.config.keybindings.new_file.matches(i),
                self.config.keybindings.command_palette.matches(i),
                self.config.keybindings.toggle_terminal.matches(i),
                self.config.keybindings.toggle_sidebar.matches(i),
                self.config.keybindings.shortcuts_help.matches(i),
                self.config.keybindings.settings.matches(i),
                self.config.keybindings.format_document.matches(i),
                self.config.keybindings.close_tab.matches(i),
                self.config.keybindings.close_all_tabs.matches(i),
                // F5 without shift = run (existing) or debug continue
                self.config.keybindings.debug_start.matches(i) && !i.modifiers.shift,
                // F5 = debug start/continue
                self.config.keybindings.debug_start.matches(i),
                // F9 = toggle breakpoint
                self.config.keybindings.debug_toggle_breakpoint.matches(i),
                // F10 = step over
                self.config.keybindings.debug_step_over.matches(i),
                // F11 = step in
                self.config.keybindings.debug_step_into.matches(i),
                // Shift+F11 = step out
                self.config.keybindings.debug_step_out.matches(i),
                // F12 = go to definition
                self.config.keybindings.goto_definition.matches(i),
                // Alt+Left = navigate back (on macOS, Option+arrows in the
                // editor move by word instead)
                self.config.keybindings.navigate_back.matches(i) && !mac_editor_word_keys,
                // Alt+Right = navigate forward
                self.config.keybindings.navigate_forward.matches(i) && !mac_editor_word_keys,
                // Ctrl+\ = toggle split editor
                self.config.keybindings.toggle_split.matches(i),
            )
        });

        // App-command shortcuts owned by the central registry. These chords were
        // previously hardcoded raw; the registry is now their single source.
        // (Commands driven by `config.keybindings` are handled above and must NOT
        // be registered/routed here, or they would toggle twice.)
        let registry_cmd = ctx.input(|i| self.keybinds.triggered(i).map(|s| s.to_string()));
        if let Some(cmd) = registry_cmd {
            match cmd.as_str() {
                "toggle_claude" => self.show_claude = !self.show_claude,
                "command_palette_commands" => self.command_palette.toggle_commands(),
                "toggle_md_preview" => self.show_md_preview = !self.show_md_preview,
                "toggle_problems" => self.problems_panel.open = !self.problems_panel.open,
                "workspace_symbols" => self.command_palette.open_with("#"),
                _ => {}
            }
        }

        if want_open_folder {
            self.folder_pending = Some(self.trigger_open_folder());
        }
        if want_open_file {
            self.file_pending = Some(self.trigger_open_file());
        }
        if want_new {
            self.open_new_file();
        }
        if want_palette {
            self.command_palette.toggle();
        }
        if want_terminal {
            self.show_terminal = !self.show_terminal;
        }
        if want_sidebar {
            self.show_sidebar = !self.show_sidebar;
        }
        if want_help {
            self.shortcuts_help.toggle();
        }
        if want_settings {
            self.settings_panel.toggle();
        }
        if want_search {
            self.show_sidebar = true;
            self.sidebar_tab = SidebarTab::Search;
            let selection = self.editor.selected_text();
            self.workspace_search
                .open_with_selection(selection, self.workspace_path.as_deref());
        }
        if want_run {
            self.run_active_config();
        }
        // ── DAP keybindings ──────────────────────────────────────────────────
        if want_breakpoint_f9 {
            self.toggle_breakpoint_at_cursor();
        }
        if want_debug_f5 {
            if self.dap.is_paused() {
                if let Some(tid) = self.dap.paused_thread_id() {
                    if let Some(sess) = self.dap.active_mut() {
                        sess.continue_execution(tid);
                    }
                }
            } else if self.dap.can_start() {
                self.start_debug_session();
            }
        }
        if want_step_over_f10 {
            if let Some(tid) = self.dap.paused_thread_id() {
                if let Some(sess) = self.dap.active_mut() {
                    sess.next_step(tid);
                }
            }
        }
        if want_step_in_f11 {
            if let Some(tid) = self.dap.paused_thread_id() {
                if let Some(sess) = self.dap.active_mut() {
                    sess.step_in(tid);
                }
            }
        }
        if want_step_out_shift_f11 {
            if let Some(tid) = self.dap.paused_thread_id() {
                if let Some(sess) = self.dap.active_mut() {
                    sess.step_out(tid);
                }
            }
        }
        // F12 = go to definition
        if want_goto_def {
            if let Some(word) = self.editor.current_word_full_pub() {
                self.handle_go_to_definition(&word);
            }
        }
        // Alt+Left = navigate back
        if want_nav_back {
            self.navigate_back();
        }
        // Alt+Right = navigate forward
        if want_nav_forward {
            if let Some(entry) = self.nav_history.go_forward() {
                self.open_file_at_line(entry.path, entry.row);
            }
        }
        // Ctrl+\ = toggle split editor
        if want_split {
            self.toggle_split();
        }
        // Poll the DAP session every frame; adapter events arrive without
        // any input, so keep frames coming while a session is active.
        self.dap.poll();
        self.serve_debug_lsp_commands();
        if self.dap.is_active() || self.dap.is_preparing() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if want_close_all_tabs {
            self.close_tabs(CloseScope::All, None);
        }
        if want_close_tab && self.close_tab_id_pending.is_none() {
            if let Some(id) = self.tab_manager.active_tab {
                let is_modified = self
                    .tab_manager
                    .tabs
                    .iter()
                    .find(|t| t.id == id)
                    .map(|t| t.is_modified)
                    .unwrap_or(false);
                if is_modified {
                    self.close_tab_id_pending = Some(id);
                } else {
                    self.tab_manager.close(id);
                    self.load_active_tab();
                }
            }
        }

        // Poll all LSP clients for incoming messages (also drives auto-restart).
        self.poll_lsp_downloads(ctx);
        let (lsp_responses, reconnected_exts) = self.lsp.poll_all();
        self.expire_lsp_requests(&reconnected_exts);
        self.sync_problems();
        // Keep updating the "LSP loading…" status while a server is busy.
        if self.lsp.any_busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // A server being (re)connected or waited for needs frames to retry and be noticed.
        if self.lsp.any_pending() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        // Re-open the current file on any reconnected LSP server so it receives diagnostics.
        if !reconnected_exts.is_empty() {
            if let Some(ref path) = self.editor.current_path.clone() {
                let ext = crate::language::language_key(path).unwrap_or_default();
                if reconnected_exts.contains(&ext) && !self.editor.large_file {
                    let uri = crate::lsp::client::path_to_uri(path);
                    let content = self.editor.buffer.to_string();
                    let lang_id = self.extension_registry.lsp_language_id(&ext);
                    if let Some(client) = self.lsp.get_mut(&ext) {
                        client.did_open(&uri, &lang_id, &content);
                    }
                }
            }
        }
        for (ext, msgs) in lsp_responses {
            for (id, response) in msgs {
                if self.handle_debug_lsp_response(&ext, id, &response)
                    || self.handle_palette_lsp_response(&ext, id, &response)
                {
                    continue;
                }
                if lsp_ops::PendingLsp::answers(&self.pending_hover_id, &ext, id) {
                    self.lsp_hover_result = LspClient::parse_hover(&response);
                    self.pending_hover_id = None;
                } else if lsp_ops::PendingLsp::answers(&self.pending_definition_id, &ext, id) {
                    self.pending_definition_id = None;
                    if let Some((path, line)) = LspClient::parse_definition(&response) {
                        if let Some(current_path) = self.editor.current_path.clone() {
                            let (row, col) = self.editor.cursor.position();
                            self.nav_history.push(current_path, row, col);
                        }
                        self.open_file_at_line(path, line as usize);
                    }
                } else if lsp_ops::PendingLsp::answers(&self.pending_completion_id, &ext, id) {
                    let items = LspClient::parse_completions(&response);
                    if !items.is_empty() {
                        let suggestions = items
                            .into_iter()
                            .map(|i| crate::editor::autocomplete::Suggestion {
                                label: i.label.clone(),
                                kind: Some(i.kind.clone()),
                                detail: i.detail.clone(),
                                lsp: Some(Box::new(i)),
                                ..Default::default()
                            })
                            .collect();
                        self.editor.autocomplete.set_lsp_suggestions(suggestions);
                    }
                    self.pending_completion_id = None;
                } else if lsp_ops::PendingLsp::answers(&self.pending_symbols_id, &ext, id) {
                    self.outline_symbols = LspClient::parse_document_symbols(&response);
                    self.pending_symbols_id = None;
                } else if lsp_ops::PendingLsp::answers(&self.pending_references_id, &ext, id) {
                    let refs = LspClient::parse_references(&response);
                    self.references_result = refs
                        .into_iter()
                        .map(|(path, line)| {
                            let preview = std::fs::read_to_string(&path)
                                .ok()
                                .and_then(|s| {
                                    s.lines().nth(line as usize).map(|l| l.trim().to_string())
                                })
                                .unwrap_or_default();
                            (path, line, preview)
                        })
                        .collect();
                    self.show_references = !self.references_result.is_empty();
                    self.pending_references_id = None;
                } else if Some(id) == self.rename_pending_id {
                    let edits = LspClient::apply_rename(&response);
                    if !edits.is_empty() {
                        self.apply_workspace_edit(edits);
                    }
                    self.rename_pending_id = None;
                } else if lsp_ops::PendingLsp::answers(&self.pending_code_actions_id, &ext, id) {
                    self.code_actions = LspClient::parse_code_actions(&response);
                    self.pending_code_actions_id = None;
                    // Only pop the menu when the user explicitly asked (Ctrl+.), never on its own.
                    if self.code_actions_show_pending {
                        if self.code_actions.is_empty() {
                            self.toast("No quick fix or refactoring here.");
                        } else {
                            self.show_code_actions_menu = true;
                        }
                    }
                    self.code_actions_show_pending = false;
                } else if lsp_ops::PendingLsp::answers(&self.pending_signature_id, &ext, id) {
                    self.editor.signature_help_text = LspClient::parse_signature_help(&response);
                    self.pending_signature_id = None;
                    self.editor.signature_help_request_pending = false;
                } else if lsp_ops::PendingLsp::answers(&self.pending_format_id, &ext, id) {
                    self.pending_format_id = None;
                    let edits = LspClient::parse_text_edits(&response);
                    self.editor.apply_text_edits(edits);
                } else if lsp_ops::PendingLsp::answers(&self.pending_resolve_id, &ext, id) {
                    self.pending_resolve_id = None;
                    let edits = LspClient::parse_resolved_completion(&response);
                    self.editor.apply_text_edits(edits);
                }
            }
        }

        // Trigger an LSP hover request if the editor signals one is needed.
        if self.editor.hover_lsp_request_pending && self.pending_hover_id.is_none() {
            if let Some(path) = self.editor.current_path.clone() {
                let row = self.editor.hover_row;
                let col = self.editor.hover_col;
                self.pending_hover_id = self.lsp_hover(&path, row, col);
                if self.pending_hover_id.is_none() {
                    // No LSP client for this file — don't retry every frame.
                    self.editor.hover_lsp_request_pending = false;
                }
            }
        }

        // Send didChange to LSP when the buffer was modified.
        if self.editor.content_version != self.last_lsp_content_version {
            let large = self.editor.large_file;
            if let Some(path) = self.editor.current_path.clone().filter(|_| !large) {
                let content = self.editor.buffer.to_string();
                let version = self.editor.content_version;
                self.notify_lsp_change(&path, &content, version);
                self.last_lsp_content_version = version;
            }
        }
        // After didChange, so the server has the text that was written.
        if self.editor.save_count != self.last_lsp_save_count {
            self.last_lsp_save_count = self.editor.save_count;
            if let Some(path) = self.editor.current_path.clone() {
                self.notify_lsp_saved(&path);
            }
        }
        // A completion that brings its `use`: add it, or ask the server for it.
        if let Some(item) = self.editor.accepted_completion.take() {
            self.complete_additional_edits(item);
        }

        // Update diagnostics for the current file.
        if let Some(path) = self.editor.current_path.clone() {
            if let Some(ext) = crate::language::language_key(&path).as_deref() {
                let uri = crate::lsp::client::path_to_uri(&path);
                if let Some(client) = self.lsp.get(ext) {
                    self.editor.diagnostics = client.get_diagnostics(&uri);
                }
            }
        }

        // Handle Ctrl+Space LSP completion request from the editor.
        if self.editor.completion_request_pending {
            self.editor.completion_request_pending = false;
            let mut lsp_sent = false;
            if let Some(path) = self.editor.current_path.clone() {
                let row = self.editor.completion_trigger_row;
                let col = self.editor.completion_trigger_col;
                if let Some(ext) = crate::language::language_key(&path).as_deref() {
                    if let Some(client) = self.lsp.get_mut(ext) {
                        if client.is_connected {
                            let uri = crate::lsp::client::path_to_uri(&path);
                            self.pending_completion_id = Some(lsp_ops::PendingLsp::new(
                                ext,
                                client.request_completions(&uri, row as u32, col as u32),
                            ));
                            lsp_sent = true;
                        }
                    }
                }
            }
            // No LSP server connected for this file type — fall back to the local
            // buffer-word + keyword autocomplete so Ctrl+Space still assists typing.
            if !lsp_sent {
                self.editor.trigger_local_completion();
            }
        }

        // Trigger document symbol request for outline panel.
        if let Some(path) = self.editor.current_path.clone() {
            if let Some(ext) = crate::language::language_key(&path).as_deref() {
                let supported = matches!(ext, "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go");
                if supported && self.pending_symbols_id.is_none() {
                    let version_changed = self.editor.content_version != self.outline_last_version;
                    let time_elapsed = self
                        .outline_last_request
                        .map(|t| t.elapsed() > std::time::Duration::from_secs(2))
                        .unwrap_or(true);
                    if version_changed || time_elapsed {
                        if let Some(client) = self.lsp.get_mut(ext) {
                            if client.is_connected {
                                let uri = crate::lsp::client::path_to_uri(&path);
                                self.pending_symbols_id = Some(lsp_ops::PendingLsp::new(
                                    ext,
                                    client.request_document_symbols(&uri),
                                ));
                                self.outline_last_version = self.editor.content_version;
                                self.outline_last_request = Some(std::time::Instant::now());
                            }
                        }
                    }
                }
            }
        }

        // Trigger LSP formatting request.
        if self.editor.format_request_pending && self.pending_format_id.is_none() {
            self.editor.format_request_pending = false;
            if let Some(path) = self.editor.current_path.clone() {
                if let Some(ext) = crate::language::language_key(&path).as_deref() {
                    if let Some(client) = self.lsp.get_mut(ext) {
                        if client.is_connected {
                            let uri = crate::lsp::client::path_to_uri(&path);
                            let tab_size = self.editor.detected_indent_size as u32;
                            let insert_spaces = self.editor.detected_indent_spaces;
                            self.pending_format_id = Some(lsp_ops::PendingLsp::new(
                                ext,
                                client.request_formatting(&uri, tab_size, insert_spaces),
                            ));
                            self.toast("Formatted");
                        }
                    }
                }
            }
        }

        // Trigger signature help request from editor.
        if self.editor.signature_help_request_pending && self.pending_signature_id.is_none() {
            if let Some(path) = self.editor.current_path.clone() {
                if let Some(ext) = crate::language::language_key(&path).as_deref() {
                    if let Some(client) = self.lsp.get_mut(ext) {
                        if client.is_connected {
                            let uri = crate::lsp::client::path_to_uri(&path);
                            let row = self.editor.signature_help_row;
                            let col = self.editor.signature_help_col;
                            self.pending_signature_id = Some(lsp_ops::PendingLsp::new(
                                ext,
                                client.request_signature_help(&uri, row, col),
                            ));
                            self.editor.signature_help_request_pending = false;
                        }
                    }
                }
            }
        }

        // Blame of the file (gutter and the caret's line), in the background.
        self.update_blame(ctx);

        // Global shortcuts for new features.
        let (want_find_refs, want_rename, want_code_actions, want_blame) = ctx.input(|i| {
            (
                self.config.keybindings.find_references.matches(i),
                self.config.keybindings.rename_symbol.matches(i),
                self.config.keybindings.code_actions.matches(i),
                self.config.keybindings.toggle_blame.matches(i),
            )
        });
        if want_find_refs {
            self.request_find_references();
        }
        if want_rename {
            self.start_rename();
        }
        if want_code_actions {
            // Explicit request (Ctrl+.): fetch fresh actions; the menu opens when they arrive.
            self.code_actions_show_pending = true;
            self.request_code_actions_at_cursor();
        }
        if want_blame {
            self.editor.show_blame = !self.editor.show_blame;
        }

        // Rename dialog
        if self.rename_dialog_open {
            let mut confirmed = false;
            let mut cancelled = false;
            egui::Window::new("Rename Symbol")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("New name:");
                    let resp = ui.text_edit_singleline(&mut self.rename_new_name);
                    resp.request_focus();
                    ui.horizontal(|ui| {
                        if ui.button("Rename").clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                        {
                            confirmed = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancelled = true;
                        }
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancelled = true;
                    }
                });
            if confirmed && !self.rename_new_name.is_empty() {
                self.rename_dialog_open = false;
                if !self.current_lsp_connected() {
                    self.toast("Can't rename: the language server is no longer running");
                }
                if let Some(path) = self.editor.current_path.clone() {
                    let (row, col) = self.editor.cursor.position();
                    if let Some(ext) = crate::language::language_key(&path).as_deref() {
                        if let Some(client) = self.lsp.get_mut(ext) {
                            if client.is_connected {
                                let uri = crate::lsp::client::path_to_uri(&path);
                                let name = self.rename_new_name.clone();
                                self.rename_pending_id = Some(
                                    client.request_rename(&uri, row as u32, col as u32, &name),
                                );
                            }
                        }
                    }
                }
            }
            if cancelled {
                self.rename_dialog_open = false;
            }
        }

        // Code actions menu
        if self.show_code_actions_menu && !self.code_actions.is_empty() {
            let actions = self.code_actions.clone();
            let mut close = false;
            let mut chosen = None;
            egui::Window::new("Code Actions")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    for (i, action) in actions.iter().enumerate() {
                        // The server's preferred fix (listed first) is marked.
                        let title = if action.is_preferred {
                            format!("★ {}", action.title)
                        } else {
                            action.title.clone()
                        };
                        if ui.button(title).clicked() {
                            chosen = Some(i);
                        }
                    }
                    // Enter takes the first one (consumed: the editor drawn
                    // after this must not get a newline).
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                        chosen = chosen.or(Some(0));
                    }
                    if ui.button("Cancel").clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        close = true;
                    }
                });
            if let Some(action) = chosen.and_then(|i| actions.into_iter().nth(i)) {
                self.apply_code_action(action);
                close = true;
            }
            if close {
                self.show_code_actions_menu = false;
            }
        }

        self.tick_file_watch(ctx);
        self.tick_pane2(ctx);
        // Branch / ahead-behind / changed files, kept current without a
        // manual refresh (cheap when nothing changed: see `git::watch`).
        let now = std::time::Instant::now();
        self.git_status.refresh_if_changed(now);
        if let Some(delay) = self.git_status.refresh_pending_in(now) {
            ctx.request_repaint_after(delay);
        }
        // A push / pull / fetch finishing while the Git panel is hidden.
        if let Some(op) = self.git_status.poll_remote() {
            if let Some(err) = self.git_status.last_error.clone() {
                self.toast(format!("{op:?} failed: {err}"));
            }
        } else if self.git_status.remote_busy().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        crate::ui::layout::render(self, ui);
        if let Some((scope, anchor)) = self.tab_manager.bulk_close.take() {
            self.close_tabs(scope, Some(anchor));
        }
        self.pane2_bulk_close();
        self.drop_closed_pr_views();
        self.run_extension_actions(ctx);
        self.apply_gutter_breakpoint_clicks();
        self.tick_session();

        // Handle pending extension uninstall: unload plugin DLL first, then delete files.
        if let Some(id) = self.extensions_panel.pending_uninstall.take() {
            let remove_deps =
                std::mem::take(&mut self.extensions_panel.pending_uninstall_remove_deps);
            // Collect what we need from the manifest before the registry entry is
            // removed: the languages (to unload the plugin) and, if requested, the
            // dependencies (to uninstall the LSP server + tooling it pulled in).
            let (exts, deps) = {
                let installed = self
                    .extension_registry
                    .installed
                    .iter()
                    .find(|e| e.manifest.extension.id == id);
                let exts = installed
                    .map(|e| e.manifest.capabilities.languages.clone())
                    .unwrap_or_default();
                let deps = if remove_deps {
                    installed.map(|e| e.manifest.dependencies.clone())
                } else {
                    None
                };
                (exts, deps)
            };
            // Drop the plugin (releases the DLL lock on Windows).
            self.plugin_manager.unload_extension(&id, &exts);
            // Remove external dependencies off the UI thread — npm/pip/dotnet
            // uninstall can take several seconds.
            if let Some(deps) = deps {
                std::thread::spawn(move || {
                    for e in crate::extension::installer::uninstall_deps(&deps) {
                        log::warn!("Dependency uninstall: {e}");
                    }
                });
            }
            // Now safe to delete the files.
            match self.extension_registry.uninstall(&id) {
                Ok(()) => self.toast(format!("Uninstalled {id}")),
                Err(e) => {
                    log::error!("Uninstall failed: {e}");
                    self.toast(format!("Could not uninstall {id}: {e}"));
                }
            }
            self.extensions_panel.plugins_changed = true;
        }

        // Registry installs/updates: drop the loaded plugin first so its DLL can
        // be replaced; the download starts on the next frame.
        for (id, languages) in self
            .extensions_panel
            .registry_browser
            .take_unload_requests()
        {
            self.plugin_manager.unload_extension(&id, &languages);
        }

        // Reload LSP + plugins when a module installation just completed.
        if self.extensions_panel.plugins_changed {
            self.extensions_panel.plugins_changed = false;
            self.extension_registry.load_installed();
            self.extension_registry.publish_file_names();
            self.ext_ui.reset();
            // Re-register all installed FFI language plugins.
            for ext in &self.extension_registry.installed {
                if let Some(lib_path) = &ext.lib_path {
                    if let Ok(plugin) =
                        crate::extension::ffi_plugin::FfiLangPlugin::load(lib_path, &ext.manifest)
                    {
                        self.plugin_manager.register(Box::new(plugin));
                    }
                }
            }
            // Drop the views of modules that are gone.
            let panels: Vec<String> = self
                .plugin_manager
                .ui_panels()
                .into_iter()
                .map(|p| p.id)
                .collect();
            self.tab_manager.retain_pages(&panels);
            if let crate::ui::layout::SidebarTab::Module(id) = &self.sidebar_tab {
                if !panels.contains(id) {
                    self.sidebar_tab = crate::ui::layout::SidebarTab::Extensions;
                }
            }
            // Ensure the LSP for the currently open file is started with the new plugins.
            if let Some(path) = self.editor.current_path.clone() {
                self.ensure_lsp_for_file(&path);
            }
        }

        // Handle Ctrl+click go-to-definition request emitted by the editor.
        if let Some(word) = self.editor.go_to_definition_request.take() {
            self.handle_go_to_definition(&word);
        }
        if let Some((path, line)) = self.editor.go_to_location_request.take() {
            self.push_nav_and_goto(path, line);
        }

        // Run plugins and collect their status text — only when what they see
        // changed: the context holds a copy of the whole buffer, which plugins
        // then scan (word count), far too costly to redo every frame.
        let plugin_key = PluginInputKey {
            content_version: self.editor.content_version,
            path: self.editor.current_path.clone(),
            cursor: (self.editor.cursor.row, self.editor.cursor.col),
            is_modified: self.editor.is_modified,
            hovered_word: self.editor.hovered_word().map(str::to_string),
        };
        if self.last_plugin_input.as_ref() != Some(&plugin_key) {
            let buffer_text = self.editor.buffer.to_string();
            let filename = self.editor.current_path.as_ref().and_then(|p| p.to_str());
            let plugin_ctx = PluginContext {
                buffer_text: &buffer_text,
                filename,
                cursor_row: self.editor.cursor.row,
                cursor_col: self.editor.cursor.col,
                is_modified: self.editor.is_modified,
                hovered_word: self.editor.hovered_word(),
            };
            let responses = self.plugin_manager.update_all(&plugin_ctx);
            self.plugin_status = responses
                .into_iter()
                .filter_map(|r| r.status_text)
                .next_back();
            self.last_plugin_input = Some(plugin_key);
        }

        if self.command_palette.is_open() {
            let (opened_file, cmd) = self.command_palette.show(
                ctx,
                &mut self.file_tree,
                &mut self.workspace_path,
                self.palette,
            );
            if let Some(path) = opened_file {
                self.open_file(path);
            }
            self.drive_palette_symbols(ctx);
            if let Some(cmd) = cmd {
                use crate::ui::palette::PaletteCommand;
                self.config.push_recent_command(cmd.label());
                self.config.save();
                self.command_palette.recent_commands = self.config.recent_commands.clone();
                match cmd {
                    PaletteCommand::ToggleTerminal => self.show_terminal = !self.show_terminal,
                    PaletteCommand::ToggleClaude => self.show_claude = !self.show_claude,
                    PaletteCommand::ToggleSidebar => self.show_sidebar = !self.show_sidebar,
                    PaletteCommand::ToggleGitignored => self.toggle_gitignored(),
                    PaletteCommand::OpenDatabases => self.open_databases(),
                    PaletteCommand::WelcomeTour => self.tour.start(),
                    PaletteCommand::ReportIssue => self.report_dialog.open(),
                    PaletteCommand::CloseAllTabs => self.close_tabs(CloseScope::All, None),
                    PaletteCommand::CloseOtherTabs => self.close_tabs(CloseScope::Others, None),
                    PaletteCommand::CloseSavedTabs => self.close_tabs(CloseScope::Saved, None),
                    PaletteCommand::GoToLine => self.editor.show_goto_line = true,
                    PaletteCommand::SaveFile => {
                        if self.save_editor_guarded(true) {
                            self.toast("Saved");
                        }
                    }
                    PaletteCommand::NewFile => self.open_new_file(),
                    PaletteCommand::OpenFolder => {
                        self.folder_pending = Some(self.trigger_open_folder());
                    }
                    PaletteCommand::OpenSettings => {
                        self.tab_manager.open_settings();
                        self.settings_panel.open = true;
                    }
                    PaletteCommand::Find => self.editor.open_find(false),
                    PaletteCommand::FindReplace => self.editor.open_find(true),
                    PaletteCommand::RestartLsp => {
                        self.lsp.restart_all();
                        self.lsp_downloads.clear_failed();
                        // Re-start LSP for the current file if an extension provides one
                        if let Some(path) = self.editor.current_path.clone() {
                            self.ensure_lsp_for_file(&path);
                        }
                        self.toast("LSP restarted");
                    }
                    PaletteCommand::ShowProblems => self.problems_panel.open = true,
                    PaletteCommand::GoToWorkspaceSymbol => self.command_palette.open_with("#"),
                    PaletteCommand::GoToFileSymbol => self.command_palette.open_with("@"),
                    PaletteCommand::ToggleSplit => self.toggle_split(),
                    PaletteCommand::CheckForUpdates => {
                        if matches!(self.updater.state, crate::updater::UpdateState::Ready(_)) {
                            self.updater.dismissed = false;
                        } else {
                            self.toast("Checking for updates…");
                            self.updater.check(true, None, ctx);
                        }
                    }
                }
            }
        }

        self.shortcuts_help.show(ctx, &self.config.keybindings);

        let report_url = self.config.report_url.clone();
        if let Some(msg) = self.report_dialog.show(ctx, self.palette, &report_url) {
            self.toast(msg);
        }

        if self
            .tour
            .show(ctx, self.palette, self.spacing, &self.config.keybindings)
        {
            self.end_tour();
        }

        if self.settings_panel.show(ctx, &mut self.config) {
            self.config.save();
        }

        // Auto-save on focus loss when enabled
        if self.config.editor.auto_save && self.editor.is_modified {
            let window_focused = ctx.input(|i| i.focused);
            if !window_focused {
                self.save_editor_guarded(false);
            }
        }

        // Module picker modal (rendered on top of everything)
        self.extensions_panel
            .show_picker_modal(ctx, &mut self.extension_registry);

        self.poll_claude(ctx);
        // No periodic repaint for the terminal: its reader thread wakes the UI
        // when output arrives (`terminal::set_output_waker`).
    }
}
