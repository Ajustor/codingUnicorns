use crate::ui::theme::{Palette, Spacing};

/// The shared material for every floating element (autocomplete, hover, palette, find).
/// Gives all popups the same fill / border / rounding / shadow.
pub fn popup_frame(palette: Palette, spacing: Spacing) -> egui::Frame {
    egui::Frame::new()
        .fill(palette.surface_raised)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(egui::CornerRadius::same(spacing.round_md as u8))
        .inner_margin(egui::Margin::same(spacing.xs as i8))
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 8,
            spread: 0,
            color: egui::Color32::from_black_alpha(60),
        })
}

/// A small centred modal. Returns `Some(true)` if confirmed, `Some(false)` if cancelled,
/// `None` while still open. Caller clears its trigger state on a `Some(_)`.
pub fn confirm_dialog(
    ctx: &egui::Context,
    palette: Palette,
    title: &str,
    message: &str,
) -> Option<bool> {
    choice_dialog(ctx, palette, "confirm_modal", title, message, |ui| {
        unicorns_ui::kit::danger_button(ui, "Delete", true)
    })
}

/// Like [`confirm_dialog`], for a non-destructive action named `action`.
pub fn action_dialog(
    ctx: &egui::Context,
    palette: Palette,
    id: &str,
    title: &str,
    message: &str,
    action: &str,
) -> Option<bool> {
    choice_dialog(ctx, palette, id, title, message, |ui| {
        unicorns_ui::kit::primary_button(ui, action, true)
    })
}

/// A modal with Cancel and the button `confirm` draws: `Some(true)` /
/// `Some(false)` once chosen, `None` while open.
fn choice_dialog(
    ctx: &egui::Context,
    palette: Palette,
    id: &str,
    title: &str,
    message: &str,
    confirm: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> Option<bool> {
    // egui::Modal renders a dimming, input-blocking backdrop, so clicks/keys can't
    // reach the editor or file tree behind it — a real modal, unlike a bare Window.
    let modal = egui::Modal::new(egui::Id::unique(id)).show(ctx, |ui| {
        ui.set_max_width(360.0);
        ui.heading(title);
        ui.add_space(8.0);
        ui.label(egui::RichText::new(message).color(palette.text));
        ui.add_space(12.0);
        let mut choice: Option<bool> = None;
        ui.horizontal(|ui| {
            let cancel = ui.button("Cancel");
            let confirm = confirm(ui);
            // Focus the confirm button unless Tab moved to Cancel: Enter then
            // confirms, and the editor behind, which takes back a free focus,
            // can't get the key.
            if !cancel.has_focus() && !confirm.has_focus() {
                confirm.request_focus();
            }
            if cancel.clicked() {
                choice = Some(false);
            }
            if confirm.clicked() {
                choice = Some(true);
            }
        });
        choice
    });
    let mut result = modal.inner;
    // Backdrop click or Escape → treat as cancel.
    if result.is_none() && modal.should_close() {
        result = Some(false);
    }
    result
}

pub struct Toast {
    pub message: String,
    pub born: std::time::Instant,
}

const TOAST_TTL_MS: u128 = 2000;
const TOAST_FADE_MS: u128 = 400;
/// Longer toasts wrap at this width.
const TOAST_MAX_WIDTH: f32 = 520.0;

/// Draw active toasts bottom-centre and drop expired ones. Returns true if any remain
/// (so the caller can request a repaint).
pub fn render_toasts(
    ctx: &egui::Context,
    palette: Palette,
    spacing: Spacing,
    toasts: &mut Vec<Toast>,
) -> bool {
    toasts.retain(|t| t.born.elapsed().as_millis() < TOAST_TTL_MS);
    if toasts.is_empty() {
        return false;
    }
    egui::Area::new(egui::Id::unique("toasts"))
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -48.0])
        .show(ctx, |ui| {
            for t in toasts.iter() {
                let elapsed = t.born.elapsed().as_millis();
                let remaining = TOAST_TTL_MS.saturating_sub(elapsed);
                let a = if remaining < TOAST_FADE_MS {
                    (remaining as f32 / TOAST_FADE_MS as f32 * 255.0) as u8
                } else {
                    255
                };
                let color = egui::Color32::from_rgba_unmultiplied(
                    palette.text.r(),
                    palette.text.g(),
                    palette.text.b(),
                    a,
                );
                // Laid out here, at a fixed maximum width: a label would wrap
                // to the area's remembered width, which stays tiny after a
                // frame in a small window (e.g. at startup) — a few letters
                // per line.
                let font = egui::TextStyle::Body.resolve(ui.style());
                let galley =
                    ui.fonts_mut(|f| f.layout(t.message.clone(), font, color, TOAST_MAX_WIDTH));
                popup_frame(palette, spacing).show(ui, |ui| {
                    ui.add(egui::Label::new(galley).selectable(false));
                });
                ui.add_space(spacing.sm);
            }
        });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_frame::{RunFrame, ShowCtx};
    use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Sense};
    use std::time::{Duration, Instant};

    fn palette() -> Palette {
        Palette::from_theme(&crate::config::Config::default().theme)
    }

    fn input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0))),
            events,
            // Without it, no widget ever has the keyboard focus.
            focused: true,
            ..Default::default()
        }
    }

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_texts(s, out)),
            _ => {}
        }
    }

    fn texts(out: &egui::FullOutput) -> Vec<String> {
        let mut t = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut t);
        }
        t
    }

    fn toast(msg: &str, age: Duration) -> Toast {
        Toast {
            message: msg.into(),
            born: Instant::now().checked_sub(age).expect("monotonic clock"),
        }
    }

    #[test]
    fn popup_frame_uses_palette_and_spacing() {
        let p = palette();
        let s = Spacing::default();
        let f = popup_frame(p, s);
        assert_eq!(f.fill, p.surface_raised);
        assert_eq!(f.stroke, egui::Stroke::new(1.0_f32, p.border));
        assert_eq!(f.corner_radius, egui::CornerRadius::same(s.round_md as u8));
        assert_eq!(f.inner_margin, egui::Margin::same(s.xs as i8));
        assert_eq!(f.shadow.offset, [0, 2]);
        assert_eq!(f.shadow.blur, 8);
        assert_eq!(f.shadow.color, egui::Color32::from_black_alpha(60));
    }

    /// Run `render_toasts` for two frames (a new Area is invisible on its first frame);
    /// returns the second frame's (result, painted texts).
    fn run_toasts(toasts: &mut Vec<Toast>) -> (bool, Vec<String>) {
        let ctx = egui::Context::default();
        let mut result = (false, Vec::new());
        for _ in 0..2 {
            let mut any = false;
            let out = ctx.run_test(input(vec![]), |ctx| {
                any = render_toasts(ctx, palette(), Spacing::default(), toasts);
            });
            result = (any, texts(&out));
        }
        result
    }

    /// Width of each painted toast text after `frames` frames.
    fn toast_text_widths(toasts: &mut Vec<Toast>, frames: usize) -> Vec<(String, usize, f32)> {
        // As in the app: its fonts and theme, a large window, side panels.
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::ui::theme::app_fonts());
        let config = crate::config::Config::default();
        let mut sizes = Vec::new();
        for frame in 0..frames {
            // First frames in a tiny window (minimised / being restored),
            // then full size.
            let size = if frame < 3 {
                egui::vec2(60.0, 1150.0)
            } else {
                egui::vec2(2000.0, 1150.0)
            };
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                ..Default::default()
            };
            let out = ctx.run_test(raw, |ctx| {
                let (p, sp) = crate::ui::theme::apply_theme(ctx, &config);
                egui::Panel::left("a")
                    .exact_size(48.0)
                    .show_ctx(ctx, |_| {});
                egui::Panel::left("b")
                    .exact_size(180.0)
                    .show_ctx(ctx, |_| {});
                egui::CentralPanel::default().show_ctx(ctx, |_| {});
                render_toasts(ctx, p, sp, toasts);
            });
            sizes = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some((
                        t.galley.text().to_string(),
                        t.galley.rows.len(),
                        t.galley.rect.width(),
                    )),
                    _ => None,
                })
                .collect();
        }
        sizes
    }

    /// The toast area is anchored bottom-centre: wrapping its text to the
    /// previous frame's width shrank it every frame, down to a few letters
    /// per line.
    #[test]
    fn toasts_keep_their_width() {
        let long = "Could not uninstall unicorns.docker-lang: the process cannot access the \
                    file because it is being used by another process (os error 32)";
        let mut toasts = vec![
            toast("Coding Unicorns 0.10.8 is up to date", Duration::ZERO),
            toast(long, Duration::ZERO),
        ];
        let sizes = toast_text_widths(&mut toasts, 12);
        assert_eq!(sizes.len(), 2, "{sizes:?}");
        assert_eq!(sizes[0].1, 1, "short message on one line: {sizes:?}");
        assert!(
            sizes[1].1 <= 3,
            "long message wraps at a readable width: {sizes:?}"
        );
        assert!(sizes[1].2 > 300.0, "{sizes:?}");
    }

    #[test]
    fn no_toasts_returns_false() {
        let mut toasts = Vec::new();
        let (any, painted) = run_toasts(&mut toasts);
        assert!(!any);
        assert!(painted.is_empty());
    }

    #[test]
    fn fresh_toasts_render_and_request_repaint() {
        let mut toasts = vec![
            toast("Saved", Duration::ZERO),
            toast("Copied", Duration::ZERO),
        ];
        let (any, painted) = run_toasts(&mut toasts);
        assert!(any);
        assert_eq!(toasts.len(), 2);
        assert_eq!(painted, ["Saved", "Copied"]);
    }

    #[test]
    fn expired_toasts_are_dropped() {
        let mut toasts = vec![
            toast("old", Duration::from_millis(2500)),
            toast("new", Duration::ZERO),
            toast("ancient", Duration::from_secs(60)),
        ];
        let (any, painted) = run_toasts(&mut toasts);
        assert!(any);
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].message, "new");
        assert_eq!(painted, ["new"]);

        let mut only_old = vec![toast("old", Duration::from_millis(TOAST_TTL_MS as u64))];
        let (any, painted) = run_toasts(&mut only_old);
        assert!(!any, "a toast is gone exactly at its TTL");
        assert!(only_old.is_empty());
        assert!(painted.is_empty());
    }

    #[test]
    fn fading_toast_is_still_shown() {
        // Within the last TOAST_FADE_MS of its life.
        let mut toasts = vec![toast("fading", Duration::from_millis(1800))];
        let (any, painted) = run_toasts(&mut toasts);
        assert!(any);
        assert_eq!(painted, ["fading"]);
    }

    /// Drives `confirm_dialog` frame by frame on one context.
    struct Dialog {
        ctx: egui::Context,
    }

    impl Dialog {
        fn frame(&self, events: Vec<Event>) -> (Option<bool>, Vec<String>) {
            let mut r = None;
            let out = self.ctx.run_test(input(events), |ctx| {
                r = confirm_dialog(ctx, palette(), "Delete file?", "This cannot be undone.");
            });
            (r, texts(&out))
        }

        /// Focusable click-only widgets (the buttons), left to right.
        fn buttons(&self) -> Vec<Rect> {
            let mut b: Vec<Rect> = self.ctx.viewport(|vp| {
                let w = &vp.prev_pass.widgets;
                w.layer_ids()
                    .flat_map(|l| w.get_layer(l))
                    .filter(|r| {
                        r.sense.is_focusable() && r.sense.senses_click() && !r.sense.senses_drag()
                    })
                    .map(|r| r.rect)
                    .collect()
            });
            b.sort_by(|a, b| a.left().partial_cmp(&b.left()).unwrap());
            b
        }

        fn click(&self, pos: Pos2) -> Option<bool> {
            let press = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let (a, _) = self.frame(vec![Event::PointerMoved(pos), press(true)]);
            assert!(a.is_none(), "press alone must not decide");
            self.frame(vec![press(false)]).0
        }
    }

    fn dialog() -> Dialog {
        let d = Dialog {
            ctx: egui::Context::default(),
        };
        // Modal fades in; let it settle so its widgets are laid out.
        for _ in 0..3 {
            let (r, _) = d.frame(vec![]);
            assert!(r.is_none(), "stays open with no input");
        }
        d
    }

    #[test]
    fn confirm_dialog_shows_title_message_and_buttons() {
        let d = dialog();
        let (r, painted) = d.frame(vec![]);
        assert!(r.is_none());
        for t in ["Delete file?", "This cannot be undone.", "Cancel", "Delete"] {
            assert!(
                painted.iter().any(|p| p == t),
                "missing {t:?} in {painted:?}"
            );
        }
        assert_eq!(d.buttons().len(), 2);
    }

    #[test]
    fn confirm_dialog_delete_confirms() {
        let d = dialog();
        let b = d.buttons();
        assert_eq!(d.click(b[1].center()), Some(true));
    }

    #[test]
    fn confirm_dialog_cancel_button_cancels() {
        let d = dialog();
        let b = d.buttons();
        assert_eq!(d.click(b[0].center()), Some(false));
    }

    #[test]
    fn confirm_dialog_escape_cancels() {
        let d = dialog();
        let (r, _) = d.frame(vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }]);
        assert_eq!(r, Some(false));
    }

    /// The text and fill colors of every painted shape.
    fn collect_colors(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
        match shape {
            egui::Shape::Text(t) => {
                out.extend(t.galley.job.sections.iter().map(|s| s.format.color));
                out.push(t.fallback_color);
            }
            egui::Shape::Rect(r) => out.push(r.fill),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_colors(s, out)),
            _ => {}
        }
    }

    #[test]
    fn confirm_dialog_delete_is_drawn_in_the_danger_red() {
        let d = dialog();
        let out = d.ctx.run_test(input(vec![]), |ctx| {
            confirm_dialog(ctx, palette(), "Delete file?", "This cannot be undone.");
        });
        let mut colors = Vec::new();
        for c in &out.shapes {
            collect_colors(&c.shape, &mut colors);
        }
        let red = unicorns_ui::Palette::family(d.ctx.theme()).error;
        assert!(colors.contains(&red), "{red:?} not painted in {colors:?}");
    }

    fn press(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn confirm_dialog_enter_confirms() {
        let d = dialog();
        let (r, _) = d.frame(vec![press(Key::Enter, Modifiers::NONE)]);
        assert_eq!(r, Some(true));
    }

    #[test]
    fn confirm_dialog_enter_on_cancel_after_tab_cancels() {
        let d = dialog();
        d.frame(vec![press(Key::Tab, Modifiers::SHIFT)]);
        d.frame(vec![]);
        let (r, _) = d.frame(vec![press(Key::Enter, Modifiers::NONE)]);
        assert_eq!(r, Some(false));
    }

    #[test]
    fn confirm_dialog_takes_the_focus_from_widgets_behind_it() {
        // Like the code editor: an area that takes the focus back whenever no
        // widget holds it, and reads raw key events while it has it.
        let ctx = egui::Context::default();
        let mut enters_behind = 0;
        let mut run = |open: bool, events: Vec<Event>| {
            let _ = ctx.run_test(input(events), |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    let r = ui.allocate_response(egui::vec2(200.0, 200.0), Sense::click());
                    if ui.memory(|m| m.focused()).is_none() {
                        r.request_focus();
                    }
                    if r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        enters_behind += 1;
                    }
                });
                if open {
                    let _ = confirm_dialog(ctx, palette(), "Delete file?", "Sure?");
                }
            });
        };
        run(false, vec![]);
        run(false, vec![]);
        for _ in 0..3 {
            run(true, vec![]);
        }
        run(true, vec![press(Key::Enter, Modifiers::NONE)]);
        assert_eq!(enters_behind, 0, "Enter must not reach the widget behind");
    }

    #[test]
    fn confirm_dialog_backdrop_click_cancels() {
        let d = dialog();
        assert_eq!(d.click(Pos2::new(5.0, 5.0)), Some(false));
    }

    #[test]
    fn dialogs_use_the_familys_buttons() {
        fn fills(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Rect(r) => out.push(r.fill),
                egui::Shape::Vec(v) => v.iter().for_each(|s| fills(s, out)),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut painted = Vec::new();
        // The modal fades in (its layer's opacity tints the fills): look at
        // a frame once it is fully shown.
        for _ in 0..30 {
            painted.clear();
            let out = ctx.run_test(input(vec![]), |ctx| {
                action_dialog(ctx, palette(), "t", "Title", "Message", "Open");
            });
            for c in &out.shapes {
                fills(&c.shape, &mut painted);
            }
        }
        let primary = unicorns_ui::Palette::family(egui::Theme::Dark).gradient[1];
        assert!(painted.contains(&primary), "{painted:?}");
    }
}
