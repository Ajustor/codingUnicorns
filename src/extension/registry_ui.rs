//! "Browse registry" section of the extension picker.
//!
//! Loads the remote index in the background, lists its modules and installs or
//! updates them. Before replacing a module that is already loaded, the app must
//! unload its plugin (releasing the DLL on Windows): requests sit in `pending`
//! until the app calls [`RegistryBrowser::take_unload_requests`], and only then
//! is the download started.

use std::collections::HashMap;
use std::sync::mpsc::Receiver;

use super::registry::ExtensionRegistry;
use super::remote_registry::{
    self, module_action, ModuleAction, RegistryIndex, RegistryInstallStatus, RegistryModule,
};

#[derive(Debug, Clone, PartialEq)]
enum IndexState {
    Idle,
    Loading,
    Loaded,
    Failed(String),
}

struct PendingInstall {
    module: RegistryModule,
    /// Languages of the installed version, whose plugin must be unloaded first.
    unload_languages: Vec<String>,
}

pub struct RegistryBrowser {
    pub search: String,
    /// URL the current index was requested from.
    loaded_url: String,
    state: IndexState,
    index_rx: Option<Receiver<Result<RegistryIndex, String>>>,
    /// Waiting for the app to unload the module's plugin.
    pending: Vec<PendingInstall>,
    /// Plugin unloaded; the download starts on the next frame.
    ready: Vec<RegistryModule>,
    jobs: HashMap<String, Receiver<RegistryInstallStatus>>,
    statuses: HashMap<String, RegistryInstallStatus>,
}

impl Default for RegistryBrowser {
    fn default() -> Self {
        Self::new()
    }
}

impl RegistryBrowser {
    pub fn new() -> Self {
        Self {
            search: String::new(),
            loaded_url: String::new(),
            state: IndexState::Idle,
            index_rx: None,
            pending: Vec::new(),
            ready: Vec::new(),
            jobs: HashMap::new(),
            statuses: HashMap::new(),
        }
    }

    /// (Re)load the index from `url` in the background.
    pub fn refresh(&mut self, url: &str, ctx: &egui::Context) {
        self.loaded_url = url.to_string();
        self.state = IndexState::Loading;
        self.index_rx = Some(remote_registry::start_fetch_index(
            url.to_string(),
            Some(ctx.clone()),
        ));
    }

    /// True while `id` is queued, downloading or installing.
    pub fn is_busy(&self, id: &str) -> bool {
        self.jobs.contains_key(id)
            || self.pending.iter().any(|p| p.module.id == id)
            || self.ready.iter().any(|m| m.id == id)
    }

    /// Queue an install/update of `module`. `unload_languages` are the
    /// languages of the currently installed version (empty for a fresh install).
    pub fn request_install(&mut self, module: RegistryModule, unload_languages: Vec<String>) {
        if self.is_busy(&module.id) {
            return;
        }
        self.statuses
            .insert(module.id.clone(), RegistryInstallStatus::Downloading);
        self.pending.push(PendingInstall {
            module,
            unload_languages,
        });
    }

    /// Called by the app each frame: returns the `(module id, languages)` whose
    /// plugins must be unloaded now; the matching installs start on the next
    /// frame. The id also covers modules without languages.
    pub fn take_unload_requests(&mut self) -> Vec<(String, Vec<String>)> {
        self.pending
            .drain(..)
            .map(|p| {
                let id = p.module.id.clone();
                self.ready.push(p.module);
                (id, p.unload_languages)
            })
            .collect()
    }

    /// Poll the index fetch and install jobs. Returns true when an install
    /// finished, so the app reloads plugins (also after a failure, to reload a
    /// plugin that was unloaded for the update).
    pub fn poll(
        &mut self,
        registry: &mut ExtensionRegistry,
        url: &str,
        ctx: &egui::Context,
    ) -> bool {
        let url = url.trim();
        if url.is_empty() {
            if !self.loaded_url.is_empty() {
                self.loaded_url.clear();
                self.state = IndexState::Idle;
                self.index_rx = None;
                registry.remote_index = None;
            }
        } else if self.loaded_url != url || self.state == IndexState::Idle {
            // First open, or the URL changed in the settings.
            registry.remote_index = None;
            self.refresh(url, ctx);
        }

        if let Some(rx) = &self.index_rx {
            if let Ok(res) = rx.try_recv() {
                self.index_rx = None;
                match res {
                    Ok(index) => {
                        registry.remote_index = Some(index);
                        registry.check_updates();
                        self.state = IndexState::Loaded;
                    }
                    Err(e) => {
                        log::warn!("module registry: {e}");
                        self.state = IndexState::Failed(e);
                    }
                }
            }
        }

        for module in self.ready.drain(..) {
            let rx = remote_registry::start_install(
                self.loaded_url.clone(),
                module.clone(),
                registry.extensions_dir.clone(),
                Some(ctx.clone()),
            );
            self.jobs.insert(module.id, rx);
        }

        let mut finished = Vec::new();
        for (id, rx) in &self.jobs {
            while let Ok(status) = rx.try_recv() {
                let done = matches!(
                    status,
                    RegistryInstallStatus::Done { .. } | RegistryInstallStatus::Failed(_)
                );
                self.statuses.insert(id.clone(), status);
                if done {
                    finished.push(id.clone());
                    break;
                }
            }
        }
        for id in &finished {
            self.jobs.remove(id);
        }
        if !finished.is_empty() {
            registry.load_installed();
            registry.check_updates();
        }
        !finished.is_empty()
    }

    /// Inline status for module `id`: its text and color, from the palette
    /// `p` (to be made readable on what it is drawn on).
    pub fn status_text(
        &self,
        id: &str,
        p: &unicorns_ui::Palette,
    ) -> Option<(String, egui::Color32)> {
        let gray = p.text_weak;
        let (text, color) = match self.statuses.get(id)? {
            RegistryInstallStatus::Downloading if self.jobs.contains_key(id) => {
                ("Downloading…".to_string(), gray)
            }
            RegistryInstallStatus::Downloading => ("Queued…".to_string(), gray),
            RegistryInstallStatus::Installing => ("Installing…".to_string(), gray),
            RegistryInstallStatus::InstallingDep(step) => (format!("↳ {step}"), gray),
            RegistryInstallStatus::Done { warnings } if warnings.is_empty() => {
                ("✓ Installed".to_string(), p.success)
            }
            RegistryInstallStatus::Done { warnings } => (
                format!("✓ Installed with warnings: {}", warnings.join("; ")),
                p.warning,
            ),
            RegistryInstallStatus::Failed(e) => (format!("✗ {e}"), p.error),
        };
        Some((text, color))
    }

    /// Draw the registry. Returns the id of an installed module whose
    /// *Uninstall* button was clicked.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        registry: &ExtensionRegistry,
        url: &str,
    ) -> Option<String> {
        let p = unicorns_ui::Palette::of(ui);
        let weak = readable(ui, p.text_weak);
        if url.trim().is_empty() {
            ui.label(
                egui::RichText::new(
                    "The module registry is disabled.\n\
                     Set a registry URL in Settings → Extensions to browse modules.",
                )
                .size(11.0)
                .color(weak),
            );
            return None;
        }

        let loading = self.state == IndexState::Loading;
        ui.horizontal(|ui| {
            // Button first, right to left, so the field fills exactly what is
            // left: a row wider than the sidebar widens it every frame.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!loading, egui::Button::new("⟳ Refresh"))
                    .clicked()
                {
                    self.refresh(url.trim(), ui.ctx());
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search modules…")
                        .desired_width(f32::INFINITY),
                );
            });
        });

        let index = registry.remote_index.as_ref();
        ui.horizontal(|ui| match &self.state {
            IndexState::Idle | IndexState::Loading => {
                ui.spinner();
                ui.label(
                    egui::RichText::new("Loading module registry…")
                        .size(11.0)
                        .color(weak),
                );
            }
            IndexState::Failed(e) => {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("✗ {e}"))
                            .size(11.0)
                            .color(readable(ui, p.error)),
                    )
                    .wrap(),
                );
            }
            IndexState::Loaded => {
                let (count, release) = index
                    .map(|i| (i.modules.len(), i.release.as_str()))
                    .unwrap_or((0, ""));
                let release = if release.is_empty() {
                    String::new()
                } else {
                    format!(" · {release}")
                };
                ui.label(
                    egui::RichText::new(format!(
                        "{count} module(s){release} · {}",
                        remote_registry::platform_key()
                    ))
                    .size(11.0)
                    .color(weak),
                );
            }
        });

        let index = index?;
        ui.add_space(4.0);

        let query = self.search.to_lowercase();
        let mut requested: Option<(RegistryModule, Vec<String>)> = None;
        let mut uninstall: Option<String> = None;
        let mut any = false;
        for module in index.modules.iter().filter(|m| m.matches(&query)) {
            any = true;
            let installed = registry
                .installed
                .iter()
                .find(|e| e.manifest.extension.id == module.id);
            let action = module_action(
                module,
                installed.map(|e| e.manifest.extension.version.as_str()),
            );
            let busy = self.is_busy(&module.id);

            ui.group(|ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&module.name).strong().color(p.text));
                    ui.label(
                        egui::RichText::new(format!("v{}", module.version))
                            .small()
                            .color(weak),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if busy {
                            ui.spinner();
                            return;
                        }
                        let clicked = match &action {
                            ModuleAction::Install => {
                                let button =
                                    accent_button(ui, egui::RichText::new("Install").small());
                                ui.add(button).clicked()
                            }
                            ModuleAction::Update(v) => ui
                                .add(filled_button(
                                    egui::RichText::new(format!("Update to {v}")).small(),
                                    egui::Color32::from_rgb(0, 140, 80),
                                ))
                                .clicked(),
                            ModuleAction::Installed => {
                                ui.add_enabled(
                                    false,
                                    egui::Button::new(egui::RichText::new("Installed").small()),
                                );
                                false
                            }
                            ModuleAction::NotAvailable => {
                                ui.label(
                                    egui::RichText::new("Not available for this platform")
                                        .small()
                                        .color(weak),
                                );
                                false
                            }
                        };
                        if installed.is_some()
                            && ui
                                .add(uninstall_button())
                                .on_hover_text("Uninstall this module")
                                .clicked()
                        {
                            uninstall = Some(module.id.clone());
                        }
                        if clicked {
                            let langs = installed
                                .map(|e| e.manifest.capabilities.languages.clone())
                                .unwrap_or_default();
                            requested = Some((module.clone(), langs));
                        }
                    });
                });

                if !module.description.is_empty() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&module.description)
                                .size(11.0)
                                .color(weak),
                        )
                        .wrap(),
                    );
                }

                let mut details = Vec::new();
                if !module.languages.is_empty() {
                    details.push(format!("Languages: {}", module.languages.join(", ")));
                }
                if let Some(lsp) = module.lsp_server.as_deref().filter(|s| !s.is_empty()) {
                    details.push(format!("LSP: {lsp}"));
                }
                if !details.is_empty() {
                    ui.label(
                        egui::RichText::new(details.join(" · "))
                            .size(11.0)
                            .color(weak),
                    );
                }

                if let Some((text, color)) = self.status_text(&module.id, &p) {
                    let color = readable(ui, color);
                    ui.add(egui::Label::new(egui::RichText::new(text).small().color(color)).wrap());
                }
            });
        }

        if !any {
            ui.label(
                egui::RichText::new("No modules match your search.")
                    .size(11.0)
                    .color(weak),
            );
        }

        if let Some((module, langs)) = requested {
            self.request_install(module, langs);
        }
        uninstall
    }
}

/// Red *Uninstall* button shared by the registry and the installed list.
pub(crate) fn uninstall_button() -> egui::Button<'static> {
    filled_button(
        egui::RichText::new(format!("{} Uninstall", egui_phosphor::regular::TRASH)).small(),
        egui::Color32::from_rgb(170, 50, 50),
    )
}

/// `color` made light or dark enough to be read (4.5:1) as text on the
/// panels and on the side bar, where the extension panels are drawn.
pub(crate) fn readable(ui: &egui::Ui, color: egui::Color32) -> egui::Color32 {
    let p = unicorns_ui::Palette::of(ui);
    let on_panel = unicorns_ui::color::readable_on(color, p.panel, 4.5);
    unicorns_ui::color::readable_on(on_panel, p.side, 4.5)
}

/// A button filled with the palette's accent, its text the accent's.
pub(crate) fn accent_button(
    ui: &egui::Ui,
    text: impl Into<egui::RichText>,
) -> egui::Button<'static> {
    let accent = unicorns_ui::Palette::of(ui).accent;
    egui::Button::new(text.into().color(crate::ui::theme::on(accent))).fill(accent)
}

/// A button filled with `hue`, darkened until its white text reads on it
/// (4.5:1).
pub(crate) fn filled_button(
    text: impl Into<egui::RichText>,
    hue: egui::Color32,
) -> egui::Button<'static> {
    let white = egui::Color32::WHITE;
    egui::Button::new(text.into().color(white))
        .fill(unicorns_ui::color::darken_until(hue, white, 4.5))
}

/// Paint checks shared by the extension panels' tests.
#[cfg(test)]
pub(crate) mod paint_check {
    use crate::test_frame::{RunFrame, ShowCtx};
    use egui::{Color32, Rect, Shape};
    use unicorns_ui::color::contrast;

    /// The family's light palette, the one a light system gets.
    pub(crate) fn light() -> unicorns_ui::Palette {
        unicorns_ui::Palette::family(egui::Theme::Light)
    }

    /// A context drawing with the family's light palette.
    pub(crate) fn light_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        unicorns_ui::install_visuals(
            &ctx,
            &unicorns_ui::Palettes::family(),
            egui::ThemePreference::Light,
        );
        ctx
    }

    /// Runs `frames` frames of `draw` in a tall central panel filled with
    /// `fill` (the side bar's, or the panels'), `events` in the first one.
    pub(crate) fn render(
        ctx: &egui::Context,
        fill: Color32,
        frames: usize,
        events: Vec<egui::Event>,
        mut draw: impl FnMut(&mut egui::Ui),
    ) -> egui::FullOutput {
        let mut events = Some(events);
        let mut last = None;
        for _ in 0..frames.max(1) {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(380.0, 2400.0),
                )),
                events: events.take().unwrap_or_default(),
                ..Default::default()
            };
            last = Some(ctx.run_test(input, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::central_panel(&ctx.global_style()).fill(fill))
                    .show_ctx(ctx, |ui| draw(ui));
            }));
        }
        last.expect("a frame")
    }

    /// Each opaque text painted in `out` (faded, disabled text is left
    /// out), its visible part only: the string, the opaque fill drawn behind
    /// it and the colors of its sections.
    pub(crate) fn texts_on_backdrops(
        out: &egui::FullOutput,
    ) -> Vec<(String, Color32, Vec<Color32>)> {
        fn flatten<'a>(shape: &'a Shape, clip: Rect, out: &mut Vec<(Rect, &'a Shape)>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| flatten(s, clip, out)),
                s => out.push((clip, s)),
            }
        }
        let mut shapes = Vec::new();
        for c in &out.shapes {
            flatten(&c.shape, c.clip_rect, &mut shapes);
        }
        let mut found = Vec::new();
        for (i, (clip, shape)) in shapes.iter().enumerate() {
            let Shape::Text(t) = shape else {
                continue;
            };
            let text = t.galley.text();
            let area = t.galley.rect.translate(t.pos.to_vec2()).intersect(*clip);
            if text.trim().is_empty() || !area.is_positive() {
                continue;
            }
            let colors: Vec<Color32> = t
                .galley
                .job
                .sections
                .iter()
                .map(|s| {
                    let c = t.override_text_color.unwrap_or(s.format.color);
                    if c == Color32::PLACEHOLDER {
                        t.fallback_color
                    } else {
                        c
                    }
                })
                .collect();
            if t.opacity_factor < 1.0 || colors.iter().any(|c| c.a() < 255) {
                continue;
            }
            let backdrop = shapes[..i].iter().rev().find_map(|(_, s)| match s {
                Shape::Rect(r) if r.fill.a() == 255 && r.rect.contains_rect(area) => Some(r.fill),
                _ => None,
            });
            let backdrop = backdrop.unwrap_or_else(|| panic!("an opaque fill under {text:?}"));
            found.push((text.to_string(), backdrop, colors));
        }
        found
    }

    /// Asserts every opaque text of `out` reads at 4.5:1 on what is drawn
    /// behind it, and returns them. Hints of empty fields are left out:
    /// faded on purpose (egui paints them in the weak text color).
    pub(crate) fn assert_readable(out: &egui::FullOutput) -> Vec<(String, Color32, Vec<Color32>)> {
        let found = texts_on_backdrops(out);
        let hint = unicorns_ui::visuals(&light()).weak_text_color();
        let bad: Vec<String> = found
            .iter()
            .filter(|(_, _, colors)| !colors.contains(&hint))
            .flat_map(|(text, bg, colors)| {
                colors
                    .iter()
                    .filter(|c| contrast(**c, *bg) < 4.5)
                    .map(move |c| format!("{text:?}: {c:?} on {bg:?} ({:.2})", contrast(*c, *bg)))
            })
            .collect();
        assert!(bad.is_empty(), "unreadable texts:\n{}", bad.join("\n"));
        found
    }

    /// The backdrop and colors of the text `text`, which must be painted.
    pub(crate) fn find<'a>(
        found: &'a [(String, Color32, Vec<Color32>)],
        text: &str,
    ) -> &'a (String, Color32, Vec<Color32>) {
        found
            .iter()
            .find(|(t, _, _)| t == text)
            .unwrap_or_else(|| panic!("{text:?} is painted"))
    }

    /// Where the text `text` is painted in `out`.
    pub(crate) fn text_pos(out: &egui::FullOutput, text: &str) -> Option<egui::Pos2> {
        fn walk(shape: &Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                Shape::Vec(v) => v.iter().find_map(|s| walk(s, text)),
                Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            }
        }
        out.shapes.iter().find_map(|c| walk(&c.shape, text))
    }

    /// The events of a click at `pos`: the press's frame, then the release's.
    pub(crate) fn click_at(pos: egui::Pos2) -> [Vec<egui::Event>; 2] {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        [
            vec![egui::Event::PointerMoved(pos), button(true)],
            vec![button(false), egui::Event::PointerGone],
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_frame::{RunFrame, ShowCtx};

    fn module(id: &str) -> RegistryModule {
        remote_registry::parse_index(&format!(
            r#"{{"schema":1,"modules":[{{"id":"{id}","dir":"d","name":"N","version":"1.0.0"}}]}}"#
        ))
        .unwrap()
        .modules
        .remove(0)
    }

    #[test]
    fn install_requests_wait_for_unload_then_start() {
        let mut b = RegistryBrowser::new();
        b.request_install(module("a.fresh"), vec![]);
        b.request_install(module("a.update"), vec!["rs".into()]);
        // Duplicate requests are ignored while busy.
        b.request_install(module("a.update"), vec!["rs".into()]);
        assert!(b.is_busy("a.fresh") && b.is_busy("a.update"));
        assert_eq!(
            b.status_text("a.fresh", &paint_check::light()).unwrap().0,
            "Queued…",
            "not started before the app unloads plugins"
        );

        let unloads = b.take_unload_requests();
        assert_eq!(
            unloads,
            vec![
                ("a.fresh".to_string(), vec![]),
                ("a.update".to_string(), vec!["rs".to_string()])
            ]
        );
        assert_eq!(b.ready.len(), 2);
        assert!(b.pending.is_empty());
        assert!(b.take_unload_requests().is_empty());
        assert!(b.is_busy("a.update"));
        assert!(!b.is_busy("other"));
    }

    #[test]
    fn status_text_reports_errors_and_warnings() {
        let mut b = RegistryBrowser::new();
        assert!(b.status_text("x", &paint_check::light()).is_none());
        b.statuses
            .insert("x".into(), RegistryInstallStatus::Failed("boom".into()));
        assert_eq!(
            b.status_text("x", &paint_check::light()).unwrap().0,
            "✗ boom"
        );
        b.statuses.insert(
            "x".into(),
            RegistryInstallStatus::Done {
                warnings: vec!["npm missing".into()],
            },
        );
        assert!(b
            .status_text("x", &paint_check::light())
            .unwrap()
            .0
            .contains("npm missing"));
        b.statuses
            .insert("x".into(), RegistryInstallStatus::Done { warnings: vec![] });
        assert_eq!(
            b.status_text("x", &paint_check::light()).unwrap().0,
            "✓ Installed"
        );
    }

    #[test]
    fn empty_url_disables_the_registry() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reg = ExtensionRegistry::new_in(tmp.path().to_path_buf());
        let mut b = RegistryBrowser::new();
        let ctx = egui::Context::default();
        assert!(!b.poll(&mut reg, "  ", &ctx));
        assert_eq!(b.state, IndexState::Idle);
        assert!(b.index_rx.is_none(), "no fetch without a URL");
    }

    #[test]
    fn installed_modules_offer_uninstall() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("a.inst");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("manifest.toml"),
            "[extension]
id = \"a.inst\"
name = \"N\"
version = \"1.0.0\"
description = \"\"
",
        )
        .unwrap();
        let mut reg = ExtensionRegistry::new_in(tmp.path().to_path_buf());
        reg.load_installed();
        let mut index = remote_registry::parse_index(
            r#"{"schema":1,"modules":[{"id":"a.inst","dir":"d","name":"N","version":"1.0.0"},
               {"id":"a.other","dir":"d","name":"O","version":"1.0.0"}]}"#,
        )
        .unwrap();
        index.modules.iter_mut().for_each(|m| m.assets.clear());
        reg.remote_index = Some(index);
        let mut b = RegistryBrowser::new();
        b.state = IndexState::Loaded;
        b.loaded_url = "u".into();

        let ctx = egui::Context::default();
        let label = format!("{} Uninstall", egui_phosphor::regular::TRASH);
        let mut frame = |events: Vec<egui::Event>| {
            let mut clicked = None;
            let out = ctx.run_test(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show_ctx(ctx, |ui| {
                        clicked = b.show(ui, &reg, "u");
                    });
                },
            );
            (out, clicked)
        };
        let (out, _) = frame(vec![]);
        let buttons: Vec<egui::Pos2> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .collect();
        assert_eq!(buttons.len(), 1, "only the installed module");
        let press = |pressed| egui::Event::PointerButton {
            pos: buttons[0],
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![egui::Event::PointerMoved(buttons[0]), press(true)]);
        let (_, clicked) = frame(vec![press(false)]);
        assert_eq!(clicked.as_deref(), Some("a.inst"));
    }

    /// A registry with every kind of row: installed, to update, to install
    /// and not available here, with descriptions, details and statuses.
    fn every_row(tmp: &std::path::Path) -> (ExtensionRegistry, RegistryBrowser) {
        for (id, version) in [("a.inst", "1.0.0"), ("a.upd", "0.9.0")] {
            let dir = tmp.join(id);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                dir.join("manifest.toml"),
                format!(
                    "[extension]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\n\
                     description = \"\"\n"
                ),
            )
            .unwrap();
        }
        let mut reg = ExtensionRegistry::new_in(tmp.to_path_buf());
        reg.load_installed();
        let asset = format!(
            r#""assets":{{"{}":{{"url":"https://example.invalid/m.zip"}}}}"#,
            remote_registry::platform_key()
        );
        let row = |id: &str, name: &str, asset: &str| {
            format!(
                r#"{{"id":"{id}","dir":"d","name":"{name}","version":"1.0.0",
                    "description":"What {name} does","languages":["rs"],
                    "lsp_server":"ls"{asset}}}"#
            )
        };
        let with_asset = format!(",{asset}");
        reg.remote_index = Some(
            remote_registry::parse_index(&format!(
                r#"{{"schema":1,"release":"r1","modules":[{},{},{},{}]}}"#,
                row("a.inst", "Inst", &with_asset),
                row("a.upd", "Upd", &with_asset),
                row("a.new", "New", &with_asset),
                row("a.na", "Na", ""),
            ))
            .unwrap(),
        );
        let mut b = RegistryBrowser::new();
        b.state = IndexState::Loaded;
        b.loaded_url = "u".into();
        b.statuses.insert(
            "a.inst".into(),
            RegistryInstallStatus::Done { warnings: vec![] },
        );
        b.statuses.insert(
            "a.upd".into(),
            RegistryInstallStatus::Done {
                warnings: vec!["npm missing".into()],
            },
        );
        b.statuses
            .insert("a.new".into(), RegistryInstallStatus::Failed("boom".into()));
        b.statuses
            .insert("a.na".into(), RegistryInstallStatus::Downloading);
        (reg, b)
    }

    #[test]
    fn registry_rows_read_on_the_light_palette() {
        use paint_check::*;
        let tmp = tempfile::tempdir().unwrap();
        let (reg, mut b) = every_row(tmp.path());
        let p = light();
        // The side bar's fill, where the app shows it, and the panels'.
        for fill in [p.side, p.panel] {
            let ctx = light_ctx();
            let out = render(&ctx, fill, 3, vec![], |ui| {
                b.show(ui, &reg, "u");
            });
            let found = assert_readable(&out);
            for text in [
                "Inst",
                "v1.0.0",
                "What New does",
                "Languages: rs · LSP: ls",
                "✓ Installed",
                "✓ Installed with warnings: npm missing",
                "✗ boom",
                "Queued…",
                "Not available for this platform",
                "Update to 1.0.0",
            ] {
                find(&found, text);
            }
            // Install is the accent's button, its text the accent's.
            let (_, bg, colors) = find(&found, "Install");
            assert_eq!(*bg, p.accent);
            assert_eq!(colors, &vec![crate::ui::theme::on(p.accent)]);
            let uninstall = format!("{} Uninstall", egui_phosphor::regular::TRASH);
            let uninstalls: Vec<_> = found.iter().filter(|(t, _, _)| *t == uninstall).collect();
            assert_eq!(uninstalls.len(), 2, "the installed modules");
        }
    }

    #[test]
    fn registry_messages_read_on_the_light_palette() {
        use paint_check::*;
        let tmp = tempfile::tempdir().unwrap();
        let (reg, mut b) = every_row(tmp.path());
        let p = light();
        let ctx = light_ctx();
        let out = render(&ctx, p.side, 2, vec![], |ui| {
            b.show(ui, &reg, " ");
        });
        find(&assert_readable(&out), "The module registry is disabled.\nSet a registry URL in Settings → Extensions to browse modules.");

        b.state = IndexState::Failed("offline".into());
        let out = render(&ctx, p.side, 2, vec![], |ui| {
            b.show(ui, &reg, "u");
        });
        find(&assert_readable(&out), "✗ offline");

        let mut reg = reg;
        reg.remote_index.as_mut().unwrap().modules.clear();
        b.state = IndexState::Loaded;
        let out = render(&ctx, p.side, 2, vec![], |ui| {
            b.show(ui, &reg, "u");
        });
        let found = assert_readable(&out);
        find(&found, "No modules match your search.");
        assert!(found
            .iter()
            .any(|(t, _, _)| t.starts_with("0 module(s) · r1")));
    }
}
