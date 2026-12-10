use std::path::{Path, PathBuf};

use egui::{Color32, RichText, ScrollArea};

use crate::dap::manager::DapManager;
use crate::dap::types::{DebugSessionState, WatchResult};

pub struct DebuggerPanel {
    pub open: bool,
    /// Text of the "add watch expression" field.
    new_watch: String,
}

impl DebuggerPanel {
    pub fn new() -> Self {
        Self {
            open: false,
            new_watch: String::new(),
        }
    }
}

/// Action requested by the debugger panel UI.
#[derive(Default)]
pub struct DebugPanelAction {
    /// User clicked "Start" or "Continue".
    pub start_or_continue: bool,
    /// User clicked "Stop".
    pub stop: bool,
    /// User clicked "Step Over".
    pub step_over: bool,
    /// User clicked "Step In".
    pub step_in: bool,
    /// User clicked "Step Out".
    pub step_out: bool,
    /// User clicked "Pause".
    pub pause: bool,
    /// Navigate to this file/line (e.g. from call stack click).
    pub navigate_to: Option<(PathBuf, usize)>,
}

impl DebuggerPanel {
    /// `workspace` scopes the persisted watch expressions.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        dap: &mut DapManager,
        workspace: Option<&Path>,
    ) -> DebugPanelAction {
        if let Some(ws) = workspace {
            dap.set_workspace(ws);
        }
        let mut action = DebugPanelAction::default();
        let state = dap.session_state();
        let is_active = dap.is_active();
        let is_paused = dap.is_paused();
        let is_running = dap.is_running();

        // ── Toolbar ──────────────────────────────────────────────────────────
        // Wrapped: on a single line the buttons are wider than the sidebar.
        ui.horizontal_wrapped(|ui| {
            let start_label = if is_paused {
                "▶ Continue (F5)"
            } else {
                "▶ Start (F5)"
            };
            let start_enabled = dap.can_start() || is_paused;
            if ui
                .add_enabled(start_enabled, egui::Button::new(start_label))
                .clicked()
            {
                action.start_or_continue = true;
            }
            if ui
                .add_enabled(is_active, egui::Button::new("⏸ Pause"))
                .clicked()
            {
                action.pause = true;
            }
            if ui
                .add_enabled(is_paused, egui::Button::new("⤵ Over (F10)"))
                .clicked()
            {
                action.step_over = true;
            }
            if ui
                .add_enabled(is_paused, egui::Button::new("↓ In (F11)"))
                .clicked()
            {
                action.step_in = true;
            }
            if ui
                .add_enabled(is_paused, egui::Button::new("↑ Out (⇧F11)"))
                .clicked()
            {
                action.step_out = true;
            }
            if ui
                .add_enabled(is_active, egui::Button::new("■ Stop"))
                .clicked()
            {
                action.stop = true;
            }
        });

        ui.separator();

        // ── Status ────────────────────────────────────────────────────────────
        let status_text = match &state {
            DebugSessionState::Idle => "Idle — press F5 to start",
            DebugSessionState::Preparing => "Preparing (build, debugger download)…",
            DebugSessionState::Launching => "Launching…",
            DebugSessionState::Running => "Running",
            DebugSessionState::Paused { .. } => "Paused",
            DebugSessionState::Terminated => "Terminated",
        };
        let p = unicorns_ui::Palette::of(ui);
        let status_color = match &state {
            DebugSessionState::Running => unicorns_ui::kit::readable(ui, p.success),
            DebugSessionState::Paused { .. } => unicorns_ui::kit::readable(ui, p.warning),
            DebugSessionState::Terminated => unicorns_ui::kit::readable(ui, p.error),
            _ => p.text_weak,
        };
        ui.label(RichText::new(status_text).color(status_color).size(11.0));
        ui.separator();

        // ── Call Stack ────────────────────────────────────────────────────────
        let frames = dap.call_stack();
        let selected = dap.selected_frame();
        let mut select_frame = None;
        if !frames.is_empty() {
            section_label(ui, "CALL STACK");
            ScrollArea::vertical()
                .id_salt("dap_call_stack")
                .max_height(120.0)
                .show(ui, |ui| {
                    for (i, frame) in frames.iter().enumerate() {
                        let label = format!(
                            "{}  {}:{}",
                            frame.name,
                            frame
                                .file
                                .as_ref()
                                .and_then(|f| f.file_name())
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            frame.line
                        );
                        let is_selected = i == selected;
                        let response = ui.selectable_label(
                            is_selected,
                            RichText::new(&label)
                                .size(11.0)
                                .color(frame_color(&unicorns_ui::Palette::of(ui), is_selected)),
                        );
                        if response.clicked() {
                            if i != selected {
                                select_frame = Some(i);
                            }
                            if let Some(ref file) = frame.file {
                                action.navigate_to =
                                    Some((file.clone(), frame.line.saturating_sub(1)));
                            }
                        }
                    }
                });
            ui.separator();
        }
        if let Some(i) = select_frame {
            dap.select_frame(i);
        }

        // ── Variables ────────────────────────────────────────────────────────
        // Rendering only borrows `dap`; expansions that need data are collected
        // and requested afterwards.
        let mut to_fetch: Vec<i64> = Vec::new();
        let scopes = dap.scopes();
        if !scopes.is_empty() {
            section_label(ui, "VARIABLES");
            ScrollArea::vertical()
                .id_salt("dap_variables")
                .max_height(220.0)
                .show(ui, |ui| {
                    for scope in scopes {
                        let id = ui.scope_id().with(("dap_scope", &scope.name));
                        egui::CollapsingHeader::new(RichText::new(&scope.name).size(11.0).strong())
                            .id_salt(id)
                            .default_open(!scope.expensive)
                            .show(ui, |ui| {
                                show_children(
                                    ui,
                                    dap,
                                    scope.variables_reference,
                                    id,
                                    0,
                                    &mut to_fetch,
                                );
                            });
                    }
                });
            ui.separator();
        }

        // ── Watch ────────────────────────────────────────────────────────────
        let mut remove_watch = None;
        let mut add_watch = None;
        section_label(ui, "WATCH");
        ScrollArea::vertical()
            .id_salt("dap_watch")
            .max_height(150.0)
            .show(ui, |ui| {
                for (i, expr) in dap.watches().iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.small_button("✕").on_hover_text("Remove watch").clicked() {
                            remove_watch = Some(i);
                        }
                        let id = ui.scope_id().with(("dap_watch", expr));
                        match dap.watch_result(expr) {
                            Some(WatchResult::Value {
                                value,
                                var_type,
                                variables_reference,
                            }) => {
                                let label =
                                    RichText::new(variable_label(expr, value, var_type.as_deref()))
                                        .size(11.0)
                                        .monospace();
                                if *variables_reference > 0 {
                                    ui.vertical(|ui| {
                                        egui::CollapsingHeader::new(label)
                                            .id_salt(id)
                                            .default_open(false)
                                            .show(ui, |ui| {
                                                show_children(
                                                    ui,
                                                    dap,
                                                    *variables_reference,
                                                    id,
                                                    0,
                                                    &mut to_fetch,
                                                );
                                            });
                                    });
                                } else {
                                    ui.label(label);
                                }
                            }
                            Some(WatchResult::Error(err)) => {
                                ui.label(RichText::new(expr).size(11.0).monospace());
                                ui.label(RichText::new(err).size(11.0).color(
                                    unicorns_ui::kit::readable(
                                        ui,
                                        unicorns_ui::Palette::of(ui).error,
                                    ),
                                ));
                            }
                            Some(WatchResult::Pending) | None => {
                                let hint = if is_paused { "…" } else { "not available" };
                                ui.label(RichText::new(expr).size(11.0).monospace());
                                let weak = unicorns_ui::Palette::of(ui).text_weak;
                                ui.label(RichText::new(hint).size(11.0).color(weak));
                            }
                        }
                    });
                }
            });
        ui.horizontal(|ui| {
            // Button first, right to left, so the field fills exactly what is
            // left: a row wider than the sidebar widens it every frame.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let add_clicked = ui.button("+").on_hover_text("Add watch").clicked();
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.new_watch)
                        .hint_text("Add expression to watch")
                        .desired_width(f32::INFINITY),
                );
                let submitted = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (add_clicked || submitted) && !self.new_watch.trim().is_empty() {
                    add_watch = Some(std::mem::take(&mut self.new_watch));
                    if submitted {
                        edit.request_focus();
                    }
                }
            });
        });
        ui.separator();

        for r in to_fetch {
            dap.request_variables(r);
        }
        if let Some(i) = remove_watch {
            dap.remove_watch(i);
        }
        if let Some(expr) = add_watch {
            dap.add_watch(&expr);
        }

        // ── Output log ────────────────────────────────────────────────────────
        let log = dap.output_log();
        if !log.is_empty() || is_active {
            ui.label(
                RichText::new("OUTPUT")
                    .size(10.0)
                    .color(unicorns_ui::Palette::of(ui).text_weak)
                    .strong(),
            );
            ScrollArea::vertical()
                .id_salt("dap_output")
                .stick_to_bottom(true)
                .max_height(150.0)
                .show(ui, |ui| {
                    for line in log.iter().rev().take(200).collect::<Vec<_>>().iter().rev() {
                        ui.label(RichText::new(line.as_str()).size(11.0).monospace());
                    }
                });
        }

        if !is_active && !is_running {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Set breakpoints by clicking in the gutter (F9),\nthen press F5 to start debugging.")
                    .color(unicorns_ui::Palette::of(ui).text_weak)
                    .size(11.0),
            );
        }

        action
    }
}

/// Nesting limit for structured variables (guards against cyclic object graphs).
const MAX_VARIABLE_DEPTH: usize = 12;

/// A call stack frame's text: the strong text for the selected one.
fn frame_color(p: &unicorns_ui::Palette, selected: bool) -> Color32 {
    if selected {
        p.text
    } else {
        p.text_weak
    }
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(10.0)
            .color(unicorns_ui::Palette::of(ui).text_weak)
            .strong(),
    );
}

/// `name: value (type)` — the type hint is omitted when unknown.
fn variable_label(name: &str, value: &str, var_type: Option<&str>) -> String {
    match var_type.filter(|t| !t.is_empty()) {
        Some(t) => format!("{name}: {value} ({t})"),
        None => format!("{name}: {value}"),
    }
}

/// Render the children of `variables_reference`. Only runs for expanded
/// nodes, so not-yet-fetched references are queued in `to_fetch` (lazy load).
fn show_children(
    ui: &mut egui::Ui,
    dap: &DapManager,
    variables_reference: i64,
    parent_id: egui::Id,
    depth: usize,
    to_fetch: &mut Vec<i64>,
) {
    let muted = |ui: &mut egui::Ui, text: &str| {
        ui.label(
            RichText::new(text)
                .size(11.0)
                .italics()
                .color(unicorns_ui::Palette::of(ui).text_weak),
        );
    };
    if variables_reference <= 0 {
        muted(ui, "No variables");
        return;
    }
    let Some(vars) = dap.children(variables_reference) else {
        if !dap.is_loading(variables_reference) {
            to_fetch.push(variables_reference);
        }
        muted(ui, "Loading…");
        return;
    };
    if vars.is_empty() {
        muted(ui, "No variables");
    }
    for v in vars {
        let label = RichText::new(variable_label(&v.name, &v.value, v.var_type.as_deref()))
            .size(11.0)
            .monospace();
        if v.variables_reference > 0 && depth < MAX_VARIABLE_DEPTH {
            // Keyed by name path (not reference) so expansions survive steps.
            let id = parent_id.with(&v.name);
            egui::CollapsingHeader::new(label)
                .id_salt(id)
                .default_open(false)
                .show(ui, |ui| {
                    show_children(ui, dap, v.variables_reference, id, depth + 1, to_fetch);
                });
        } else {
            ui.label(label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_frame::{RunFrame, ShowCtx};
    use egui::epaint::text::ByteRangeExt as _;

    fn light() -> unicorns_ui::Palette {
        unicorns_ui::Palette::family(egui::Theme::Light)
    }

    #[test]
    fn the_idle_panel_reads_on_the_light_palette() {
        let ctx = egui::Context::default();
        unicorns_ui::install_visuals(
            &ctx,
            &unicorns_ui::Palettes::family(),
            egui::ThemePreference::Light,
        );
        let mut panel = DebuggerPanel::new();
        let mut dap = DapManager::new();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(400.0, 800.0),
            )),
            ..Default::default()
        };
        let mut out = None;
        for _ in 0..2 {
            out = Some(ctx.run_test(raw.clone(), |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    panel.show(ui, &mut dap, None);
                });
            }));
        }
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, Color32)>) {
            match shape {
                egui::Shape::Text(t) => {
                    for s in &t.galley.job.sections {
                        out.push((
                            t.galley.job.text[s.byte_range.as_usize()].into(),
                            s.format.color,
                        ));
                    }
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut painted = Vec::new();
        for c in &out.unwrap().shapes {
            walk(&c.shape, &mut painted);
        }
        let ours =
            |t: &str| t.starts_with("Idle") || t == "WATCH" || t.starts_with("Set breakpoints");
        let texts: Vec<_> = painted.iter().filter(|(t, _)| ours(t)).collect();
        assert_eq!(texts.len(), 3, "{painted:?}");
        for (text, c) in texts {
            let ratio = unicorns_ui::color::contrast(*c, light().panel);
            assert!(ratio >= 4.5, "{text}: {c:?}: {ratio:.2}");
        }
    }

    #[test]
    fn stack_frames_read_on_the_light_palette() {
        for selected in [false, true] {
            let c = frame_color(&light(), selected);
            let ratio = unicorns_ui::color::contrast(c, light().panel);
            assert!(ratio >= 4.5, "selected {selected}: {c:?}: {ratio:.2}");
        }
        assert_ne!(frame_color(&light(), true), frame_color(&light(), false));
    }

    #[test]
    fn variable_label_includes_type_only_when_known() {
        assert_eq!(variable_label("x", "1", Some("int")), "x: 1 (int)");
        assert_eq!(variable_label("x", "1", Some("")), "x: 1");
        assert_eq!(variable_label("x", "1", None), "x: 1");
    }
}
