//! egui frames for tests.
//!
//! egui 0.38 asserts (in debug) that the texture deltas of a frame are
//! applied, and no renderer takes them in a test: [`RunFrame::run_test`]
//! drops them. Panels are shown in a `Ui` now: [`ShowCtx::show_ctx`] shows
//! one in the root `Ui` of a frame run with `run_test`.

use egui::{CentralPanel, Context, FullOutput, InnerResponse, Panel, RawInput, Ui};

pub trait RunFrame {
    /// One frame of `self` with `input`, its texture deltas dropped.
    fn run_test(&self, input: RawInput, body: impl FnMut(&Context)) -> FullOutput;
}

impl RunFrame for Context {
    fn run_test(&self, input: RawInput, body: impl FnMut(&Context)) -> FullOutput {
        let mut out = self.run_pass(input, body);
        out.textures_delta.clear();
        out
    }
}

pub trait ShowCtx {
    /// The panel shown in the root `Ui` of the frame `ctx` is running.
    fn show_ctx<R>(self, ctx: &Context, body: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R>;
}

impl ShowCtx for CentralPanel {
    fn show_ctx<R>(self, ctx: &Context, body: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        ctx.root_ui(|root| self.show(root, body))
    }
}

impl ShowCtx for Panel {
    fn show_ctx<R>(self, ctx: &Context, body: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        ctx.root_ui(|root| self.show(root, body))
    }
}

/// `input` with the modifier keys `modifiers` held from its start
/// (`RawInput` no longer carries them).
pub fn with_modifiers(mut input: RawInput, modifiers: egui::Modifiers) -> RawInput {
    input
        .events
        .insert(0, egui::Event::ModifiersChanged(modifiers));
    input
}
