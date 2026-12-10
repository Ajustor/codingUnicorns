pub struct SettingsPanel {
    pub open: bool,
    rebinding: Option<String>,
    search_query: String,
    search_focused: bool,
    /// Cached shell list — `list_available_shells()` spawns `where`/`which`
    /// subprocesses, so it must NOT run every frame. Computed once, lazily.
    available_shells: Option<Vec<(String, String)>>,
}

impl SettingsPanel {
    pub fn new() -> Self {
        Self {
            open: false,
            rebinding: None,
            search_query: String::new(),
            search_focused: false,
            available_shells: None,
        }
    }

    pub fn toggle(&mut self) {
        self.open = !self.open;
        if !self.open {
            self.search_focused = false;
        }
    }

    /// Render settings content inline into the provided ui.
    /// Returns true if config was changed.
    pub fn show_inline(&mut self, ui: &mut egui::Ui, config: &mut crate::config::Config) -> bool {
        let mut changed = false;

        ui.add_space(10.0);

        // Search bar
        let search_resp = ui.add(
            egui::TextEdit::singleline(&mut self.search_query)
                .hint_text("Search settings...")
                .desired_width(ui.available_width()),
        );
        if !self.search_focused {
            search_resp.request_focus();
            self.search_focused = true;
        }
        ui.add_space(8.0);

        let q = self.search_query.to_lowercase();

        egui::ScrollArea::vertical().show(ui, |ui| {
            // ═══════════════════════════════════════════════════════════════
            // EDITOR
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(
                &q,
                &[
                    "font",
                    "size",
                    "tab",
                    "indent",
                    "spaces",
                    "tabs",
                    "line numbers",
                    "word wrap",
                    "auto-save",
                    "auto-close",
                    "brackets",
                    "gitignore",
                    "hidden",
                    "files",
                    "editor",
                    "minimap",
                    "overview",
                    "current line",
                    "highlight",
                    "cursor",
                    "caret",
                    "blink",
                    "blame",
                    "author",
                ],
            ) {
                section_heading(ui, "Editor");

                if setting_matches(&q, &["font", "size"]) {
                    ui.horizontal(|ui| {
                        ui.label("Font size");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let old = config.font.size;
                            ui.add(
                                egui::Slider::new(&mut config.font.size, 8.0..=32.0).suffix(" px"),
                            );
                            if config.font.size != old {
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                }

                if setting_matches(&q, &["tab", "size", "indent"]) {
                    ui.horizontal(|ui| {
                        ui.label("Tab size");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let old = config.editor.tab_size;
                            ui.add(egui::Slider::new(&mut config.editor.tab_size, 1..=8));
                            if config.editor.tab_size != old {
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                }

                if setting_matches(&q, &["insert", "spaces", "tabs"]) {
                    changed |= checkbox(
                        ui,
                        &mut config.editor.insert_spaces,
                        "Insert spaces instead of tabs",
                    );
                }

                if setting_matches(&q, &["line", "numbers"]) {
                    changed |= checkbox(ui, &mut config.editor.line_numbers, "Line numbers");
                }

                if setting_matches(&q, &["word", "wrap"]) {
                    changed |= checkbox(ui, &mut config.editor.word_wrap, "Word wrap");
                }

                if setting_matches(&q, &["auto", "save", "focus", "idle"]) {
                    changed |= checkbox(
                        ui,
                        &mut config.editor.auto_save,
                        "Auto-save (2 s after the last edit, and on focus loss)",
                    );
                }

                if setting_matches(&q, &["auto", "close", "brackets", "pairs"]) {
                    changed |= checkbox(
                        ui,
                        &mut config.editor.auto_close_brackets,
                        "Auto-close brackets and quotes",
                    );
                }

                if setting_matches(&q, &["minimap", "overview", "visualizer", "map"]) {
                    changed |= checkbox(ui, &mut config.editor.show_minimap, "Minimap");
                }

                if setting_matches(&q, &["current", "line", "highlight", "cursor"]) {
                    changed |= checkbox(
                        ui,
                        &mut config.editor.highlight_current_line,
                        "Highlight current line",
                    );
                }

                if setting_matches(&q, &["cursor", "caret", "width", "thickness"]) {
                    ui.horizontal(|ui| {
                        ui.label("Cursor width");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let old = config.editor.cursor_width;
                            ui.add(
                                egui::Slider::new(&mut config.editor.cursor_width, 1.0..=6.0)
                                    .step_by(0.5)
                                    .suffix(" px"),
                            );
                            if config.editor.cursor_width != old {
                                changed = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
                }

                if setting_matches(&q, &["cursor", "caret", "blink", "blinking"]) {
                    changed |= checkbox(ui, &mut config.editor.cursor_blink, "Blinking cursor");
                }

                if setting_matches(&q, &["inline", "blame", "author", "git", "commit"]) {
                    changed |= checkbox(ui, &mut config.editor.inline_blame, "Inline blame");
                    hint(
                        ui,
                        "Author, date and message of the last commit of the cursor's line, at its end.",
                    );
                }

                if setting_matches(&q, &["inline", "hint", "translation", "i18n"]) {
                    changed |= checkbox(ui, &mut config.editor.inline_hints, "Inline hints");
                    hint(
                        ui,
                        "Text language modules show at the end of lines, such as the translation of a key.",
                    );
                }

                if setting_matches(&q, &["gitignore", "ignored", "hidden", "files", "tree"]) {
                    changed |= checkbox(
                        ui,
                        &mut config.editor.show_gitignored,
                        "Show gitignored files",
                    );
                    hint(ui, "Display files excluded by .gitignore in the file tree.");
                }

                ui.add_space(16.0);
            }

            // ═══════════════════════════════════════════════════════════════
            // TERMINAL
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(
                &q,
                &[
                    "terminal",
                    "shell",
                    "pwsh",
                    "powershell",
                    "cmd",
                    "bash",
                    "zsh",
                ],
            ) {
                section_heading(ui, "Terminal");

                if setting_matches(
                    &q,
                    &[
                        "shell",
                        "terminal",
                        "pwsh",
                        "powershell",
                        "cmd",
                        "bash",
                        "zsh",
                    ],
                ) {
                    // Cached: avoid re-spawning `where`/`which` every frame (a major
                    // source of lag on this page when egui repaints on hover/scroll).
                    let available = self
                        .available_shells
                        .get_or_insert_with(crate::terminal::list_available_shells);
                    ui.label("Shell");
                    ui.add_space(2.0);

                    // "Auto-detect" button
                    let is_auto = config.shell.is_empty();
                    let auto_label = if is_auto {
                        "Auto-detect (current)"
                    } else {
                        "Auto-detect"
                    };
                    if ui.selectable_label(is_auto, auto_label).clicked() && !is_auto {
                        config.shell.clear();
                        changed = true;
                    }

                    // One button per detected shell
                    for (name, path) in available.iter() {
                        let is_selected = config.shell == *path;
                        let label = if is_selected {
                            format!("{name} (current)")
                        } else {
                            name.clone()
                        };
                        if ui.selectable_label(is_selected, label).clicked() && !is_selected {
                            config.shell = path.clone();
                            changed = true;
                        }
                        if ui.ctx().input(|i| i.pointer.hover_pos().is_some()) {
                            // Show full path on hover via the previous response
                        }
                    }

                    hint(
                        ui,
                        "Select a shell or choose Auto-detect. Restart the terminal to apply.",
                    );
                }

                ui.add_space(16.0);
            }

            // ═══════════════════════════════════════════════════════════════
            // UPDATES
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(&q, &["update", "version", "release", "upgrade"]) {
                section_heading(ui, "Updates");
                changed |= checkbox(ui, &mut config.check_updates, "Check for updates on startup");
                hint(
                    ui,
                    &format!(
                        "Current version: v{}. Run \"Check for Updates\" from the command palette to check now.",
                        crate::updater::Updater::current_version()
                    ),
                );
                if let Some(skipped) = config.skipped_update_version.clone() {
                    ui.horizontal(|ui| {
                        ui.label(format!("Skipped version: v{skipped}"));
                        if ui.small_button("Clear").clicked() {
                            config.skipped_update_version = None;
                            changed = true;
                        }
                    });
                }
                ui.add_space(16.0);
            }

            // ═══════════════════════════════════════════════════════════════
            // EXTENSIONS
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(&q, &["extension", "module", "registry", "plugin"]) {
                section_heading(ui, "Extensions");
                ui.label("Module registry URL");
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let w = (ui.available_width() - 70.0).max(80.0);
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut config.extensions.registry_url)
                                .hint_text("(disabled)")
                                .desired_width(w),
                        )
                        .changed();
                    let default = crate::extension::remote_registry::DEFAULT_REGISTRY_URL;
                    if ui
                        .add_enabled(
                            config.extensions.registry_url != default,
                            egui::Button::new("Reset").small(),
                        )
                        .clicked()
                    {
                        config.extensions.registry_url = default.to_string();
                        changed = true;
                    }
                });
                hint(
                    ui,
                    "Index (registry.json) browsed in the Extensions panel. Leave empty to disable the registry.",
                );
                ui.add_space(16.0);
            }

            // ═══════════════════════════════════════════════════════════════
            // GITHUB
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(&q, &["github", "token", "pull", "request", "review"]) {
                section_heading(ui, "GitHub");
                ui.label("GitHub token");
                ui.add_space(2.0);
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut config.github_token)
                            .password(true)
                            .hint_text("(GitHub CLI login)")
                            .desired_width(ui.available_width()),
                    )
                    .changed();
                hint(
                    ui,
                    "Lists the pull requests of the Git panel and reads their review comments. Leave empty to use the GitHub CLI's login (gh auth login); public repositories also work without a token. Stored in the config file.",
                );
                ui.add_space(16.0);
            }

            // ═══════════════════════════════════════════════════════════════
            // THEME
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(
                &q,
                &[
                    "theme",
                    "color",
                    "background",
                    "foreground",
                    "accent",
                    "dark",
                    "monokai",
                    "solarized",
                    "light",
                    "preset",
                    "unicorns",
                ],
            ) || preset_matches(&q)
            {
                section_heading(ui, "Theme");

                if setting_matches(
                    &q,
                    &[
                        "theme",
                        "preset",
                        "dark",
                        "monokai",
                        "solarized",
                        "light",
                        "unicorns",
                    ],
                ) || preset_matches(&q)
                {
                    changed |= theme_picker(ui, config);
                    ui.add_space(8.0);
                }

                if setting_matches(
                    &q,
                    &["color", "background", "foreground", "accent", "custom"],
                ) {
                    let shown = crate::ui::theme::ui_palette(&config.theme, ui.ctx().theme());
                    changed |= edit_colors(&mut config.theme, &shown, |theme| {
                        let mut colors_changed = false;
                        color_picker_row(ui, "Background", &mut theme.background, &mut colors_changed);
                        color_picker_row(ui, "Foreground", &mut theme.foreground, &mut colors_changed);
                        color_picker_row(ui, "Accent", &mut theme.accent, &mut colors_changed);
                        colors_changed
                    });

                    // Preview
                    ui.add_space(6.0);
                    let size = egui::vec2(ui.available_width(), 36.0);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    // The colors the theme gives (the family's for Unicorns).
                    let shown = crate::ui::theme::ui_palette(&config.theme, ui.ctx().theme());
                    let (bg, fg, ac) = (shown.bg, shown.text, shown.accent);
                    ui.painter().rect_filled(rect, 4.0, bg);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "fn main() { println!(\"hello\"); }",
                        egui::FontId::monospace(12.0),
                        fg,
                    );
                    let bar = egui::Rect::from_min_size(
                        egui::pos2(rect.min.x, rect.max.y - 3.0),
                        egui::vec2(rect.width(), 3.0),
                    );
                    ui.painter().rect_filled(bar, 0.0, ac);
                }

                ui.add_space(16.0);
            }

            // ═══════════════════════════════════════════════════════════════
            // KEYBINDINGS
            // ═══════════════════════════════════════════════════════════════
            if setting_matches(
                &q,
                &[
                    "keybinding",
                    "shortcut",
                    "key",
                    "bind",
                    "new file",
                    "open",
                    "save",
                    "close",
                    "palette",
                    "sidebar",
                    "terminal",
                    "find",
                    "replace",
                    "undo",
                    "redo",
                    "select",
                    "indent",
                    "comment",
                    "delete",
                    "duplicate",
                    "cursor",
                    "definition",
                    "navigate",
                    "references",
                    "rename",
                    "format",
                    "blame",
                    "debug",
                    "breakpoint",
                    "step",
                ],
            ) {
                section_heading(ui, "Keybindings");

                let rebinding = &mut self.rebinding;
                let kb = &mut config.keybindings;

                keybinding_group(
                    ui,
                    "General",
                    &mut [
                        ("New File", &mut kb.new_file),
                        ("Open Folder", &mut kb.open_folder),
                        ("Open File", &mut kb.open_file),
                        ("Save", &mut kb.save),
                        ("Close Tab", &mut kb.close_tab),
                        ("Close All Tabs", &mut kb.close_all_tabs),
                        ("Command Palette", &mut kb.command_palette),
                        ("Settings", &mut kb.settings),
                        ("Shortcuts Help", &mut kb.shortcuts_help),
                        ("Toggle Sidebar", &mut kb.toggle_sidebar),
                        ("Toggle Terminal", &mut kb.toggle_terminal),
                        ("Toggle Split", &mut kb.toggle_split),
                    ],
                    rebinding,
                    &mut changed,
                );

                keybinding_group(
                    ui,
                    "Editor",
                    &mut [
                        ("Find", &mut kb.find),
                        ("Find & Replace", &mut kb.find_replace),
                        ("Go to Line", &mut kb.go_to_line),
                        ("Undo", &mut kb.undo),
                        ("Redo", &mut kb.redo),
                        ("Select All", &mut kb.select_all),
                        ("Indent", &mut kb.indent),
                        ("Unindent", &mut kb.unindent),
                        ("Toggle Comment", &mut kb.toggle_comment),
                        ("Delete Line", &mut kb.delete_line),
                        ("Duplicate Line", &mut kb.duplicate_line),
                        ("Line Below", &mut kb.insert_line_below),
                        ("Line Above", &mut kb.insert_line_above),
                        ("Move Line Up", &mut kb.move_line_up),
                        ("Move Line Down", &mut kb.move_line_down),
                    ],
                    rebinding,
                    &mut changed,
                );

                keybinding_group(
                    ui,
                    "Multi-cursor",
                    &mut [
                        ("Next Occurrence", &mut kb.select_next_occurrence),
                        ("All Occurrences", &mut kb.select_all_occurrences),
                        ("Cursor Above", &mut kb.add_cursor_above),
                        ("Cursor Below", &mut kb.add_cursor_below),
                    ],
                    rebinding,
                    &mut changed,
                );

                keybinding_group(
                    ui,
                    "Navigation",
                    &mut [
                        ("Go to Definition", &mut kb.goto_definition),
                        ("Navigate Back", &mut kb.navigate_back),
                        ("Navigate Forward", &mut kb.navigate_forward),
                    ],
                    rebinding,
                    &mut changed,
                );

                keybinding_group(
                    ui,
                    "Code",
                    &mut [
                        ("Completion", &mut kb.trigger_completion),
                        ("Find References", &mut kb.find_references),
                        ("Rename Symbol", &mut kb.rename_symbol),
                        ("Code Actions", &mut kb.code_actions),
                        // Despite its (kept for saved configs) name, this binding
                        // opens the workspace search; formatting is Shift+Alt+F.
                        ("Search in Workspace", &mut kb.format_document),
                        ("Toggle Blame", &mut kb.toggle_blame),
                    ],
                    rebinding,
                    &mut changed,
                );

                keybinding_group(
                    ui,
                    "Debug",
                    &mut [
                        ("Start / Continue", &mut kb.debug_start),
                        ("Breakpoint", &mut kb.debug_toggle_breakpoint),
                        ("Step Over", &mut kb.debug_step_over),
                        ("Step Into", &mut kb.debug_step_into),
                        ("Step Out", &mut kb.debug_step_out),
                    ],
                    rebinding,
                    &mut changed,
                );

                ui.add_space(4.0);
                if ui
                    .add(egui::Button::new(
                        egui::RichText::new("Reset keybindings to defaults").size(11.0),
                    ))
                    .clicked()
                {
                    config.keybindings = crate::config::KeyBindings::default();
                    changed = true;
                }

                ui.add_space(16.0);
            }
        });

        changed
    }

    /// No-op — settings are now shown inline via the tab system.
    pub fn show(&mut self, _ctx: &egui::Context, _config: &mut crate::config::Config) -> bool {
        false
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────────

fn section_heading(ui: &mut egui::Ui, title: &str) {
    ui.label(egui::RichText::new(title).strong().size(15.0));
    ui.add_space(2.0);
    ui.separator();
    ui.add_space(6.0);
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(11.0)
            .color(egui::Color32::GRAY),
    );
    ui.add_space(2.0);
}

/// A setting's switch (the whole row toggles it). Returns true if the value
/// changed.
fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str) -> bool {
    let changed = unicorns_ui::kit::switch_row(ui, label, None, value);
    ui.add_space(2.0);
    changed
}

struct ThemePreset {
    name: &'static str,
    label: &'static str,
    bg: [u8; 3],
    fg: [u8; 3],
    accent: [u8; 3],
}

/// The theme presets: the family's first (its seed colors are unused, the
/// former default's, as `Theme::default`), then those made of three colors.
const PRESETS: &[ThemePreset] = &[
    ThemePreset {
        name: crate::config::UNICORNS_THEME,
        label: "Unicorns",
        bg: [30, 30, 30],
        fg: [212, 212, 212],
        accent: [0, 122, 204],
    },
    ThemePreset {
        name: "dark",
        label: "Dark",
        bg: [30, 30, 30],
        fg: [212, 212, 212],
        accent: [0, 122, 204],
    },
    ThemePreset {
        name: "monokai",
        label: "Monokai",
        bg: [39, 40, 34],
        fg: [248, 248, 242],
        accent: [166, 226, 46],
    },
    ThemePreset {
        name: "solarized-dark",
        label: "Solarized",
        bg: [0, 43, 54],
        fg: [131, 148, 150],
        accent: [38, 139, 210],
    },
    ThemePreset {
        name: "one-dark",
        label: "One Dark",
        bg: [40, 44, 52],
        fg: [171, 178, 191],
        accent: [97, 175, 239],
    },
    ThemePreset {
        name: "light",
        label: "Light",
        bg: [246, 246, 246],
        fg: [40, 40, 40],
        accent: [0, 103, 184],
    },
];

/// The width a preset's segment needs for its label on one line.
const PRESET_MIN_WIDTH: f32 = 72.0;

/// The presets side by side, the current one lit (none for custom colors).
/// Returns whether one was picked.
fn theme_picker(ui: &mut egui::Ui, config: &mut crate::config::Config) -> bool {
    let chosen = PRESETS
        .iter()
        .position(|p| p.name == config.theme.name)
        .unwrap_or(usize::MAX);
    // Too narrow for every label side by side: two bars, one under the other.
    let per_row = if ui.available_width() < PRESETS.len() as f32 * PRESET_MIN_WIDTH {
        PRESETS.len().div_ceil(2)
    } else {
        PRESETS.len()
    };
    let mut picked = None;
    for (row, presets) in PRESETS.chunks(per_row).enumerate() {
        let first = row * per_row;
        let options: Vec<(&str, &str)> = presets.iter().map(|p| (p.label, "")).collect();
        let lit = if (first..first + presets.len()).contains(&chosen) {
            chosen - first
        } else {
            usize::MAX
        };
        if let Some(i) = unicorns_ui::kit::segmented(ui, &options, lit) {
            picked = Some(first + i);
        }
    }
    let Some(i) = picked else {
        return false;
    };
    let preset = &PRESETS[i];
    config.theme = crate::config::Theme {
        name: preset.name.into(),
        background: preset.bg,
        foreground: preset.fg,
        accent: preset.accent,
    };
    true
}

/// Custom colors replace the family's preset, which ignores the stored
/// seeds: they first become the colors it `shown`s, so one of them edited
/// keeps the two others as they were on screen.
fn leave_family_preset(theme: &mut crate::config::Theme, shown: &unicorns_ui::Palette) {
    if theme.name == crate::config::UNICORNS_THEME {
        let rgb = |c: egui::Color32| [c.r(), c.g(), c.b()];
        theme.name = "custom".into();
        theme.background = rgb(shown.bg);
        theme.foreground = rgb(shown.text);
        theme.accent = rgb(shown.accent);
    }
}

/// Lets `edit` (the color pickers) change the colors the theme `shown`s:
/// kept only if it returns true, which leaves the family's preset.
fn edit_colors(
    theme: &mut crate::config::Theme,
    shown: &unicorns_ui::Palette,
    edit: impl FnOnce(&mut crate::config::Theme) -> bool,
) -> bool {
    let mut edited = theme.clone();
    leave_family_preset(&mut edited, shown);
    let changed = edit(&mut edited);
    if changed {
        *theme = edited;
    }
    changed
}

fn color_picker_row(ui: &mut egui::Ui, label: &str, color: &mut [u8; 3], changed: &mut bool) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut c = egui::Color32::from_rgb(color[0], color[1], color[2]);
            if ui.color_edit_button_srgba(&mut c).changed() {
                color[0] = c.r();
                color[1] = c.g();
                color[2] = c.b();
                *changed = true;
            }
        });
    });
    ui.add_space(2.0);
}

fn keybinding_group(
    ui: &mut egui::Ui,
    title: &str,
    bindings: &mut [(&str, &mut crate::config::KeyBinding)],
    rebinding: &mut Option<String>,
    changed: &mut bool,
) {
    // Center the whole group (title + table) as a fixed-width column on screen.
    let col_w = 440.0_f32;
    let pad = ((ui.available_width() - col_w) / 2.0).max(0.0);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_max_width(col_w);
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(title)
                    .strong()
                    .size(12.0)
                    .color(egui::Color32::from_rgb(180, 180, 180)),
            );
            ui.add_space(4.0);
            egui::Grid::new(format!("kb_grid_{title}"))
                .num_columns(2)
                .striped(true)
                .spacing(egui::vec2(24.0, 7.0))
                .min_col_width(190.0)
                .show(ui, |ui| {
                    for (label, binding) in bindings.iter_mut() {
                        keybinding_row(ui, label, binding, rebinding, changed);
                    }
                });
        });
    });
}

fn keybinding_row(
    ui: &mut egui::Ui,
    label: &str,
    binding: &mut crate::config::KeyBinding,
    rebinding: &mut Option<String>,
    changed: &mut bool,
) {
    // Column 1: action label.
    ui.label(egui::RichText::new(label).size(12.0));
    // Column 2: the shortcut (click to rebind).
    let is_rebinding = rebinding.as_deref() == Some(label);
    if is_rebinding {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Press a key...")
                    .color(egui::Color32::from_rgb(255, 200, 0))
                    .monospace()
                    .size(11.0),
            );
            ui.input(|i| {
                for event in &i.events {
                    if let egui::Event::Key {
                        key,
                        modifiers,
                        pressed: true,
                        ..
                    } = event
                    {
                        binding.key = format!("{key:?}");
                        // Cmd on macOS, Ctrl elsewhere; Ctrl too on macOS for
                        // the keys whose Cmd chords macOS keeps.
                        binding.ctrl = modifiers.command
                            || (cfg!(target_os = "macos")
                                && modifiers.ctrl
                                && crate::keybinds::stays_on_ctrl(*key));
                        binding.shift = modifiers.shift;
                        binding.alt = modifiers.alt;
                        *rebinding = None;
                        *changed = true;
                    }
                }
            });
            if ui.small_button("Cancel").clicked() {
                *rebinding = None;
            }
        });
    } else {
        let btn = egui::Button::new(
            egui::RichText::new(binding.display())
                .monospace()
                .size(10.0),
        )
        .min_size(egui::vec2(80.0, 0.0));
        if ui.add(btn).on_hover_text("Click to rebind").clicked() {
            *rebinding = Some(label.to_string());
        }
    }
    ui.end_row();
}

/// Whether the (lowercase) query is in a theme preset's name, as shown or
/// as stored ("one dark", "solarized-dark").
fn preset_matches(query: &str) -> bool {
    PRESETS.iter().any(|p| {
        let label = p.label.to_lowercase();
        label.contains(query) || p.name.contains(query) || p.name.replace('-', " ").contains(query)
    })
}

/// Returns true if any keyword matches the search query (empty query matches all).
fn setting_matches(query: &str, keywords: &[&str]) -> bool {
    if query.is_empty() {
        return true;
    }
    keywords.iter().any(|k| k.contains(query))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_frame::{RunFrame, ShowCtx};
    use std::cell::Cell;

    fn frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        body: &mut dyn FnMut(&mut egui::Ui),
    ) -> Vec<(String, egui::Rect)> {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 600.0),
            )),
            events,
            // Without it, no widget ever has the keyboard focus.
            focused: true,
            ..Default::default()
        };
        let out = ctx.run_test(raw, |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| body(ui));
        });
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        texts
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

    fn click(ctx: &egui::Context, text: &str, body: &mut dyn FnMut(&mut egui::Ui)) {
        let texts = frame(ctx, vec![], body);
        let pos = texts
            .iter()
            .find(|(t, _)| t == text)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("{text:?} not drawn in {texts:?}"));
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            ctx,
            vec![egui::Event::PointerMoved(pos), button(true)],
            body,
        );
        frame(ctx, vec![button(false)], body);
    }

    #[test]
    fn the_unicorns_preset_comes_first_and_is_the_default() {
        let p = &PRESETS[0];
        assert_eq!(p.label, "Unicorns");
        let theme = crate::config::Theme {
            name: p.name.into(),
            background: p.bg,
            foreground: p.fg,
            accent: p.accent,
        };
        assert_eq!(theme, crate::config::Theme::default());
    }

    #[test]
    fn the_theme_picker_sets_a_preset() {
        let ctx = egui::Context::default();
        let mut config = crate::config::Config::default();
        let mut picked = false;
        let mut body = |ui: &mut egui::Ui| picked |= theme_picker(ui, &mut config);
        click(&ctx, "Monokai", &mut body);
        assert!(picked);
        assert_eq!(config.theme.name, "monokai");
        assert_eq!(config.theme.background, [39, 40, 34]);
    }

    #[test]
    fn custom_colors_leave_the_unicorns_preset() {
        let mut theme = crate::config::Theme::default();
        let shown = crate::ui::theme::ui_palette(&theme, egui::Theme::Dark);
        leave_family_preset(&mut theme, &shown);
        assert_eq!(theme.name, "custom");
        let mut monokai = crate::config::Theme {
            name: "monokai".into(),
            ..crate::config::Theme::default()
        };
        let before = monokai.clone();
        leave_family_preset(&mut monokai, &shown);
        assert_eq!(monokai, before);
    }

    fn rgb(c: egui::Color32) -> [u8; 3] {
        [c.r(), c.g(), c.b()]
    }

    #[test]
    fn editing_a_color_on_unicorns_keeps_the_two_others_as_shown() {
        for system in [egui::Theme::Dark, egui::Theme::Light] {
            let mut theme = crate::config::Theme::default();
            let shown = crate::ui::theme::ui_palette(&theme, system);
            let edited = edit_colors(&mut theme, &shown, |t| {
                // The pickers start from the colors the family shows.
                assert_eq!(t.background, rgb(shown.bg));
                assert_eq!(t.foreground, rgb(shown.text));
                assert_eq!(t.accent, rgb(shown.accent));
                t.accent = [1, 2, 3];
                true
            });
            assert!(edited);
            assert_eq!(theme.name, "custom");
            assert_eq!(theme.accent, [1, 2, 3]);
            assert_eq!(theme.background, rgb(shown.bg));
            assert_eq!(theme.foreground, rgb(shown.text));
        }
    }

    #[test]
    fn untouched_color_pickers_keep_the_unicorns_preset() {
        let mut theme = crate::config::Theme::default();
        let shown = crate::ui::theme::ui_palette(&theme, egui::Theme::Dark);
        assert!(!edit_colors(&mut theme, &shown, |_| false));
        assert_eq!(theme, crate::config::Theme::default());
    }

    #[test]
    fn editing_a_color_of_a_seeded_preset_keeps_its_other_seeds() {
        let mut theme = crate::config::Theme {
            name: "monokai".into(),
            background: [39, 40, 34],
            foreground: [248, 248, 242],
            accent: [166, 226, 46],
        };
        let shown = crate::ui::theme::ui_palette(&theme, egui::Theme::Dark);
        assert!(edit_colors(&mut theme, &shown, |t| {
            t.accent = [1, 2, 3];
            true
        }));
        assert_eq!(theme.background, [39, 40, 34]);
        assert_eq!(theme.foreground, [248, 248, 242]);
        assert_eq!(theme.accent, [1, 2, 3]);
    }

    /// The picker's labels and the rects of its segments, `width` wide.
    fn picker_layout(width: f32) -> (Vec<(String, egui::Rect)>, Vec<egui::Rect>) {
        let ctx = egui::Context::default();
        let mut config = crate::config::Config::default();
        let mut body = |ui: &mut egui::Ui| {
            ui.allocate_ui(egui::vec2(width, 200.0), |ui| {
                theme_picker(ui, &mut config);
            });
        };
        frame(&ctx, vec![], &mut body);
        let texts = frame(&ctx, vec![], &mut body);
        let labels: Vec<_> = texts
            .into_iter()
            .filter(|(t, _)| PRESETS.iter().any(|p| p.label == t))
            .collect();
        let segments = ctx.viewport(|vp| {
            let w = &vp.prev_pass.widgets;
            w.layer_ids()
                .flat_map(|l| w.get_layer(l))
                .filter(|r| r.sense.senses_click())
                .map(|r| r.rect)
                .collect()
        });
        (labels, segments)
    }

    #[test]
    fn a_narrow_theme_picker_keeps_each_label_in_its_segment() {
        let (labels, segments) = picker_layout(300.0);
        assert_eq!(labels.len(), PRESETS.len(), "{labels:?}");
        assert_eq!(segments.len(), PRESETS.len());
        for (label, rect) in &labels {
            assert!(
                segments.iter().any(|s| s.expand(0.5).contains_rect(*rect)),
                "{label:?} at {rect:?} out of the segments {segments:?}"
            );
            // The panel's margin, then the picker's 300 points.
            assert!(rect.max.x <= 8.0 + 300.0, "{label:?} past the picker");
            assert!(rect.height() < 20.0, "{label:?} wraps: {rect:?}");
        }
    }

    #[test]
    fn a_wide_theme_picker_keeps_one_row() {
        let (labels, segments) = picker_layout(800.0);
        assert_eq!(labels.len(), PRESETS.len());
        let y = segments[0].center().y;
        assert!(segments.iter().all(|s| (s.center().y - y).abs() < 0.5));
        for (label, rect) in &labels {
            assert!(
                segments.iter().any(|s| s.expand(0.5).contains_rect(*rect)),
                "{label:?} out of its segment"
            );
            assert!(rect.height() < 20.0, "{label:?} wraps: {rect:?}");
        }
    }

    #[test]
    fn a_narrow_theme_picker_still_sets_a_preset() {
        let ctx = egui::Context::default();
        let mut config = crate::config::Config::default();
        let mut pick = |label: &str| {
            let mut picked = false;
            let mut body = |ui: &mut egui::Ui| {
                ui.allocate_ui(egui::vec2(300.0, 200.0), |ui| {
                    picked |= theme_picker(ui, &mut config);
                });
            };
            click(&ctx, label, &mut body);
            assert!(picked, "{label:?} not picked");
            config.theme.name.clone()
        };
        assert_eq!(pick("Monokai"), "monokai");
        assert_eq!(pick("One Dark"), "one-dark");
    }

    #[test]
    fn a_setting_switch_toggles_from_its_label() {
        let ctx = egui::Context::default();
        let (mut on, mut changed) = (false, false);
        let mut body = |ui: &mut egui::Ui| changed |= checkbox(ui, &mut on, "Word wrap");
        click(&ctx, "Word wrap", &mut body);
        assert!(changed);
        assert!(on);
    }

    fn press_at(ctx: &egui::Context, pos: egui::Pos2, body: &mut dyn FnMut(&mut egui::Ui)) {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            ctx,
            vec![egui::Event::PointerMoved(pos), button(true)],
            body,
        );
        frame(ctx, vec![button(false)], body);
    }

    /// A "Word wrap" switch row on `on`, `changed` set when it toggles.
    fn row(ui: &mut egui::Ui, on: &Cell<bool>, changed: &Cell<bool>) {
        let mut value = on.get();
        if checkbox(ui, &mut value, "Word wrap") {
            changed.set(true);
        }
        on.set(value);
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn a_setting_switch_toggles_from_the_switch_itself() {
        let ctx = egui::Context::default();
        let (on, changed) = (Cell::new(false), Cell::new(false));
        let mut body = |ui: &mut egui::Ui| row(ui, &on, &changed);
        frame(&ctx, vec![], &mut body);
        // The row is one widget; its switch (36x20) is drawn at its right end.
        let row_rect = ctx.viewport(|vp| {
            let w = &vp.prev_pass.widgets;
            w.layer_ids()
                .flat_map(|l| w.get_layer(l))
                .filter(|r| r.sense.senses_click())
                .map(|r| r.rect)
                .max_by(|a, b| a.width().total_cmp(&b.width()))
                .expect("the setting row")
        });
        let switch = egui::Rect::from_center_size(
            egui::pos2(row_rect.right() - 18.0, row_rect.center().y),
            egui::vec2(36.0, 20.0),
        );
        press_at(&ctx, switch.center(), &mut body);
        assert!(changed.get());
        assert!(on.get());
        changed.set(false);
        press_at(&ctx, switch.center(), &mut body);
        assert!(changed.get());
        assert!(!on.get());
    }

    #[test]
    fn space_on_a_focused_setting_row_toggles_it() {
        let ctx = egui::Context::default();
        let (on, changed) = (Cell::new(false), Cell::new(false));
        let mut body = |ui: &mut egui::Ui| row(ui, &on, &changed);
        frame(&ctx, vec![], &mut body);
        frame(&ctx, vec![key(egui::Key::Tab)], &mut body);
        frame(&ctx, vec![], &mut body);
        assert!(!changed.get(), "focusing alone must not toggle");
        frame(&ctx, vec![key(egui::Key::Space)], &mut body);
        assert!(changed.get());
        assert!(on.get());
    }

    fn search_shows(query: &str, text: &str) -> bool {
        let ctx = egui::Context::default();
        let mut config = crate::config::Config::default();
        let mut panel = SettingsPanel::new();
        panel.search_query = query.into();
        let mut body = |ui: &mut egui::Ui| {
            panel.show_inline(ui, &mut config);
        };
        frame(&ctx, vec![], &mut body);
        frame(&ctx, vec![], &mut body)
            .iter()
            .any(|(t, _)| t == text)
    }

    #[test]
    fn searching_a_preset_name_finds_the_theme_presets() {
        for q in ["one", "one dark", "One Dark", "solarized dark", "Monokai"] {
            assert!(search_shows(q, "Theme"), "{q:?} hides the theme section");
            assert!(search_shows(q, "One Dark"), "{q:?} hides the presets");
        }
        assert!(!search_shows("zzz", "Theme"));
    }
}
