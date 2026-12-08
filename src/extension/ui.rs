use super::installer::{InstallJob, InstallStatus, WorkspaceStatus};
use super::manifest::SourceKind;
use super::registry::{ExtensionRegistry, InstalledExtension};
use super::registry_ui::{accent_button, filled_button, readable};
use super::remote_registry::RegistryIndex;

/// Pending uninstall awaiting the user's choice in the confirmation dialog.
struct UninstallPrompt {
    id: String,
    name: String,
    /// Human-readable dependency list (empty when the module installed none).
    deps: Vec<String>,
}

impl UninstallPrompt {
    fn for_extension(ext: &InstalledExtension) -> Self {
        Self {
            id: ext.manifest.extension.id.clone(),
            name: ext.manifest.extension.name.clone(),
            deps: super::installer::dependency_summary(&ext.manifest.dependencies),
        }
    }
}

/// Entry in the module picker modal.
struct PickerEntry {
    member: String,
    name: String,
    id: String,
    version: String,
    description: String,
    selected: bool,
    /// None = fresh install, Some(ver) = update from this version.
    installed_version: Option<String>,
}

pub struct ExtensionsPanel {
    pub search_query: String,
    pub install_url: String,
    pub install_job: Option<std::sync::mpsc::Receiver<InstallStatus>>,
    pub install_status: InstallStatus,
    pub local_install_job: Option<std::sync::mpsc::Receiver<InstallStatus>>,
    pub local_install_status: InstallStatus,
    pub generate_name: String,
    pub generate_path: String,
    pub template_message: Option<Result<String, String>>,
    // Workspace installer (local)
    pub workspace_path: String,
    pub workspace_job: Option<std::sync::mpsc::Receiver<WorkspaceStatus>>,
    pub workspace_status: WorkspaceStatus,
    pub workspace_log: Vec<String>,
    // Group installer from git
    pub git_group_url: String,
    pub git_group_job: Option<std::sync::mpsc::Receiver<WorkspaceStatus>>,
    pub git_group_status: WorkspaceStatus,
    pub git_group_log: Vec<String>,
    // Update jobs: extension_id → receiver
    pub update_jobs: std::collections::HashMap<String, std::sync::mpsc::Receiver<InstallStatus>>,
    pub update_statuses: std::collections::HashMap<String, InstallStatus>,
    /// Set to true when any installation completes — the app should reload LSP/plugins.
    pub plugins_changed: bool,
    /// Extension ID pending uninstall — the app must unload the plugin first.
    pub pending_uninstall: Option<String>,
    /// When the pending uninstall should also remove the module's external
    /// dependencies (LSP server, etc.). Read alongside `pending_uninstall`.
    pub pending_uninstall_remove_deps: bool,
    /// Uninstall confirmation dialog state (None = dialog closed).
    uninstall_prompt: Option<UninstallPrompt>,
    // ZIP installer
    pub zip_job: Option<std::sync::mpsc::Receiver<WorkspaceStatus>>,
    pub zip_status: WorkspaceStatus,
    pub zip_log: Vec<String>,
    // Module picker modal
    show_picker: bool,
    picker_entries: Vec<PickerEntry>,
    /// Source path for the picker (workspace path or zip path).
    picker_source_path: String,
    /// Whether the picker was opened for a ZIP (vs workspace).
    picker_is_zip: bool,
    // Remote module registry browser
    pub registry_browser: super::registry_ui::RegistryBrowser,
}

impl ExtensionsPanel {
    pub fn new() -> Self {
        let default_path = dirs_next::home_dir()
            .unwrap_or_else(|| std::path::PathBuf::from("."))
            .join("extensions")
            .to_string_lossy()
            .to_string();
        Self {
            search_query: String::new(),
            install_url: String::new(),
            install_job: None,
            install_status: InstallStatus::Idle,
            local_install_job: None,
            local_install_status: InstallStatus::Idle,
            generate_name: String::new(),
            generate_path: default_path,
            template_message: None,
            workspace_path: String::new(),
            workspace_job: None,
            workspace_status: WorkspaceStatus::Idle,
            workspace_log: Vec::new(),
            git_group_url: String::new(),
            git_group_job: None,
            git_group_status: WorkspaceStatus::Idle,
            git_group_log: Vec::new(),
            update_jobs: std::collections::HashMap::new(),
            update_statuses: std::collections::HashMap::new(),
            plugins_changed: false,
            pending_uninstall: None,
            pending_uninstall_remove_deps: false,
            uninstall_prompt: None,
            zip_job: None,
            zip_status: WorkspaceStatus::Idle,
            zip_log: Vec::new(),
            show_picker: false,
            picker_entries: Vec::new(),
            picker_source_path: String::new(),
            picker_is_zip: false,
            registry_browser: super::registry_ui::RegistryBrowser::new(),
        }
    }

    /// *Check for updates*, and when modules have a newer version, their
    /// count and *Update all*.
    fn show_updates_bar(&mut self, ui: &mut egui::Ui, registry: &mut ExtensionRegistry) {
        ui.horizontal_wrapped(|ui| {
            if ui.small_button("⟳ Check for updates").clicked() {
                registry.check_updates();
            }
            let pending: Vec<&InstalledExtension> = registry
                .installed
                .iter()
                .filter(|e| e.update_available.is_some())
                .collect();
            if pending.is_empty() {
                return;
            }
            ui.label(
                egui::RichText::new(format!("{} update(s) available", pending.len()))
                    .small()
                    .color(readable(ui, egui::Color32::from_rgb(255, 200, 60))),
            );
            let startable: Vec<&InstalledExtension> = pending
                .into_iter()
                .filter(|e| !self.is_updating(&e.manifest.extension.id))
                .collect();
            let btn = ui.add_enabled(
                !startable.is_empty(),
                accent_button(ui, egui::RichText::new("⬆ Update all").small()),
            );
            if btn.clicked() {
                for ext in startable {
                    self.start_update(
                        ext,
                        registry.remote_index.as_ref(),
                        &registry.extensions_dir,
                    );
                }
            }
        });
    }

    /// True while `id` is being updated (from its source or the registry).
    fn is_updating(&self, id: &str) -> bool {
        self.update_jobs.contains_key(id) || self.registry_browser.is_busy(id)
    }

    /// Update `ext` to its newer version: a registry module is reinstalled from
    /// the index (its plugin is unloaded first), any other from its source.
    fn start_update(
        &mut self,
        ext: &InstalledExtension,
        remote_index: Option<&RegistryIndex>,
        extensions_dir: &std::path::Path,
    ) {
        let ext_id = ext.manifest.extension.id.clone();
        let registry_module = ext
            .source
            .as_ref()
            .filter(|s| s.kind == SourceKind::Registry)
            .and_then(|s| {
                remote_index?
                    .module(s.id.as_deref().unwrap_or(&ext_id))
                    .cloned()
            });
        if let Some(module) = registry_module {
            self.registry_browser
                .request_install(module, ext.manifest.capabilities.languages.clone());
        } else if let Some(rx) = start_update_job(&ext.source, extensions_dir) {
            self.update_jobs.insert(ext_id.clone(), rx);
            self.update_statuses.insert(ext_id, InstallStatus::Building);
        }
    }

    /// Render the uninstall confirmation dialog. Lets the user remove just the
    /// module, or also the external dependencies (LSP server, etc.) it installed.
    fn show_uninstall_dialog(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &self.uninstall_prompt else {
            return;
        };
        let mut choice: Option<bool> = None; // Some(remove_deps)
        let mut cancel = false;

        egui::Window::new("Uninstall module")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(format!("Uninstall \"{}\"?", prompt.name))
                        .strong()
                        .color(text(ui)),
                );
                ui.add_space(4.0);

                if prompt.deps.is_empty() {
                    ui.label(
                        egui::RichText::new("This removes the module from the editor.")
                            .size(12.0)
                            .color(weak(ui)),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        if ui
                            .add(filled_button(
                                egui::RichText::new("Uninstall"),
                                egui::Color32::from_rgb(200, 60, 60),
                            ))
                            .clicked()
                        {
                            choice = Some(false);
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(
                            "This module installed the following (incl. its language server):",
                        )
                        .size(12.0)
                        .color(weak(ui)),
                    );
                    ui.add_space(2.0);
                    for d in &prompt.deps {
                        ui.label(
                            egui::RichText::new(format!("  • {d}"))
                                .size(12.0)
                                .color(text(ui)),
                        );
                    }
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("Remove these too, or keep them?")
                            .size(12.0)
                            .color(weak(ui)),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                        if ui.button("Module only").clicked() {
                            choice = Some(false);
                        }
                        if ui
                            .add(filled_button(
                                egui::RichText::new("Module + dependencies"),
                                egui::Color32::from_rgb(200, 60, 60),
                            ))
                            .clicked()
                        {
                            choice = Some(true);
                        }
                    });
                }
            });

        if cancel {
            self.uninstall_prompt = None;
        } else if let Some(remove_deps) = choice {
            if let Some(p) = self.uninstall_prompt.take() {
                self.pending_uninstall = Some(p.id);
                self.pending_uninstall_remove_deps = remove_deps;
            }
        }
    }

    /// `registry_url` is `config.extensions.registry_url` (empty = disabled).
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        registry: &mut ExtensionRegistry,
        registry_url: &str,
    ) {
        // Poll the remote registry (index fetch + install/update jobs)
        if self.registry_browser.poll(registry, registry_url, ui.ctx()) {
            self.plugins_changed = true;
        }

        // Poll update jobs
        let finished_ids: Vec<String> = self
            .update_jobs
            .iter()
            .filter_map(|(id, rx)| {
                if let Ok(status) = rx.try_recv() {
                    self.update_statuses.insert(id.clone(), status.clone());
                    if matches!(status, InstallStatus::Done | InstallStatus::Failed(_)) {
                        return Some(id.clone());
                    }
                }
                None
            })
            .collect();
        for id in &finished_ids {
            self.update_jobs.remove(id);
            if matches!(self.update_statuses.get(id), Some(InstallStatus::Done)) {
                registry.load_installed();
                registry.check_updates();
                self.plugins_changed = true;
            }
        }

        // Poll install job
        if let Some(rx) = &self.install_job {
            if let Ok(status) = rx.try_recv() {
                let done = matches!(status, InstallStatus::Done | InstallStatus::Failed(_));
                let success = matches!(status, InstallStatus::Done);
                if success {
                    self.install_url.clear();
                }
                self.install_status = status;
                if done {
                    self.install_job = None;
                    if success {
                        registry.load_installed();
                        self.plugins_changed = true;
                    }
                }
            }
        }

        // Poll workspace install job (local sources)
        if let Some(workspace_rx) = &self.workspace_job {
            let mut finished = false;
            let mut reload = false;
            while let Ok(status) = workspace_rx.try_recv() {
                let msg = workspace_status_to_log(&status);
                if !msg.is_empty() {
                    self.workspace_log.push(msg);
                }
                if matches!(
                    &status,
                    WorkspaceStatus::Done { .. } | WorkspaceStatus::Failed(_)
                ) {
                    finished = true;
                    reload = matches!(&status, WorkspaceStatus::Done { .. });
                }
                self.workspace_status = status;
            }
            if finished {
                self.workspace_job = None;
                if reload {
                    registry.load_installed();
                    self.plugins_changed = true;
                }
            }
        }

        // Poll git group install job
        if let Some(rx) = &self.git_group_job {
            let mut finished = false;
            let mut reload = false;
            while let Ok(status) = rx.try_recv() {
                let msg = workspace_status_to_log(&status);
                if !msg.is_empty() {
                    self.git_group_log.push(msg);
                }
                if matches!(
                    &status,
                    WorkspaceStatus::Done { .. } | WorkspaceStatus::Failed(_)
                ) {
                    finished = true;
                    reload = matches!(&status, WorkspaceStatus::Done { .. });
                }
                self.git_group_status = status;
            }
            if finished {
                self.git_group_job = None;
                if reload {
                    registry.load_installed();
                    self.plugins_changed = true;
                }
            }
        }

        // Poll ZIP install job
        if let Some(rx) = &self.zip_job {
            let mut finished = false;
            let mut reload = false;
            while let Ok(status) = rx.try_recv() {
                let msg = workspace_status_to_log(&status);
                if !msg.is_empty() {
                    self.zip_log.push(msg);
                }
                if matches!(
                    &status,
                    WorkspaceStatus::Done { .. } | WorkspaceStatus::Failed(_)
                ) {
                    finished = true;
                    reload = matches!(&status, WorkspaceStatus::Done { .. });
                }
                self.zip_status = status;
            }
            if finished {
                self.zip_job = None;
                if reload {
                    registry.load_installed();
                    self.plugins_changed = true;
                }
            }
        }

        let max_w = ui.available_width();
        egui::ScrollArea::vertical()
            .auto_shrink([false, true]).show(ui, |ui| {
            ui.set_max_width(max_w);

            // Updates, at the top so they are seen without scrolling.
            self.show_updates_bar(ui, registry);
            ui.add_space(4.0);

            // Search bar
            ui.horizontal(|ui| {
                ui.label("🔍");
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Search extensions…")
                        .desired_width(ui.available_width() - 30.0),
                );
            });
            ui.add_space(6.0);

            // ── BROWSE REGISTRY ──────────────────────────────────────────────
            egui::CollapsingHeader::new("🌐 BROWSE REGISTRY")
                .default_open(true)
                .show(ui, |ui| {
                    ui.set_max_width(ui.available_width());
                    if let Some(id) = self.registry_browser.show(ui, registry, registry_url) {
                        if let Some(ext) =
                            registry.installed.iter().find(|e| e.manifest.extension.id == id)
                        {
                            self.uninstall_prompt = Some(UninstallPrompt::for_extension(ext));
                        }
                    }
                });

            ui.add_space(8.0);

            // ── INSTALLED ────────────────────────────────────────────────────
            egui::CollapsingHeader::new("INSTALLED")
                .default_open(true)
                .show(ui, |ui| {
                ui.add_space(4.0);
                let query = self.search_query.to_lowercase();
                let mut to_uninstall: Option<UninstallPrompt> = None;

                let has_matches = registry.installed.iter().any(|e| {
                    query.is_empty()
                        || e.manifest.extension.name.to_lowercase().contains(&query)
                        || e.manifest.extension.id.to_lowercase().contains(&query)
                });

                if !has_matches {
                    ui.add_space(12.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new("🧩")
                                .size(32.0)
                                .color(weak(ui)),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("No extensions installed yet.")
                                .color(weak(ui)),
                        );
                        ui.label(
                            egui::RichText::new("Install one from Git or create your own below.")
                                .size(11.0)
                                .color(weak(ui)),
                        );
                    });
                    ui.add_space(12.0);
                } else {
                    let ids: Vec<String> = registry
                        .installed
                        .iter()
                        .filter(|e| {
                            query.is_empty()
                                || e.manifest.extension.name.to_lowercase().contains(&query)
                                || e.manifest.extension.id.to_lowercase().contains(&query)
                        })
                        .map(|e| e.manifest.extension.id.clone())
                        .collect();

                    for (i, id) in ids.iter().enumerate() {
                        if i > 0 {
                            ui.separator();
                        }
                        let ext = registry
                            .installed
                            .iter_mut()
                            .find(|e| &e.manifest.extension.id == id);
                        let Some(ext) = ext else { continue };

                        ui.group(|ui| {
                            ui.set_width(ui.available_width());

                            // Name + version row
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&ext.manifest.extension.name)
                                        .strong()
                                        .color(text(ui)),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "v{}",
                                        ext.manifest.extension.version
                                    ))
                                    .small()
                                    .color(weak(ui)),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let uninstall_btn = ui
                                            .add(super::registry_ui::uninstall_button())
                                            .on_hover_text("Uninstall this module");
                                        if uninstall_btn.clicked() {
                                            to_uninstall = Some(UninstallPrompt::for_extension(ext));
                                        }
                                    },
                                );
                            });

                            // Description
                            if !ext.manifest.extension.description.is_empty() {
                                ui.label(
                                    egui::RichText::new(&ext.manifest.extension.description)
                                        .size(11.0)
                                        .color(weak(ui)),
                                );
                            }

                            // Author + repo row
                            ui.horizontal(|ui| {
                                if !ext.manifest.extension.author.is_empty() {
                                    ui.label(
                                        egui::RichText::new(&ext.manifest.extension.author)
                                            .size(11.0)
                                            .color(weak(ui)),
                                    );
                                }
                                if !ext.manifest.extension.repository.is_empty() {
                                    ui.hyperlink_to(
                                        egui::RichText::new("repository")
                                            .size(11.0)
                                            .color(readable(ui, egui::Color32::from_rgb(100, 160, 220))),
                                        &ext.manifest.extension.repository,
                                    );
                                }
                            });

                            // Update badge + button
                            if let Some(new_ver) = ext.update_available.clone() {
                                ui.add_space(2.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "↑ v{new_ver} available"
                                        ))
                                        .small()
                                        .color(readable(ui, egui::Color32::from_rgb(255, 200, 60))),
                                    );
                                    let is_updating = self.is_updating(&ext.manifest.extension.id);
                                    let btn = ui.add_enabled(
                                        !is_updating,
                                        accent_button(ui, egui::RichText::new("Update")
                                                .small()),
                                    );
                                    if is_updating {
                                        ui.spinner();
                                    }
                                    if btn.clicked() {
                                        self.start_update(
                                            ext,
                                            registry.remote_index.as_ref(),
                                            &registry.extensions_dir,
                                        );
                                    }
                                });
                                // Show update status if in progress
                                if let Some((txt, color)) =
                                    self.registry_browser.status_text(
                                        &ext.manifest.extension.id,
                                        &unicorns_ui::Palette::of(ui),
                                    )
                                {
                                    let color = readable(ui, color);
                                    ui.label(egui::RichText::new(txt).small().color(color));
                                } else if let Some(status) = self.update_statuses.get(&ext.manifest.extension.id) {
                                    let (txt, color) = match status {
                                        InstallStatus::Cloning => ("Cloning…", weak(ui)),
                                        InstallStatus::Building => ("Building…", weak(ui)),
                                        InstallStatus::Installing => ("Installing…", weak(ui)),
                                        InstallStatus::InstallingDep(s) => (s.as_str(), weak(ui)),
                                        InstallStatus::Done => ("✓ Updated!", readable(ui, egui::Color32::from_rgb(100, 200, 100))),
                                        InstallStatus::Failed(e) => (e.as_str(), readable(ui, egui::Color32::from_rgb(240, 80, 80))),
                                        InstallStatus::Idle => ("", egui::Color32::TRANSPARENT),
                                    };
                                    if !txt.is_empty() {
                                        ui.label(egui::RichText::new(txt).small().color(color));
                                    }
                                }
                            }

                            // Enable/disable
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut ext.enabled, "Enabled");
                            });
                        });
                    }
                }

                if let Some(prompt) = to_uninstall {
                    self.uninstall_prompt = Some(prompt);
                }
            });

        self.show_uninstall_dialog(ui.ctx());

            ui.add_space(8.0);

            // ── INSTALL FROM GIT ─────────────────────────────────────────────
            ui.collapsing("INSTALL FROM GIT", |ui| {
                ui.label("Install from Git Repository");
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    // Button first, right to left, so the field fills exactly what
                    // is left: a row wider than the sidebar widens it every frame.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let installing = self.install_job.is_some();
                        let install_btn = ui.add_enabled(
                            !installing && !self.install_url.is_empty(),
                            accent_button(ui, egui::RichText::new("Install")),
                        );
                        if install_btn.clicked() {
                            let rx = InstallJob::start(
                                self.install_url.clone(),
                                ExtensionRegistry::extensions_dir(),
                            );
                            self.install_job = Some(rx);
                            self.install_status = InstallStatus::Cloning;
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.install_url)
                                .hint_text("https://github.com/user/extension")
                                .desired_width(f32::INFINITY),
                        );
                    });
                });

                let (status_text, is_error) = match &self.install_status {
                    InstallStatus::Idle => (String::new(), false),
                    InstallStatus::Cloning => ("Cloning…".to_string(), false),
                    InstallStatus::Building => ("Building…".to_string(), false),
                    InstallStatus::Installing => ("Installing…".to_string(), false),
                    InstallStatus::InstallingDep(step) => (format!("↳ {step}"), false),
                    InstallStatus::Done => ("✓ Installed successfully!".to_string(), false),
                    InstallStatus::Failed(e) => (format!("Error: {e}"), true),
                };

                if !status_text.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if self.install_job.is_some() {
                            ui.spinner();
                        }
                        let color = if is_error {
                            readable(ui, egui::Color32::from_rgb(240, 80, 80))
                        } else if matches!(self.install_status, InstallStatus::Done) {
                            readable(ui, egui::Color32::from_rgb(100, 200, 100))
                        } else {
                            weak(ui)
                        };
                        ui.label(egui::RichText::new(status_text).color(color));
                    });
                }
            });

            ui.add_space(8.0);

            // ── LOAD FROM LOCAL FOLDER ────────────────────────────────────────
            ui.collapsing("📁 Load from local folder", |ui| {
                ui.set_max_width(ui.available_width());
                ui.label(
                    egui::RichText::new(
                        "Load an extension from a local directory.\nThe folder must contain a manifest.toml.",
                    )
                    .size(11.0)
                    .color(weak(ui)),
                );
                ui.add_space(4.0);

                if ui.button("Browse folder…").clicked() {
                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                        let ext_dir = registry.extensions_dir.clone();
                        self.local_install_job = Some(
                            crate::extension::installer::install_from_folder(folder, ext_dir),
                        );
                        self.local_install_status = InstallStatus::Installing;
                    }
                }

                // Poll local install job
                if let Some(rx) = &self.local_install_job {
                    if let Ok(status) = rx.try_recv() {
                        let done = matches!(status, InstallStatus::Done | InstallStatus::Failed(_));
                        self.local_install_status = status.clone();
                        if done {
                            self.local_install_job = None;
                            if matches!(status, InstallStatus::Done) {
                                registry.load_installed();
                                self.plugins_changed = true;
                            }
                        }
                    }
                }

                match &self.local_install_status {
                    InstallStatus::Idle => {}
                    InstallStatus::Building => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Building…");
                        });
                    }
                    InstallStatus::Installing => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Installing…");
                        });
                    }
                    InstallStatus::InstallingDep(step) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(format!("↳ {step}"));
                        });
                    }
                    InstallStatus::Done => {
                        ui.label(
                            egui::RichText::new("✓ Installed!")
                                .color(readable(ui, egui::Color32::from_rgb(100, 200, 100))),
                        );
                    }
                    InstallStatus::Failed(e) => {
                        ui.label(
                            egui::RichText::new(format!("✗ {e}"))
                                .color(readable(ui, egui::Color32::from_rgb(240, 80, 80))),
                        );
                    }
                    _ => {}
                }
            });

            ui.add_space(8.0);

            // ── INSTALL FROM ZIP ──────────────────────────────────────────────
            ui.collapsing("📦 INSTALL FROM ZIP", |ui| {
                ui.set_max_width(ui.available_width());
                ui.label(
                    egui::RichText::new(
                        "Install pre-compiled extensions from a ZIP archive.\n\
                         The ZIP should contain folders with manifest.toml + DLL/SO files.",
                    )
                    .size(11.0)
                    .color(weak(ui)),
                );
                ui.add_space(4.0);

                let is_installing = self.zip_job.is_some();
                if ui
                    .add_enabled(
                        !is_installing,
                        egui::Button::new("Browse ZIP…"),
                    )
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("ZIP archive", &["zip"])
                        .pick_file()
                    {
                        let path_str = path.to_string_lossy().to_string();
                        self.open_zip_picker(&path_str, registry);
                    }
                }

                if is_installing {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            egui::RichText::new("Installing…")
                                .size(11.0)
                                .color(weak(ui)),
                        );
                    });
                }

                // Log output
                if !self.zip_log.is_empty() {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .max_height(120.0)
                        .id_salt("zip_log")
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &self.zip_log {
                                let color = if line.starts_with('✓') {
                                    readable(ui, egui::Color32::from_rgb(100, 200, 100))
                                } else if line.starts_with('✗') || line.starts_with('⚠') {
                                    readable(ui, egui::Color32::from_rgb(240, 160, 60))
                                } else {
                                    weak(ui)
                                };
                                ui.label(egui::RichText::new(line).size(11.0).color(color));
                            }
                        });
                }
            });

            ui.add_space(8.0);

            // ── INSTALL FROM WORKSPACE ────────────────────────────────────────
            ui.collapsing("⚙ BUILD FROM SOURCES", |ui| {
                ui.set_max_width(ui.available_width());
                ui.label(
                    egui::RichText::new(
                        "Point to a Cargo workspace that contains modules with manifest.toml.\n\
                         Coding Unicorns will run cargo build --release and install all modules.",
                    )
                    .size(11.0)
                    .color(weak(ui)),
                );
                ui.add_space(4.0);

                // On its own line, the field keeps room beside the button with
                // a wide system font (DejaVu Sans, on Linux).
                ui.label("Workspace:");
                ui.horizontal(|ui| {
                    // Button first, right to left, so the field fills exactly what
                    // is left: a row wider than the sidebar widens it every frame.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Browse…").clicked() {
                            if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                self.workspace_path = folder.to_string_lossy().to_string();
                            }
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.workspace_path)
                                .hint_text("/path/to/modules")
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
                ui.add_space(4.0);

                let is_building = self.workspace_job.is_some();
                // Wrapped: in a wide font, "Clear log" goes to the next line
                // rather than widening the sidebar.
                ui.horizontal_wrapped(|ui| {
                    let can_build = !is_building && !self.workspace_path.is_empty();
                    if ui
                        .add_enabled(
                            can_build,
                            filled_button(egui::RichText::new("▶ Select & Install"), egui::Color32::from_rgb(0, 140, 80)),
                        )
                        .clicked()
                    {
                        self.open_module_picker(&self.workspace_path.clone(), registry);
                    }

                    if is_building {
                        ui.spinner();
                    }

                    if !self.workspace_log.is_empty() && ui.small_button("Clear log").clicked() {
                        self.workspace_log.clear();
                        self.workspace_status = WorkspaceStatus::Idle;
                    }
                });

                // Log output
                if !self.workspace_log.is_empty() {
                    ui.add_space(4.0);
                    let log_width = ui.available_width();
                    show_log_area(ui, &self.workspace_log, log_width, "ws_log_scroll");
                }
            });

            ui.add_space(8.0);

            // ── GROUP FROM GIT ────────────────────────────────────────
            ui.collapsing("📦 GROUP FROM GIT", |ui| {
                ui.set_max_width(ui.available_width());
                ui.label(
                    egui::RichText::new(
                        "Clone a git repository containing a Cargo workspace of modules.\n\
                         Coding Unicorns will build and install every member that has a manifest.toml.\n\
                         Single-extension repositories are also supported.",
                    )
                    .size(11.0)
                    .color(weak(ui)),
                );
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    // Buttons first, right to left, so the field fills exactly what
                    // is left: a row wider than the sidebar widens it every frame.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.git_group_log.is_empty() && ui.small_button("Clear").clicked() {
                            self.git_group_log.clear();
                            self.git_group_status = WorkspaceStatus::Idle;
                        }
                        let is_running = self.git_group_job.is_some();
                        if is_running {
                            ui.spinner();
                        }
                        let can_run = !is_running && !self.git_group_url.is_empty();
                        if ui
                            .add_enabled(
                                can_run,
                                accent_button(ui, egui::RichText::new("Install All")),
                            )
                            .clicked()
                        {
                            self.git_group_log.clear();
                            self.git_group_status = WorkspaceStatus::Cloning;
                            let rx = super::installer::install_group_from_git(
                                self.git_group_url.clone(),
                                registry.extensions_dir.clone(),
                            );
                            self.git_group_job = Some(rx);
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.git_group_url)
                                .hint_text("https://github.com/user/my-modules-workspace")
                                .desired_width(f32::INFINITY),
                        );
                    });
                });

                if !self.git_group_log.is_empty() {
                    ui.add_space(4.0);
                    let log_width = ui.available_width();
                    show_log_area(ui, &self.git_group_log, log_width, "git_group_log_scroll");
                }
            });

            ui.add_space(8.0);
            ui.collapsing("CREATE EXTENSION", |ui| {
                ui.label("Create Extension Template");
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label("Name:");
                    let w = (ui.available_width() - 10.0).max(40.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.generate_name)
                            .hint_text("my-extension")
                            .desired_width(w),
                    );
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    ui.label("Path:");
                    let w = (ui.available_width() - 10.0).max(40.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.generate_path)
                            .desired_width(w),
                    );
                });
                ui.add_space(4.0);

                if ui
                    .add_enabled(
                        !self.generate_name.is_empty() && !self.generate_path.is_empty(),
                        egui::Button::new("Generate"),
                    )
                    .clicked()
                {
                    let output_dir = std::path::PathBuf::from(&self.generate_path);
                    match super::template::generate_extension_template(
                        &self.generate_name,
                        &output_dir,
                    ) {
                        Ok(()) => {
                            let path = output_dir
                                .join(&self.generate_name)
                                .to_string_lossy()
                                .to_string();
                            self.template_message = Some(Ok(path));
                        }
                        Err(e) => {
                            self.template_message = Some(Err(e.to_string()));
                        }
                    }
                }

                if let Some(result) = &self.template_message {
                    ui.add_space(4.0);
                    match result {
                        Ok(path) => {
                            ui.label(
                                egui::RichText::new(format!("✓ Created at {path}"))
                                    .color(readable(ui, egui::Color32::from_rgb(100, 200, 100))),
                            );
                        }
                        Err(e) => {
                            ui.label(
                                egui::RichText::new(format!("Error: {e}"))
                                    .color(readable(ui, egui::Color32::from_rgb(240, 80, 80))),
                            );
                        }
                    }
                    if ui.button("Dismiss").clicked() {
                        self.template_message = None;
                    }
                }
            });
        });
    }

    fn open_module_picker(&mut self, workspace_path: &str, registry: &ExtensionRegistry) {
        let path = std::path::PathBuf::from(workspace_path);
        match super::installer::discover_modules(&path) {
            Ok(modules) => {
                self.picker_is_zip = false;
                self.picker_entries = modules
                    .into_iter()
                    .map(|m| {
                        let id = m.manifest.extension.id.clone();
                        let installed_version = registry
                            .installed
                            .iter()
                            .find(|e| e.manifest.extension.id == id)
                            .map(|e| e.manifest.extension.version.clone());
                        PickerEntry {
                            member: m.member,
                            name: m.manifest.extension.name.clone(),
                            id,
                            version: m.manifest.extension.version.clone(),
                            description: m.manifest.extension.description.clone(),
                            selected: true,
                            installed_version,
                        }
                    })
                    .collect();
                self.picker_source_path = workspace_path.to_string();
                self.show_picker = true;
            }
            Err(e) => {
                self.workspace_log.clear();
                self.workspace_log
                    .push(format!("Failed to discover modules: {e}"));
            }
        }
    }

    fn open_zip_picker(&mut self, zip_path: &str, registry: &ExtensionRegistry) {
        let path = std::path::PathBuf::from(zip_path);
        match super::installer::discover_zip_modules(&path) {
            Ok(modules) => {
                self.picker_is_zip = true;
                self.picker_entries = modules
                    .into_iter()
                    .map(|m| {
                        let id = m.manifest.extension.id.clone();
                        let installed_version = registry
                            .installed
                            .iter()
                            .find(|e| e.manifest.extension.id == id)
                            .map(|e| e.manifest.extension.version.clone());
                        PickerEntry {
                            member: m.dir_name,
                            name: m.manifest.extension.name.clone(),
                            id,
                            version: m.manifest.extension.version.clone(),
                            description: m.manifest.extension.description.clone(),
                            selected: true,
                            installed_version,
                        }
                    })
                    .collect();
                self.picker_source_path = zip_path.to_string();
                self.show_picker = true;
            }
            Err(e) => {
                self.zip_log.clear();
                self.zip_log.push(format!("Failed to read ZIP: {e}"));
            }
        }
    }

    pub fn show_picker_modal(&mut self, ctx: &egui::Context, registry: &mut ExtensionRegistry) {
        if !self.show_picker {
            return;
        }

        let mut do_install = false;
        let mut do_close = false;

        egui::Window::new("Select Modules to Install")
            .collapsible(false)
            .resizable(true)
            .default_width(450.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(&self.picker_source_path)
                        .size(11.0)
                        .color(weak(ui)),
                );
                ui.add_space(6.0);

                // Select all / Deselect all
                ui.horizontal(|ui| {
                    if ui.small_button("Select all").clicked() {
                        for e in &mut self.picker_entries {
                            e.selected = true;
                        }
                    }
                    if ui.small_button("Deselect all").clicked() {
                        for e in &mut self.picker_entries {
                            e.selected = false;
                        }
                    }
                    let selected = self.picker_entries.iter().filter(|e| e.selected).count();
                    let total = self.picker_entries.len();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{selected}/{total} selected"))
                                .size(11.0)
                                .color(weak(ui)),
                        );
                    });
                });
                ui.separator();

                // Module list
                egui::ScrollArea::vertical()
                    .max_height(350.0)
                    .show(ui, |ui| {
                        for entry in &mut self.picker_entries {
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut entry.selected, "");
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(&entry.name).strong().size(13.0),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!("v{}", entry.version))
                                                .size(11.0)
                                                .color(weak(ui)),
                                        );
                                        if let Some(cur_ver) = &entry.installed_version {
                                            if cur_ver == &entry.version {
                                                ui.label(
                                                    egui::RichText::new("(reinstall)")
                                                        .size(11.0)
                                                        .color(weak(ui)),
                                                );
                                            } else {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "(update from v{cur_ver})"
                                                    ))
                                                    .size(11.0)
                                                    .color(readable(
                                                        ui,
                                                        egui::Color32::from_rgb(80, 180, 230),
                                                    )),
                                                );
                                            }
                                        } else {
                                            ui.label(
                                                egui::RichText::new("(new)").size(11.0).color(
                                                    readable(
                                                        ui,
                                                        egui::Color32::from_rgb(80, 200, 80),
                                                    ),
                                                ),
                                            );
                                        }
                                    });
                                    if !entry.description.is_empty() {
                                        ui.label(
                                            egui::RichText::new(&entry.description)
                                                .size(11.0)
                                                .color(weak(ui)),
                                        );
                                    }
                                });
                            });
                            ui.add_space(2.0);
                        }
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(4.0);

                // Action buttons
                ui.horizontal(|ui| {
                    let any_selected = self.picker_entries.iter().any(|e| e.selected);
                    let selected = self.picker_entries.iter().filter(|e| e.selected).count();
                    let label = if selected == 0 {
                        "Install".to_string()
                    } else {
                        format!("Install ({selected})")
                    };
                    if ui
                        .add_enabled(
                            any_selected,
                            filled_button(
                                egui::RichText::new(label),
                                egui::Color32::from_rgb(0, 140, 80),
                            ),
                        )
                        .clicked()
                    {
                        do_install = true;
                    }
                    if ui.button("Cancel").clicked() {
                        do_close = true;
                    }
                });
            });

        if do_install {
            let selected: Vec<String> = self
                .picker_entries
                .iter()
                .filter(|e| e.selected)
                .map(|e| e.member.clone())
                .collect();
            let path = std::path::PathBuf::from(&self.picker_source_path);
            let ext_dir = registry.extensions_dir.clone();

            if self.picker_is_zip {
                self.zip_log.clear();
                self.zip_status = WorkspaceStatus::Idle;
                let rx = super::installer::install_from_zip(path, ext_dir, Some(selected));
                self.zip_job = Some(rx);
            } else {
                self.workspace_log.clear();
                self.workspace_status = WorkspaceStatus::Building;
                let rx = super::installer::install_from_workspace(path, ext_dir, Some(selected));
                self.workspace_job = Some(rx);
            }
            self.show_picker = false;
            self.picker_entries.clear();
        }

        if do_close {
            self.show_picker = false;
            self.picker_entries.clear();
        }
    }
}

/// Start a reinstall job based on where the extension was originally installed from.
fn start_update_job(
    source: &Option<super::manifest::ExtensionSource>,
    extensions_dir: &std::path::Path,
) -> Option<std::sync::mpsc::Receiver<InstallStatus>> {
    let source = source.as_ref()?;
    let ext_dir = extensions_dir.to_path_buf();
    match &source.kind {
        SourceKind::Workspace => {
            let ws_path = std::path::PathBuf::from(source.path.as_deref()?);
            let member = source.member.as_deref()?.to_string();
            // Reinstall the single member folder (already built in the workspace target/)
            let folder = ws_path.join(&member);
            Some(super::installer::install_from_folder(folder, ext_dir))
        }
        SourceKind::Folder => {
            let folder = std::path::PathBuf::from(source.path.as_deref()?);
            Some(super::installer::install_from_folder(folder, ext_dir))
        }
        SourceKind::Git => {
            let url = source.url.as_deref()?.to_string();
            Some(super::installer::InstallJob::start(url, ext_dir))
        }
        // ZIP-installed extensions cannot be auto-updated; registry updates go
        // through `RegistryBrowser` (the plugin must be unloaded first).
        SourceKind::Zip | SourceKind::Registry => None,
    }
}

impl Default for ExtensionsPanel {
    fn default() -> Self {
        Self::new()
    }
}

// ── Shared helpers ────────────────────────────────────────────────────────────

/// The palette's text color.
fn text(ui: &egui::Ui) -> egui::Color32 {
    unicorns_ui::Palette::of(ui).text
}

/// The palette's weak text color, readable on the panels.
fn weak(ui: &egui::Ui) -> egui::Color32 {
    readable(ui, unicorns_ui::Palette::of(ui).text_weak)
}

fn workspace_status_to_log(status: &WorkspaceStatus) -> String {
    match status {
        WorkspaceStatus::Cloning => "🔄 Cloning repository…".to_string(),
        WorkspaceStatus::Building => "⚙ Building workspace…".to_string(),
        WorkspaceStatus::Installing {
            current,
            done,
            total,
        } => {
            format!("📦 [{}/{total}] Installing {current}…", done + 1)
        }
        WorkspaceStatus::InstallingDep { module, step } => {
            format!("  ↳ [{module}] {step}")
        }
        WorkspaceStatus::ModuleFailed { name, reason } => {
            format!("⚠ {name}: {reason}")
        }
        WorkspaceStatus::Done { installed, total } => {
            format!("✓ Done — {installed}/{total} modules installed")
        }
        WorkspaceStatus::Failed(e) => format!("✗ {e}"),
        WorkspaceStatus::Idle => String::new(),
    }
}

/// Render the coloured log area used by both workspace and git-group installers.
/// `log_width` must be captured from `ui.available_width()` *before* entering
/// the frame so the frame cannot cause the sidebar to grow.
fn show_log_area(ui: &mut egui::Ui, lines: &[String], log_width: f32, id: &str) {
    let p = unicorns_ui::Palette::of(ui);
    let log_bg = p.field;
    let on_bg = |c| unicorns_ui::color::readable_on(c, log_bg, 4.5);
    egui::Frame::new()
        .fill(log_bg)
        .stroke(egui::Stroke::new(1.0_f32, p.field_border))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            // Constrain the frame itself so it never pushes the sidebar wider.
            ui.set_max_width(log_width);
            egui::ScrollArea::vertical()
                .max_height(120.0)
                // Allow horizontal shrinking so long lines don't expand the panel.
                .auto_shrink([true, false])
                .stick_to_bottom(true)
                .id_salt(id)
                .show(ui, |ui| {
                    ui.set_max_width((log_width - 12.0).max(40.0));
                    ui.style_mut().spacing.item_spacing.y = 2.0;
                    for line in lines {
                        let color = if line.starts_with('✓') || line.contains("Done") {
                            on_bg(egui::Color32::from_rgb(100, 200, 100))
                        } else if line.starts_with('✗') || line.starts_with('⚠') {
                            on_bg(egui::Color32::from_rgb(240, 120, 80))
                        } else {
                            on_bg(p.text_weak)
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(line)
                                    .size(11.0)
                                    .color(color)
                                    .monospace(),
                            )
                            .wrap(),
                        );
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension::registry_ui::paint_check::*;

    /// A registry with one installed module that has an update, an author
    /// and a repository.
    fn installed(tmp: &std::path::Path) -> ExtensionRegistry {
        let dir = tmp.join("acme.python");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.toml"),
            "[extension]\nid = \"acme.python\"\nname = \"Python\"\nversion = \"1.0.0\"\n\
             description = \"Python support\"\nauthor = \"Acme\"\n\
             repository = \"https://example.invalid/python\"\n",
        )
        .unwrap();
        let mut reg = ExtensionRegistry::new_in(tmp.to_path_buf());
        reg.load_installed();
        reg.installed[0].update_available = Some("2.0.0".into());
        reg
    }

    /// Opens the collapsed section `header` of the panel, clicking it.
    fn open(
        ctx: &egui::Context,
        fill: egui::Color32,
        header: &str,
        draw: &mut dyn FnMut(&mut egui::Ui),
    ) {
        let out = render(ctx, fill, 1, vec![], &mut *draw);
        let pos = text_pos(&out, header).unwrap_or_else(|| panic!("{header:?} is shown"));
        let [press, release] = click_at(pos);
        render(ctx, fill, 1, press, &mut *draw);
        render(ctx, fill, 20, release, &mut *draw);
    }

    #[test]
    fn installed_extensions_read_on_the_light_palette() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reg = installed(tmp.path());
        let mut panel = ExtensionsPanel::new();
        panel
            .update_statuses
            .insert("acme.python".into(), InstallStatus::Failed("boom".into()));
        let p = light();
        for fill in [p.side, p.panel] {
            let ctx = light_ctx();
            let out = render(&ctx, fill, 3, vec![], |ui| panel.show(ui, &mut reg, ""));
            let found = assert_readable(&out);
            for text in [
                "1 update(s) available",
                "Python",
                "v1.0.0",
                "Python support",
                "Acme",
                "repository",
                "↑ v2.0.0 available",
                "boom",
                "The module registry is disabled.\nSet a registry URL in Settings → Extensions to browse modules.",
            ] {
                find(&found, text);
            }
            for accent_button in ["⬆ Update all", "Update"] {
                let (_, bg, colors) = find(&found, accent_button);
                assert_eq!(*bg, p.accent, "{accent_button}");
                assert_eq!(colors, &vec![crate::ui::theme::on(p.accent)]);
            }
            find(
                &found,
                &format!("{} Uninstall", egui_phosphor::regular::TRASH),
            );
        }
    }

    #[test]
    fn no_extension_message_reads_on_the_light_palette() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reg = ExtensionRegistry::new_in(tmp.path().to_path_buf());
        let mut panel = ExtensionsPanel::new();
        let ctx = light_ctx();
        let out = render(&ctx, light().side, 3, vec![], |ui| {
            panel.show(ui, &mut reg, "")
        });
        let found = assert_readable(&out);
        find(&found, "No extensions installed yet.");
        find(&found, "Install one from Git or create your own below.");
    }

    #[test]
    fn install_sections_read_on_the_light_palette() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reg = installed(tmp.path());
        let mut panel = ExtensionsPanel::new();
        panel.install_url = "https://github.com/user/extension".into();
        panel.install_status = InstallStatus::Failed("nope".into());
        panel.local_install_status = InstallStatus::Done;
        panel.zip_log = vec!["✓ zip ok".into(), "✗ zip bad".into(), "zip step".into()];
        panel.workspace_path = "/path/to/modules".into();
        panel.workspace_log = vec!["⚙ Building workspace…".into()];
        panel.git_group_url = "https://github.com/user/modules".into();
        panel.git_group_log = vec!["✓ Done — 1/1 modules installed".into()];
        panel.template_message = Some(Err("exists".into()));
        let p = light();
        let ctx = light_ctx();
        let mut draw = |ui: &mut egui::Ui| panel.show(ui, &mut reg, "");
        for header in [
            "INSTALL FROM GIT",
            "📁 Load from local folder",
            "📦 INSTALL FROM ZIP",
            "⚙ BUILD FROM SOURCES",
            "📦 GROUP FROM GIT",
            "CREATE EXTENSION",
        ] {
            open(&ctx, p.side, header, &mut draw);
        }
        let out = render(&ctx, p.side, 3, vec![], &mut draw);
        let found = assert_readable(&out);
        for text in [
            "Error: nope",
            "✓ Installed!",
            "✓ zip ok",
            "✗ zip bad",
            "zip step",
            "⚙ Building workspace…",
            "✓ Done — 1/1 modules installed",
            "Error: exists",
            "▶ Select & Install",
        ] {
            find(&found, text);
        }
        for accent_button in ["Install", "Install All"] {
            let (_, bg, colors) = find(&found, accent_button);
            assert_eq!(*bg, p.accent, "{accent_button}");
            assert_eq!(colors, &vec![crate::ui::theme::on(p.accent)]);
        }
    }

    #[test]
    fn log_lines_read_on_the_log_background() {
        let lines: Vec<String> = [
            "⚙ Building workspace…",
            "✓ Done — 1/1 modules installed",
            "⚠ m: failed",
            "✗ broken",
        ]
        .map(String::from)
        .to_vec();
        let p = light();
        let ctx = light_ctx();
        let out = render(&ctx, p.side, 2, vec![], |ui| {
            show_log_area(ui, &lines, 300.0, "log");
        });
        let found = assert_readable(&out);
        for line in &lines {
            let (_, bg, _) = find(&found, line);
            assert_eq!(*bg, p.field, "{line}: the log sits on the palette's field");
        }
    }

    #[test]
    fn dialogs_read_on_the_light_palette() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reg = installed(tmp.path());
        let p = light();
        for deps in [vec![], vec!["pyright (npm)".to_string()]] {
            let mut panel = ExtensionsPanel::new();
            panel.uninstall_prompt = Some(UninstallPrompt {
                id: "acme.python".into(),
                name: "Python".into(),
                deps: deps.clone(),
            });
            let ctx = light_ctx();
            let out = render(&ctx, p.side, 30, vec![], |ui| {
                panel.show_uninstall_dialog(ui.ctx())
            });
            let found = assert_readable(&out);
            find(&found, "Uninstall \"Python\"?");
            let danger = if deps.is_empty() {
                find(&found, "This removes the module from the editor.");
                "Uninstall"
            } else {
                find(&found, "  • pyright (npm)");
                find(&found, "Remove these too, or keep them?");
                "Module + dependencies"
            };
            find(&found, danger);
        }

        let mut panel = ExtensionsPanel::new();
        panel.show_picker = true;
        panel.picker_source_path = "/path/to/modules".into();
        panel.picker_entries = [
            ("Same", Some("1.0.0")),
            ("Older", Some("0.9.0")),
            ("Fresh", None),
        ]
        .into_iter()
        .map(|(name, installed)| PickerEntry {
            member: name.into(),
            name: name.into(),
            id: name.into(),
            version: "1.0.0".into(),
            description: format!("{name} module"),
            selected: true,
            installed_version: installed.map(String::from),
        })
        .collect();
        let ctx = light_ctx();
        let out = render(&ctx, p.side, 30, vec![], |ui| {
            panel.show_picker_modal(ui.ctx(), &mut reg)
        });
        let found = assert_readable(&out);
        for text in [
            "/path/to/modules",
            "3/3 selected",
            "v1.0.0",
            "(reinstall)",
            "(update from v0.9.0)",
            "(new)",
            "Fresh module",
            "Install (3)",
        ] {
            find(&found, text);
        }
    }
}
