# unicorns-ui Crate Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Create `unicorns-ui`, the Rust crate carrying the look shared by the Unicorns apps (palette, egui style, system font, frameless window, gradient title bar, tab strip, widget kit), in a new repository next to the apps.

**Architecture:** A library crate built from the code browsingUnicorns and sendingUnicorns already duplicate. Colors live in one `Palette` value (family defaults, or derived from three seed colors); `install` turns it into egui `Visuals` and stores it in egui's data so widgets read it back with `Palette::of(ui)`. Components (`TitleBar`, `TabStrip`, kit functions) draw with the palette and report what happened; apps keep their own logic.

**Tech Stack:** Rust (edition 2024, rust-version 1.89), egui 0.31, egui-phosphor 0.9, log 0.4.

**Spec:** `docs/superpowers/specs/2026-12-04-unicorns-ui-design.md` (sub-project 1). Coding Unicorns' move onto the crate is a separate plan, written once this crate is tagged.

**Sources copied from:** browsingUnicorns at `C:\Users\alexa\dev\perso\tools\browsingUnicorns`, commit `471bc70` (`src/ui/theme.rs`, `window_frame.rs`, `system_font.rs`, `panel_kit.rs`, `tab_strip.rs`, `tab_common.rs`).

**Repository rules:** no `Co-Authored-By` nor "Generated with" lines in commits. Commit on `main` of the new repository (it has no history yet). Don't push: the owner creates the GitHub repository and adds the remote (Task 11).

---

## File Structure

All paths relative to `C:\Users\alexa\dev\perso\unicornsUi`.

| File | Responsibility |
|---|---|
| `Cargo.toml` | Crate manifest, lints. |
| `src/lib.rs` | Module list, re-exports, `HAIRLINE`. |
| `src/color.rs` | Color math: `rgb`, `mix`, `perceived`, `luminance`, `contrast`, `readable_on`, `darken_until`. |
| `src/palette.rs` | `Palette`, `Palettes`, `family`, `from_seed`, storage in egui's data, `Palette::of`. |
| `src/style.rs` | `visuals`, `chrome_style`, `fonts`, `install`. |
| `src/system_font.rs` | The OS's UI font (copied). |
| `src/window.rs` | Frameless window resizing, fullscreen commands (copied). |
| `src/title_bar.rs` | `TitleBar`, window dragging, window buttons. |
| `src/tabs.rs` | `TabStrip`, `TabView`, `TabEvent`, `TabStripOutput`, drop slot math. |
| `src/kit.rs` | Widgets (copied from `panel_kit.rs`, colors from the palette) and `hover_fill`. |
| `src/test_util.rs` | Headless egui frame helpers for tests (`#[cfg(test)]`). |
| `.github/workflows/ci.yml` | fmt, clippy, tests on Windows, Linux, macOS. |
| `README.md`, `LICENSE`, `.gitignore`, `CHANGELOG.md` | Repository files. |

---

### Task 1: Repository scaffold

**Files:**
- Create: `Cargo.toml`, `src/lib.rs`, `.gitignore`, `LICENSE`, `README.md`, `CHANGELOG.md`, `.github/workflows/ci.yml`

- [ ] **Step 1: Create the folder and repository**

```bash
mkdir -p /c/Users/alexa/dev/perso/unicornsUi/src /c/Users/alexa/dev/perso/unicornsUi/.github/workflows
cd /c/Users/alexa/dev/perso/unicornsUi && git init -b main
rustc --version
```

Expected: `Initialized empty Git repository`, and a rustc version ≥ 1.89 (needed for edition 2024 let-chains, as in browsing). If older, run `rustup update stable`.

- [ ] **Step 2: Write `Cargo.toml`**

```toml
[package]
name = "unicorns-ui"
version = "0.1.0"
edition = "2024"
rust-version = "1.89"
license = "MIT"
description = "The look shared by the Unicorns apps: palette, egui style, title bar, tabs, widgets"
publish = false

[dependencies]
egui = "0.31"
egui-phosphor = "0.9"
log = "0.4"

[lints.rust]
unsafe_code = "forbid"
missing_debug_implementations = "warn"

[lints.clippy]
all = { level = "warn", priority = -1 }
```

- [ ] **Step 3: Write `src/lib.rs`**

```rust
//! The look shared by the Unicorns apps (browsingUnicorns, sendingUnicorns,
//! Coding Unicorns): the family's colors, egui's style, the system's font,
//! the frameless window, the gradient title bar, the tab strip and the
//! widgets of panels.
//!
//! An app calls [`install`] once with its [`Palettes`], then draws with the
//! components; every color comes from the [`Palette`], whose fields an app
//! may change before installing it.

pub mod color;
pub mod kit;
pub mod palette;
pub mod style;
pub mod system_font;
pub mod tabs;
#[cfg(test)]
mod test_util;
pub mod title_bar;
pub mod window;

pub use palette::{Palette, Palettes};
pub use style::{chrome_style, fonts, install, visuals};
pub use tabs::{TabEvent, TabStrip, TabStripOutput, TabView};
pub use title_bar::{TitleBar, WindowLabels};

/// Width of lines and outlines.
pub const HAIRLINE: f32 = 1.0;
```

- [ ] **Step 4: Write `.gitignore`, `LICENSE`, `README.md`, `CHANGELOG.md`**

`.gitignore`:
```
/target
```

`LICENSE`: the MIT license text with `Copyright (c) 2026 Alexandre Gambier` (same as browsingUnicorns' `LICENSE`; copy it and change nothing else).

`README.md`:
````markdown
# unicorns-ui

The look shared by the Unicorns apps — browsingUnicorns, sendingUnicorns and
Coding Unicorns: night purple and cyan, a gradient title bar without the
system's frame, the system's UI font, Phosphor icons.

```toml
unicorns-ui = { git = "https://github.com/Ajustor/unicornsUi", tag = "v0.1.0" }
```

```rust
let palettes = unicorns_ui::Palettes::family();
unicorns_ui::install(&ctx, &palettes, egui::ThemePreference::System);
```

An app changes any color of a `Palette` before installing it, or derives a
whole palette from three colors with `Palette::from_seed`.

Versions follow semver; while in 0.x, any visible or API change bumps the
minor version.
````

`CHANGELOG.md`:
```markdown
# Changelog

## [0.1.0] - 2026-12-04

### Added

- Palette (family colors, dark and light; derived from three seed colors),
  egui style, system font, frameless window, gradient title bar, tab strip
  and widget kit, taken from browsingUnicorns and sendingUnicorns.
```

- [ ] **Step 5: Write `.github/workflows/ci.yml`**

```yaml
name: CI

on:
  push:
    branches: [main]
  pull_request:

env:
  CARGO_TERM_COLOR: always

jobs:
  check:
    name: Check (${{ matrix.os }})
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
    steps:
      - uses: actions/checkout@v5
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --check
      - run: cargo clippy --all-targets -- -D warnings
      - run: cargo test
```

- [ ] **Step 6: Stub the modules so it builds**

Create each module as an empty file with its doc line, so `cargo check` passes; later tasks fill them in:

```bash
cd /c/Users/alexa/dev/perso/unicornsUi
for m in color kit palette style system_font tabs title_bar window test_util; do echo "//! $m" > src/$m.rs; done
```

Then temporarily comment out the `pub use` lines of `src/lib.rs` (each task restores the line of its module).

- [ ] **Step 7: Check and commit**

Run: `cargo check`
Expected: `Finished` with no error.

```bash
git add -A && git commit -m "chore: scaffold the unicorns-ui crate"
```

---

### Task 2: Color math

**Files:**
- Modify: `src/color.rs`

- [ ] **Step 1: Write the failing tests**

`src/color.rs`:
```rust
//! Color math: mixing, luminance and WCAG contrast.

use egui::Color32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_reads_a_hex_literal() {
        assert_eq!(rgb(0x5adcff), Color32::from_rgb(0x5a, 0xdc, 0xff));
    }

    #[test]
    fn mix_interpolates_and_clamps() {
        let (a, b) = (Color32::BLACK, Color32::WHITE);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(128, 128, 128));
        assert_eq!(mix(a, b, 3.0), b);
    }

    #[test]
    fn contrast_follows_wcag() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(Color32::WHITE, Color32::WHITE) - 1.0).abs() < 0.01);
        // #767676 on white is the classic 4.54:1.
        assert!((contrast(rgb(0x767676), Color32::WHITE) - 4.54).abs() < 0.02);
    }

    #[test]
    fn readable_on_moves_away_from_the_background_until_it_reads() {
        let bg = rgb(0x1c1430);
        let dim = rgb(0x3a246e);
        let fixed = readable_on(dim, bg, 4.5);
        assert!(contrast(fixed, bg) >= 4.5);
        // Already readable: unchanged.
        assert_eq!(readable_on(Color32::WHITE, bg, 4.5), Color32::WHITE);
        let light_bg = Color32::WHITE;
        assert!(contrast(readable_on(rgb(0x5adcff), light_bg, 4.5), light_bg) >= 4.5);
    }

    #[test]
    fn darken_until_keeps_the_hue() {
        let text = rgb(0xe9e4ff);
        let c = darken_until(rgb(0x5adcff), text, 4.5);
        assert!(contrast(text, c) >= 4.5);
        // Blue stays the strongest channel.
        assert!(c.b() >= c.g() && c.g() >= c.r());
    }

    #[test]
    fn perceived_tells_dark_from_light() {
        assert!(perceived(rgb(0x1e1e1e)) < 0.5);
        assert!(perceived(rgb(0xf6f6f6)) > 0.5);
    }
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test color`
Expected: compile errors, `cannot find function rgb` (and the others).

- [ ] **Step 3: Implement**

Insert above the `#[cfg(test)]` block of `src/color.rs`:

```rust
/// A color from a `0xRRGGBB` literal.
pub const fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Per-channel linear interpolation from `a` to `b`; `t` is clamped to
/// [0, 1]. Alpha is dropped (opaque result).
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Perceived brightness in [0, 1] (the weights of Rec. 601): below 0.5 a
/// background is dark.
pub fn perceived(c: Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

/// Relative luminance (WCAG 2), alpha ignored.
pub fn luminance(c: Color32) -> f32 {
    let channel = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
}

/// WCAG contrast ratio between two opaque colors (1 to 21).
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `fg`, mixed toward white on a dark `bg` (black on a light one) until it
/// reaches `min` contrast with `bg`.
pub fn readable_on(fg: Color32, bg: Color32, min: f32) -> Color32 {
    let toward = if perceived(bg) < 0.5 {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    (0..=20)
        .map(|i| mix(fg, toward, i as f32 / 20.0))
        .find(|c| contrast(*c, bg) >= min)
        .unwrap_or(toward)
}

/// `c` darkened (mixed toward black) until `text` reaches `min` contrast on
/// it; the hue is kept.
pub fn darken_until(c: Color32, text: Color32, min: f32) -> Color32 {
    (0..=20)
        .map(|i| mix(c, Color32::BLACK, i as f32 / 20.0))
        .find(|c| contrast(text, *c) >= min)
        .unwrap_or(Color32::BLACK)
}
```

- [ ] **Step 4: Run the tests**

Run: `cargo test color`
Expected: `6 passed`.

- [ ] **Step 5: Commit**

```bash
git add src/color.rs && git commit -m "feat: color math (mix, luminance, WCAG contrast)"
```

---

### Task 3: Palette — family colors

**Files:**
- Modify: `src/palette.rs`, `src/lib.rs` (restore `pub use palette::…`)

- [ ] **Step 1: Write the failing tests**

`src/palette.rs`:
```rust
//! The colors of an app, by role. The family's (night purple and cyan) are
//! the default; an app changes any of them, or derives a whole palette from
//! three seed colors.

use egui::{Color32, Theme};

use crate::color::{contrast, mix, rgb};

#[cfg(test)]
mod tests {
    use super::*;

    fn check_readable(p: &Palette) {
        let pairs = [
            ("text/bg", p.text, p.bg),
            ("text/panel", p.text, p.panel),
            ("text/side", p.text, p.side),
            ("accent_text/panel", p.accent_text, p.panel),
            ("chrome_text/night", p.chrome_text, p.night),
            ("chrome_text/night_deep", p.chrome_text, p.night_deep),
        ];
        for (name, fg, bg) in pairs {
            assert!(contrast(fg, bg) >= 4.5, "{name}: {:.2}", contrast(fg, bg));
        }
        for (i, stop) in p.gradient.iter().enumerate() {
            assert!(contrast(p.chrome_text, *stop) >= 4.5, "chrome_text/gradient[{i}]");
        }
        assert!(contrast(p.text_weak, p.panel) >= 3.0, "text_weak/panel");
    }

    #[test]
    fn family_palettes_are_readable() {
        check_readable(&Palette::family(Theme::Dark));
        check_readable(&Palette::family(Theme::Light));
    }

    #[test]
    fn family_keeps_browsing_and_sending_colors() {
        let d = Palette::family(Theme::Dark);
        assert!(d.dark);
        assert_eq!(d.gradient, [rgb(0x3a246e), rgb(0x5b3fa6), rgb(0x2a86a8)]);
        assert_eq!(d.panel, rgb(0x1c1430));
        assert_eq!(d.accent, rgb(0x5adcff));
        let l = Palette::family(Theme::Light);
        assert!(!l.dark);
        assert_eq!(l.panel, rgb(0xfaf8ff));
        assert_eq!(l.accent, rgb(0x5b3fa6));
        // The chrome is dark in both.
        assert_eq!(l.night, d.night);
    }

    #[test]
    fn palettes_pair_dark_and_light() {
        let ps = Palettes::family();
        assert!(ps.dark.dark && !ps.light.dark);
        assert_eq!(ps.get(Theme::Light).panel, ps.light.panel);
        let one = Palettes::same(Palette::family(Theme::Dark));
        assert_eq!(one.light.panel, one.dark.panel);
    }
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test palette`
Expected: compile errors, `cannot find type Palette`.

- [ ] **Step 3: Implement**

Insert above `#[cfg(test)]` in `src/palette.rs`:

```rust
/// Text on the chrome (the title bar's gradient, `night`).
pub const CHROME_TEXT: Color32 = rgb(0xe9e4ff);
pub const CHROME_TEXT_WEAK: Color32 = rgb(0xb9b0d8);

/// The colors of an app, by role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Whether this palette is for a dark theme.
    pub dark: bool,
    // Surfaces
    /// The main content: the editor, the page.
    pub bg: Color32,
    /// Panels and dialogs.
    pub panel: Color32,
    /// Side bars.
    pub side: Color32,
    /// A row or a button under the pointer.
    pub hover: Color32,
    pub border: Color32,
    /// Text fields.
    pub field: Color32,
    pub field_border: Color32,
    /// Buttons and choices inside a card, and under the pointer.
    pub control: Color32,
    pub control_hover: Color32,
    // Chrome: the title bar and what sits on it
    /// The title bar, left to right.
    pub gradient: [Color32; 3],
    /// Active tab on the gradient, toolbars.
    pub night: Color32,
    /// Fields on the chrome, status bar.
    pub night_deep: Color32,
    pub night_hover: Color32,
    pub chrome_text: Color32,
    pub chrome_text_weak: Color32,
    // Text and accents
    pub text: Color32,
    pub text_weak: Color32,
    /// Selection, links, focus.
    pub accent: Color32,
    /// The accent as text, readable on `panel`.
    pub accent_text: Color32,
    pub cyan: Color32,
    // Meaning
    pub error: Color32,
    pub warning: Color32,
    pub success: Color32,
}

const GRADIENT: [Color32; 3] = [rgb(0x3a246e), rgb(0x5b3fa6), rgb(0x2a86a8)];
const NIGHT: Color32 = rgb(0x241a3d);
const NIGHT_DEEP: Color32 = rgb(0x171126);
const NIGHT_HOVER: Color32 = rgb(0x3a2c63);

impl Palette {
    /// The family's colors: browsingUnicorns' and sendingUnicorns'.
    pub fn family(theme: Theme) -> Self {
        let chrome = |p: Self| Self {
            gradient: GRADIENT,
            night: NIGHT,
            night_deep: NIGHT_DEEP,
            night_hover: NIGHT_HOVER,
            chrome_text: CHROME_TEXT,
            chrome_text_weak: CHROME_TEXT_WEAK,
            ..p
        };
        match theme {
            Theme::Dark => chrome(Self {
                dark: true,
                bg: NIGHT,
                panel: rgb(0x1c1430),
                side: rgb(0x181129),
                hover: rgb(0x2a1f47),
                border: rgb(0x2f2350),
                field: rgb(0x140e24),
                field_border: rgb(0x3f3270),
                control: rgb(0x33285a),
                control_hover: rgb(0x3d3068),
                text: rgb(0xece7ff),
                text_weak: CHROME_TEXT_WEAK,
                accent: rgb(0x5adcff),
                accent_text: rgb(0xc4b5ff),
                cyan: rgb(0x5adcff),
                error: rgb(0xf28b82),
                warning: rgb(0xfdd663),
                success: rgb(0x81c995),
                ..Self::placeholder()
            }),
            Theme::Light => {
                let text = rgb(0x241b3d);
                let panel = rgb(0xfaf8ff);
                chrome(Self {
                    dark: false,
                    bg: Color32::WHITE,
                    panel,
                    side: rgb(0xf2eefc),
                    hover: rgb(0xefeaff),
                    border: rgb(0xe6e0f5),
                    field: Color32::WHITE,
                    field_border: rgb(0xe0d9f3),
                    control: rgb(0xefeaff),
                    control_hover: rgb(0xe4dcff),
                    text,
                    text_weak: mix(text, panel, 0.35),
                    accent: rgb(0x5b3fa6),
                    accent_text: rgb(0x5b3fa6),
                    cyan: rgb(0x0b6e8c),
                    error: rgb(0xc42b1c),
                    warning: rgb(0x9a6700),
                    success: rgb(0x1e7a3c),
                    ..Self::placeholder()
                })
            }
        }
    }

    /// Every field black: only a base for struct update syntax, every
    /// field being set by the caller.
    const fn placeholder() -> Self {
        let k = Color32::BLACK;
        Self {
            dark: true,
            bg: k,
            panel: k,
            side: k,
            hover: k,
            border: k,
            field: k,
            field_border: k,
            control: k,
            control_hover: k,
            gradient: [k; 3],
            night: k,
            night_deep: k,
            night_hover: k,
            chrome_text: k,
            chrome_text_weak: k,
            text: k,
            text_weak: k,
            accent: k,
            accent_text: k,
            cyan: k,
            error: k,
            warning: k,
            success: k,
        }
    }
}

/// The palettes of the dark and the light theme; egui shows the one of the
/// theme in use.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palettes {
    pub dark: Palette,
    pub light: Palette,
}

impl Palettes {
    /// The family's, following the system's theme.
    pub fn family() -> Self {
        Self {
            dark: Palette::family(Theme::Dark),
            light: Palette::family(Theme::Light),
        }
    }

    /// One palette whatever the theme (an app's own colors).
    pub fn same(palette: Palette) -> Self {
        Self {
            dark: palette,
            light: palette,
        }
    }

    pub fn get(&self, theme: Theme) -> &Palette {
        match theme {
            Theme::Dark => &self.dark,
            Theme::Light => &self.light,
        }
    }
}
```

Restore in `src/lib.rs`: `pub use palette::{Palette, Palettes};`

- [ ] **Step 4: Run the tests**

Run: `cargo test palette`
Expected: `3 passed`. If `family_palettes_are_readable` fails on `text_weak/panel` for light, raise the mix to keep ≥ 3.0 by lowering `0.35` (e.g. `0.30`) and rerun; report the value used.

- [ ] **Step 5: Commit**

```bash
git add src/palette.rs src/lib.rs && git commit -m "feat: the family palette, dark and light"
```

---

### Task 4: Palette — from three seed colors, and storage in egui

**Files:**
- Modify: `src/palette.rs`

- [ ] **Step 1: Write the failing tests**

Append inside `mod tests` of `src/palette.rs`:

```rust
    /// Coding Unicorns' presets: (bg, fg, accent).
    const PRESETS: [([u8; 3], [u8; 3], [u8; 3]); 5] = [
        ([30, 30, 30], [212, 212, 212], [0, 122, 204]),
        ([39, 40, 34], [248, 248, 242], [166, 226, 46]),
        ([0, 43, 54], [131, 148, 150], [38, 139, 210]),
        ([40, 44, 52], [171, 178, 191], [97, 175, 239]),
        ([246, 246, 246], [40, 40, 40], [0, 103, 184]),
    ];

    fn c([r, g, b]: [u8; 3]) -> Color32 {
        Color32::from_rgb(r, g, b)
    }

    #[test]
    fn seeds_give_readable_derived_colors() {
        for (bg, fg, accent) in PRESETS {
            let p = Palette::from_seed(c(bg), c(fg), c(accent));
            assert_eq!(p.bg, c(bg));
            assert_eq!(p.text, c(fg));
            assert_eq!(p.accent, c(accent));
            assert!(contrast(p.accent_text, p.panel) >= 4.5, "{bg:?}");
            for stop in p.gradient {
                assert!(contrast(p.chrome_text, stop) >= 4.5, "{bg:?} gradient");
            }
            assert!(contrast(p.chrome_text, p.night) >= 4.5, "{bg:?} night");
        }
    }

    #[test]
    fn a_light_seed_gives_a_light_palette() {
        let p = Palette::from_seed(c([246, 246, 246]), c([40, 40, 40]), c([0, 103, 184]));
        assert!(!p.dark);
        let d = Palette::from_seed(c([30, 30, 30]), c([212, 212, 212]), c([0, 122, 204]));
        assert!(d.dark);
    }

    #[test]
    fn the_gradient_keeps_the_accent_hue() {
        // Green accent (Monokai): green stays the strongest channel.
        let p = Palette::from_seed(c([39, 40, 34]), c([248, 248, 242]), c([166, 226, 46]));
        for stop in p.gradient {
            assert!(stop.g() >= stop.r() && stop.g() >= stop.b(), "{stop:?}");
        }
    }

    #[test]
    fn of_reads_back_the_installed_palette() {
        let ctx = egui::Context::default();
        let mut mine = Palette::family(Theme::Dark);
        mine.accent = Color32::RED;
        Palettes::same(mine).store(&ctx);
        assert_eq!(Palette::of_ctx(&ctx, Theme::Dark).accent, Color32::RED);
        // Nothing stored: the family's.
        let other = egui::Context::default();
        assert_eq!(Palette::of_ctx(&other, Theme::Light), Palette::family(Theme::Light));
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test palette`
Expected: compile errors, `no function or associated item named from_seed`.

- [ ] **Step 3: Implement**

Add to `impl Palette` in `src/palette.rs`:

```rust
    /// A palette from three seed colors: the background, the text and the
    /// accent. Surfaces are mixed from the background (lighter or darker as
    /// it is dark or light); the chrome stays dark, its gradient the accent
    /// darkened until the chrome's text reads on it.
    pub fn from_seed(bg: Color32, fg: Color32, accent: Color32) -> Self {
        use crate::color::{darken_until, perceived, readable_on};
        let dark = perceived(bg) < 0.5;
        let (toward, away) = if dark {
            (Color32::WHITE, Color32::BLACK)
        } else {
            (Color32::BLACK, Color32::WHITE)
        };
        let panel = mix(bg, away, 0.12);
        let gradient = [0.55, 0.30, 0.45]
            .map(|t| darken_until(mix(accent, Color32::BLACK, t), CHROME_TEXT, 4.5));
        let night = darken_until(mix(gradient[0], Color32::BLACK, 0.35), CHROME_TEXT, 4.5);
        let family = Self::family(if dark { Theme::Dark } else { Theme::Light });
        Self {
            dark,
            bg,
            panel,
            side: mix(bg, away, 0.20),
            hover: mix(bg, toward, 0.08),
            border: mix(bg, toward, 0.14),
            field: mix(bg, away, 0.30),
            field_border: mix(bg, toward, 0.22),
            control: mix(bg, toward, 0.12),
            control_hover: mix(bg, toward, 0.18),
            gradient,
            night,
            night_deep: mix(night, Color32::BLACK, 0.35),
            night_hover: mix(night, Color32::WHITE, 0.12),
            chrome_text: CHROME_TEXT,
            chrome_text_weak: CHROME_TEXT_WEAK,
            text: fg,
            text_weak: mix(fg, bg, 0.40),
            accent,
            accent_text: readable_on(accent, panel, 4.5),
            cyan: family.cyan,
            error: family.error,
            warning: family.warning,
            success: family.success,
        }
    }

    /// The palette installed for `theme` (the family's if none was).
    pub fn of_ctx(ctx: &egui::Context, theme: Theme) -> Self {
        ctx.data(|d| d.get_temp::<Palettes>(palettes_id()))
            .map_or_else(|| Self::family(theme), |ps| *ps.get(theme))
    }

    /// The palette of the theme `ui` is drawn with.
    pub fn of(ui: &egui::Ui) -> Self {
        let theme = if ui.visuals().dark_mode {
            Theme::Dark
        } else {
            Theme::Light
        };
        Self::of_ctx(ui.ctx(), theme)
    }
```

Add to `impl Palettes`:

```rust
    /// Keep them in `ctx`'s data, for [`Palette::of`].
    pub fn store(&self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(palettes_id(), *self));
    }
```

Add at module level:

```rust
fn palettes_id() -> egui::Id {
    egui::Id::new("unicorns-ui palettes")
}
```

- [ ] **Step 4: Run the tests**

Run: `cargo test palette`
Expected: `7 passed`.

- [ ] **Step 5: Commit**

```bash
git add src/palette.rs && git commit -m "feat: palettes from three seed colors, stored in egui's data"
```

---

### Task 5: Headless test helpers

**Files:**
- Modify: `src/test_util.rs`

- [ ] **Step 1: Write the helpers**

```rust
//! Run egui frames without a window, with pointer input.

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

pub const SCREEN: Rect = Rect::from_min_max(Pos2::ZERO, egui::pos2(800.0, 600.0));

/// One frame of `ctx` with `events`, `body` drawn in a central panel.
pub fn frame(ctx: &egui::Context, events: Vec<Event>, mut body: impl FnMut(&mut egui::Ui)) {
    let input = RawInput {
        screen_rect: Some(SCREEN),
        events,
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| body(ui));
    });
}

pub fn moved(at: Pos2) -> Event {
    Event::PointerMoved(at)
}

pub fn button(at: Pos2, button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos: at,
        button,
        pressed,
        modifiers: Modifiers::default(),
    }
}

/// Press then release `which` at `at` over two frames, `body` drawn in
/// each; returns what the second frame's `body` returned.
pub fn click<T>(
    ctx: &egui::Context,
    at: Pos2,
    which: PointerButton,
    mut body: impl FnMut(&mut egui::Ui) -> T,
) -> T {
    frame(ctx, vec![moved(at), button(at, which, true)], |ui| {
        body(ui);
    });
    let mut out = None;
    frame(ctx, vec![button(at, which, false)], |ui| out = Some(body(ui)));
    out.expect("the body ran")
}
```

- [ ] **Step 2: Check and commit**

Run: `cargo test --no-run`
Expected: builds.

```bash
git add src/test_util.rs && git commit -m "test: headless egui frame helpers"
```

---

### Task 6: Style — visuals, chrome style, fonts, install

**Files:**
- Modify: `src/style.rs`, `src/system_font.rs`, `src/lib.rs` (restore `pub use style::…`)

- [ ] **Step 1: Copy the system font module**

Copy `C:\Users\alexa\dev\perso\tools\browsingUnicorns\src\ui\system_font.rs` to `src/system_font.rs` unchanged, except:
- first doc line: `//! The operating system's interface font, read from its usual place: an`
  `//! app then looks like the system's other apps.`
- in the test `takes_the_first_readable_font`, the temp dir prefix `bu-font-` becomes `uu-font-`.

- [ ] **Step 2: Write the failing tests**

`src/style.rs`:
```rust
//! egui's look from a palette: visuals, the chrome's style, fonts.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Theme, ThemePreference, Visuals};

use crate::HAIRLINE;
use crate::palette::{Palette, Palettes};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visuals_take_the_palette() {
        let p = Palette::family(Theme::Dark);
        let v = visuals(&p);
        assert!(v.dark_mode);
        assert_eq!(v.panel_fill, p.panel);
        assert_eq!(v.extreme_bg_color, p.field);
        assert_eq!(v.override_text_color, Some(p.text));
        assert_eq!(v.selection.stroke.color, p.accent);
        assert_eq!(v.widgets.inactive.corner_radius, CornerRadius::same(8));
        assert!(!visuals(&Palette::family(Theme::Light)).dark_mode);
    }

    #[test]
    fn install_sets_both_themes_and_stores_the_palettes() {
        let ctx = egui::Context::default();
        let mut ps = Palettes::family();
        ps.dark.panel = Color32::RED;
        install(&ctx, &ps, ThemePreference::Dark);
        assert_eq!(ctx.style().visuals.panel_fill, Color32::RED);
        assert_eq!(Palette::of_ctx(&ctx, Theme::Dark).panel, Color32::RED);
        ctx.set_theme(ThemePreference::Light);
        assert_eq!(ctx.style().visuals.panel_fill, ps.light.panel);
    }

    #[test]
    fn fonts_have_the_icons() {
        let f = fonts();
        assert!(f.font_data.keys().any(|k| k.contains("phosphor")));
    }
}
```

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test style`
Expected: compile errors, `cannot find function visuals`.

- [ ] **Step 4: Implement**

Insert above `#[cfg(test)]` in `src/style.rs`:

```rust
/// egui's visuals for `p`: browsing's and sending's, colors from the palette.
pub fn visuals(p: &Palette) -> Visuals {
    let mut v = if p.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let radius = CornerRadius::same(8);
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.hover;
    v.window_stroke = Stroke::new(HAIRLINE, p.border);
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(HAIRLINE, p.accent);
    v.window_corner_radius = CornerRadius::same(10);
    v.menu_corner_radius = radius;
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = radius;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(HAIRLINE, p.border);
    v.widgets.inactive.weak_bg_fill = p.hover;
    v.widgets.inactive.bg_fill = p.hover;
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(HAIRLINE, p.accent.gamma_multiply(0.6));
    v.widgets.active.weak_bg_fill = p.accent.gamma_multiply(0.5);
    v.widgets.active.bg_fill = p.accent.gamma_multiply(0.5);
    if !p.dark {
        v.widgets.inactive.bg_stroke = Stroke::new(HAIRLINE, p.field_border);
    }
    v
}

/// The style of what is drawn on the chrome (the title bar's gradient,
/// `night`): always dark, the chrome's text.
pub fn chrome_style(ui: &mut egui::Ui, p: &Palette) {
    let v = ui.visuals_mut();
    *v = visuals(&Palette {
        dark: true,
        ..Palette::family(Theme::Dark)
    });
    v.override_text_color = Some(p.chrome_text);
    v.panel_fill = p.night;
    v.extreme_bg_color = p.night_deep;
    v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    v.widgets.inactive.bg_fill = p.night_deep;
    v.widgets.inactive.bg_stroke = Stroke::new(HAIRLINE, p.field_border);
    v.widgets.hovered.weak_bg_fill = p.night_hover;
    v.widgets.hovered.bg_fill = p.night_deep;
    v.widgets.hovered.bg_stroke = Stroke::new(HAIRLINE, p.field_border);
    v.widgets.active.bg_stroke = Stroke::new(HAIRLINE, p.cyan);
    v.selection.stroke = Stroke::new(HAIRLINE, p.cyan);
    v.widgets.noninteractive.fg_stroke = Stroke::new(HAIRLINE, p.chrome_text_weak);
}

/// egui's fonts with the system's UI font first, then Phosphor's icons. An
/// app adds its own (a monospace font…) to what this returns.
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    match crate::system_font::load() {
        Some((path, bytes)) => {
            log::info!("font: {}", path.display());
            fonts.font_data.insert(
                "system".into(),
                std::sync::Arc::new(FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "system".into());
        }
        None => log::warn!("font: no system interface font, egui's own is used"),
    }
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
}

/// Install the look: fonts, both themes' visuals, the theme preference,
/// spacing and scroll bars, and the palettes for [`Palette::of`]. Call once
/// at startup, and again when the palettes change (no need to call
/// `set_fonts` again then: use [`install_visuals`]).
pub fn install(ctx: &egui::Context, palettes: &Palettes, theme: ThemePreference) {
    ctx.set_fonts(fonts());
    install_visuals(ctx, palettes, theme);
}

/// Everything [`install`] does but the fonts.
pub fn install_visuals(ctx: &egui::Context, palettes: &Palettes, theme: ThemePreference) {
    ctx.set_visuals_of(Theme::Dark, visuals(&palettes.dark));
    ctx.set_visuals_of(Theme::Light, visuals(&palettes.light));
    ctx.set_theme(theme);
    ctx.all_styles_mut(|s| {
        s.spacing.button_padding = egui::vec2(8.0, 4.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.scroll.floating_width = 6.0;
        s.spacing.scroll.bar_width = 12.0;
    });
    palettes.store(ctx);
}
```

Restore in `src/lib.rs`: `pub use style::{chrome_style, fonts, install, install_visuals, visuals};`

- [ ] **Step 5: Run the tests**

Run: `cargo test style system_font`
Expected: all pass (`fonts_have_the_icons`: the phosphor key is `"phosphor"` in egui-phosphor 0.9; if the assertion fails, print `f.font_data.keys()` and match the actual key).

- [ ] **Step 6: Commit**

```bash
git add src/style.rs src/system_font.rs src/lib.rs && git commit -m "feat: egui style from a palette, system font, install"
```

---

### Task 7: Frameless window

**Files:**
- Modify: `src/window.rs`

- [ ] **Step 1: Copy the module**

Copy `C:\Users\alexa\dev\perso\tools\browsingUnicorns\src\ui\window_frame.rs` to `src/window.rs` unchanged (its two tests come with it).

- [ ] **Step 2: Run the tests**

Run: `cargo test window`
Expected: `2 passed` (`edges_and_corners_are_found`, `a_maximized_window_is_restored_around_full_screen`).

- [ ] **Step 3: Commit**

```bash
git add src/window.rs && git commit -m "feat: frameless window resizing and fullscreen commands"
```

---

### Task 8: Title bar

**Files:**
- Modify: `src/title_bar.rs`, `src/lib.rs` (restore `pub use title_bar::…`)

- [ ] **Step 1: Write the failing tests**

`src/title_bar.rs`:
```rust
//! The title bar: the gradient, the app's icon, what the app puts in it,
//! and the window's buttons. Its empty space moves the window (double
//! click: maximize or restore).

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Painter, Rect, Sense, TextureHandle, ViewportCommand};
use egui_phosphor::regular as icon;

use crate::palette::Palette;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{SCREEN, frame};

    #[test]
    fn content_gets_the_room_between_icon_and_buttons() {
        let ctx = egui::Context::default();
        let p = Palette::family(egui::Theme::Dark);
        let mut room = Rect::NOTHING;
        frame(&ctx, vec![], |ui| {
            TitleBar::new(&p).show(ui, |ui| room = ui.max_rect());
        });
        assert!(room.left() > SCREEN.left());
        if cfg!(target_os = "macos") {
            assert!(room.left() >= MACOS_BUTTONS);
        } else {
            assert!(room.right() <= SCREEN.right() - WINDOW_BUTTONS + 1.0, "{room:?}");
        }
    }

    #[test]
    fn gradient_mesh_has_two_vertices_per_stop() {
        let ctx = egui::Context::default();
        let p = Palette::family(egui::Theme::Dark);
        frame(&ctx, vec![], |ui| {
            let mesh = gradient_mesh(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(90.0, 30.0)), &p.gradient);
            assert_eq!(mesh.vertices.len(), 6);
            assert_eq!(mesh.indices.len(), 12);
            let _ = ui;
        });
    }

    #[test]
    fn labels_default_to_english() {
        let l = WindowLabels::default();
        assert_eq!((l.close, l.maximize, l.restore, l.minimize), ("Close", "Maximize", "Restore", "Minimize"));
    }
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test title_bar`
Expected: compile errors, `cannot find struct TitleBar`.

- [ ] **Step 3: Implement**

Insert above `#[cfg(test)]` in `src/title_bar.rs`:

```rust
/// Room left of the content for macOS's window buttons, drawn by the system
/// over the bar.
pub const MACOS_BUTTONS: f32 = 72.0;
/// Width of the window's buttons (Windows, Linux).
pub const WINDOW_BUTTONS: f32 = 3.0 * 46.0;

/// The window buttons' tooltips, for apps with translations.
#[derive(Debug, Clone, Copy)]
pub struct WindowLabels {
    pub close: &'static str,
    pub maximize: &'static str,
    pub restore: &'static str,
    pub minimize: &'static str,
}

impl Default for WindowLabels {
    fn default() -> Self {
        Self {
            close: "Close",
            maximize: "Maximize",
            restore: "Restore",
            minimize: "Minimize",
        }
    }
}

/// The title bar, drawn in a top panel without margins.
#[derive(Debug)]
pub struct TitleBar<'a> {
    palette: &'a Palette,
    icon: Option<&'a TextureHandle>,
    height: f32,
    labels: WindowLabels,
}

impl<'a> TitleBar<'a> {
    pub fn new(palette: &'a Palette) -> Self {
        Self {
            palette,
            icon: None,
            height: 36.0,
            labels: WindowLabels::default(),
        }
    }

    /// The app's icon, at the bar's left.
    pub fn icon(mut self, icon: Option<&'a TextureHandle>) -> Self {
        self.icon = icon;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn labels(mut self, labels: WindowLabels) -> Self {
        self.labels = labels;
        self
    }

    /// Draw the bar across `ui`, `content` in the room between the icon and
    /// the window's buttons, in the chrome's style.
    pub fn show<R>(self, ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui) -> R) -> R {
        let rect = Rect::from_min_size(
            ui.max_rect().min,
            egui::vec2(ui.max_rect().width(), self.height),
        );
        ui.painter().add(gradient_mesh(rect, &self.palette.gradient));
        // Sensed first: the widgets drawn after get their own clicks.
        drag_window_by(ui, rect);
        let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(
            egui::Layout::left_to_right(egui::Align::Center),
        ));
        crate::style::chrome_style(&mut bar, self.palette);
        if cfg!(target_os = "macos") {
            bar.add_space(MACOS_BUTTONS);
        } else {
            bar.add_space(10.0);
        }
        if let Some(icon) = self.icon {
            bar.add(egui::Image::new(icon).fit_to_exact_size(egui::vec2(18.0, 18.0)));
            bar.add_space(6.0);
        }
        let buttons = if cfg!(target_os = "macos") {
            0.0
        } else {
            WINDOW_BUTTONS
        };
        let room = Rect::from_min_max(
            egui::pos2(bar.cursor().left(), rect.top()),
            egui::pos2(rect.right() - buttons, rect.bottom()),
        );
        let mut middle = bar.new_child(
            egui::UiBuilder::new()
                .max_rect(room)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let out = content(&mut middle);
        if !cfg!(target_os = "macos") {
            let right = Rect::from_min_max(egui::pos2(rect.right() - buttons, rect.top()), rect.max);
            let mut ui_buttons = bar.new_child(
                egui::UiBuilder::new()
                    .max_rect(right)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            window_buttons(&mut ui_buttons, self.palette, &self.labels);
        }
        ui.allocate_rect(rect, Sense::hover());
        out
    }
}

/// The gradient over `rect`, left to right through `stops`.
pub fn gradient_mesh(rect: Rect, stops: &[Color32]) -> Mesh {
    let mut mesh = Mesh::default();
    let last = stops.len().saturating_sub(1).max(1);
    for (i, color) in stops.iter().enumerate() {
        let x = egui::lerp(rect.left()..=rect.right(), i as f32 / last as f32);
        for y in [rect.top(), rect.bottom()] {
            mesh.vertices.push(Vertex {
                pos: egui::pos2(x, y),
                uv: WHITE_UV,
                color: *color,
            });
        }
    }
    for i in 0..last as u32 {
        let (tl, bl, tr, br) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        mesh.add_triangle(tl, bl, tr);
        mesh.add_triangle(tr, bl, br);
    }
    mesh
}

/// Paint the gradient over `rect`.
pub fn paint_gradient(painter: &Painter, rect: Rect, stops: &[Color32]) {
    painter.add(gradient_mesh(rect, stops));
}

/// `rect`, sensed under what is drawn over it: dragged, it moves the
/// window; double-clicked, it maximizes or restores it.
pub fn drag_window_by(ui: &egui::Ui, rect: Rect) {
    let bar = ui.interact(rect, ui.id().with("title bar"), Sense::click_and_drag());
    if bar.double_clicked() {
        let maximized = ui.ctx().input(|i| i.viewport().maximized == Some(true));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    } else if bar.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// Close, maximize or restore, minimize (right to left), as tall as `ui`.
pub fn window_buttons(ui: &mut egui::Ui, p: &Palette, labels: &WindowLabels) {
    let ctx = ui.ctx().clone();
    let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
    ui.spacing_mut().item_spacing.x = 0.0;
    let height = ui.available_height().max(30.0);
    let text = p.chrome_text;
    let mut button = |glyph: &str, tip: &str, danger: bool| {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(46.0, height), Sense::click());
        if response.hovered() {
            let fill = if danger {
                Color32::from_rgb(0xc4, 0x2b, 0x1c)
            } else {
                Color32::from_white_alpha(36)
            };
            ui.painter().rect_filled(rect, 0.0, fill);
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            glyph,
            egui::FontId::proportional(15.0),
            text,
        );
        response.on_hover_text(tip).clicked()
    };
    if button(icon::X, labels.close, true) {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    let (glyph, tip) = if maximized {
        (icon::COPY_SIMPLE, labels.restore)
    } else {
        (icon::SQUARE, labels.maximize)
    };
    if button(glyph, tip, false) {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }
    if button(icon::MINUS, labels.minimize, false) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
    }
}
```

Restore in `src/lib.rs`: `pub use title_bar::{TitleBar, WindowLabels};`

- [ ] **Step 4: Run the tests**

Run: `cargo test title_bar`
Expected: `3 passed`.

- [ ] **Step 5: Commit**

```bash
git add src/title_bar.rs src/lib.rs && git commit -m "feat: gradient title bar with the app's icon and window buttons"
```

---

### Task 9: Tab strip

**Files:**
- Modify: `src/tabs.rs`, `src/lib.rs` (restore `pub use tabs::…`)

- [ ] **Step 1: Write the failing tests**

`src/tabs.rs`:
```rust
//! A row of tabs, on the title bar's gradient or in a panel: the app gives
//! what each tab shows and gets what was done to them.

use egui::{Color32, CornerRadius, Id, Rect, RichText, ScrollArea, Sense};
use egui_phosphor::regular as icon;

use crate::palette::Palette;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{click, frame};
    use egui::PointerButton;

    fn views(n: usize) -> Vec<(u64, String)> {
        (0..n as u64).map(|k| (k, format!("file_{k}.rs"))).collect()
    }

    fn run(ui: &mut egui::Ui, strip: &TabStrip, tabs: &[(u64, String)], active: u64) -> TabStripOutput {
        let p = Palette::family(egui::Theme::Dark);
        let views: Vec<TabView> = tabs
            .iter()
            .map(|(k, label)| TabView {
                key: *k,
                active: *k == active,
                label,
                icon: None,
                modified: *k == 1,
                tooltip: None,
            })
            .collect();
        strip.show(ui, &views, &p, |_, _| {}, |_| {})
    }

    #[test]
    fn drop_slot_finds_the_gap_and_the_new_index() {
        let rects: Vec<Rect> = (0..4)
            .map(|i| Rect::from_min_size(egui::pos2(i as f32 * 100.0, 0.0), egui::vec2(100.0, 30.0)))
            .collect();
        // Tab 0 dragged right of tab 2's middle: lands after tab 2.
        assert_eq!(drop_slot(&rects, 0, 260.0), (3, 2));
        // Tab 3 dragged to the far left: first.
        assert_eq!(drop_slot(&rects, 3, -10.0), (0, 0));
        // Over itself: no move.
        assert_eq!(drop_slot(&rects, 1, 150.0), (1, 1));
    }

    #[test]
    fn shrunk_width_shares_the_room_within_bounds() {
        assert_eq!(shrunk_width(1000.0, 2, 40.0, 210.0), 210.0);
        let w = shrunk_width(600.0, 10, 40.0, 210.0);
        assert!(w < 210.0 && w > 40.0, "{w}");
        assert_eq!(shrunk_width(100.0, 50, 40.0, 210.0), 40.0);
    }

    #[test]
    fn tabs_that_do_not_shrink_keep_their_width_and_scroll() {
        let ctx = egui::Context::default();
        let strip = TabStrip::new(Id::new("t"));
        let mut few = TabStripOutput::default();
        frame(&ctx, vec![], |ui| few = run(ui, &strip, &views(3), 0));
        let mut many = TabStripOutput::default();
        frame(&ctx, vec![], |ui| many = run(ui, &strip, &views(30), 0));
        assert_eq!(few.tab_rects[0].width(), many.tab_rects[0].width());
        // 30 tabs don't fit in 800 points: the strip scrolls.
        assert!(many.tab_rects.last().unwrap().right() > 800.0);
    }

    #[test]
    fn shrinking_tabs_get_narrower() {
        let ctx = egui::Context::default();
        let strip = TabStrip { shrink: true, ..TabStrip::new(Id::new("s")) };
        let mut few = TabStripOutput::default();
        frame(&ctx, vec![], |ui| few = run(ui, &strip, &views(2), 0));
        let mut many = TabStripOutput::default();
        frame(&ctx, vec![], |ui| many = run(ui, &strip, &views(8), 0));
        assert!(many.tab_rects[0].width() < few.tab_rects[0].width());
    }

    #[test]
    fn clicks_activate_and_middle_clicks_close() {
        let ctx = egui::Context::default();
        let strip = TabStrip::new(Id::new("c"));
        let tabs = views(3);
        let mut layout = TabStripOutput::default();
        frame(&ctx, vec![], |ui| layout = run(ui, &strip, &tabs, 0));
        let second = layout.tab_rects[2].center();
        let out = click(&ctx, second, PointerButton::Primary, |ui| run(ui, &strip, &tabs, 0));
        assert!(out.events.contains(&TabEvent::Activate(2)), "{:?}", out.events);
        let out = click(&ctx, second, PointerButton::Middle, |ui| run(ui, &strip, &tabs, 0));
        assert!(out.events.contains(&TabEvent::Close(2)), "{:?}", out.events);
    }
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test tabs`
Expected: compile errors, `cannot find struct TabStrip`.

- [ ] **Step 3: Implement**

Insert above `#[cfg(test)]` in `src/tabs.rs`:

```rust
/// What a tab shows.
#[derive(Debug, Clone, Copy)]
pub struct TabView<'a> {
    /// The app's key for the tab, given back in [`TabEvent`]s.
    pub key: u64,
    pub active: bool,
    pub label: &'a str,
    /// A Phosphor glyph (or any text) before the label.
    pub icon: Option<&'a str>,
    /// Unsaved: a dot in place of the cross, until the pointer is over it.
    pub modified: bool,
    pub tooltip: Option<&'a str>,
}

/// What was done to the tabs this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabEvent {
    Activate(u64),
    Close(u64),
    /// Dragged from index `from` to index `to` (indexes in the slice given).
    Move { from: usize, to: usize },
}

#[derive(Debug, Clone, Default)]
pub struct TabStripOutput {
    pub events: Vec<TabEvent>,
    /// Where each tab is, in the order given.
    pub tab_rects: Vec<Rect>,
}

/// A row of tabs.
#[derive(Debug, Clone, Copy)]
pub struct TabStrip {
    pub id: Id,
    /// Tabs share the room down to `min_width` before scrolling (browsing);
    /// otherwise each keeps its natural width up to `max_width` (Coding).
    pub shrink: bool,
    /// On the title bar's gradient (else in a panel, the active tab on `bg`).
    pub on_gradient: bool,
    pub min_width: f32,
    pub max_width: f32,
}

const TAB_CORNERS: CornerRadius = CornerRadius {
    nw: 10,
    ne: 10,
    sw: 0,
    se: 0,
};
const SPACING: f32 = 3.0;
/// Room kept right of the tabs for `trailing`.
const TRAILING: f32 = 36.0;

impl TabStrip {
    pub fn new(id: Id) -> Self {
        Self {
            id,
            shrink: false,
            on_gradient: false,
            min_width: 40.0,
            max_width: 210.0,
        }
    }

    /// Draw `tabs`; `context_menu(ui, key)` fills a tab's right-click menu,
    /// `trailing` draws after the last tab (a + button, a split button).
    pub fn show(
        &self,
        ui: &mut egui::Ui,
        tabs: &[TabView],
        p: &Palette,
        mut context_menu: impl FnMut(&mut egui::Ui, u64),
        trailing: impl FnOnce(&mut egui::Ui),
    ) -> TabStripOutput {
        let mut out = TabStripOutput::default();
        let (active_fill, text, weak, hover) = if self.on_gradient {
            (p.night, p.chrome_text, p.chrome_text_weak, Color32::from_white_alpha(28))
        } else {
            (p.bg, p.text, p.text_weak, p.hover)
        };
        let room = (ui.available_width() - TRAILING).max(0.0);
        let width = self
            .shrink
            .then(|| shrunk_width(room, tabs.len(), self.min_width, self.max_width));
        let newly_active = newly_active(ui, self.id, tabs);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            ui.style_mut().always_scroll_the_only_direction = true;
            ScrollArea::horizontal()
                .id_salt(self.id)
                .auto_shrink([true, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_width(room)
                .drag_to_scroll(false)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let mut dragged = None;
                        for (i, tab) in tabs.iter().enumerate() {
                            let ink = if tab.active { text } else { weak };
                            let response = self.tab(ui, tab, ink, active_fill, width, &mut out.events);
                            if !tab.active && response.contains_pointer() {
                                ui.painter().rect_filled(response.rect, TAB_CORNERS, hover);
                            }
                            if response.clicked() {
                                out.events.push(TabEvent::Activate(tab.key));
                            }
                            if response.middle_clicked() {
                                out.events.push(TabEvent::Close(tab.key));
                            }
                            response.context_menu(|ui| context_menu(ui, tab.key));
                            let response = match tab.tooltip {
                                Some(tip) => response.on_hover_text(tip),
                                None => response,
                            };
                            if tab.active && newly_active {
                                response.scroll_to_me(None);
                            }
                            if response.dragged() || response.drag_stopped() {
                                dragged = Some((i, response.drag_stopped()));
                            }
                            out.tab_rects.push(response.rect);
                        }
                        if let Some((from, dropped)) = dragged {
                            self.drag(ui, &out.tab_rects, from, dropped, p, &mut out.events);
                        }
                    });
                });
            trailing(ui);
        });
        out
    }

    /// One tab: icon, label, the cross (or the unsaved dot).
    fn tab(
        &self,
        ui: &mut egui::Ui,
        tab: &TabView,
        ink: Color32,
        active_fill: Color32,
        width: Option<f32>,
        events: &mut Vec<TabEvent>,
    ) -> egui::Response {
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt((self.id, tab.key))
                .sense(Sense::click_and_drag()),
            |ui| {
                let fill = if tab.active {
                    active_fill
                } else {
                    Color32::TRANSPARENT
                };
                egui::Frame::NONE
                    .fill(fill)
                    .corner_radius(TAB_CORNERS)
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 8,
                        top: 7,
                        bottom: 7,
                    })
                    .show(ui, |ui| {
                        match width {
                            Some(w) => ui.set_width(w - 20.0),
                            None => ui.set_max_width(self.max_width - 20.0),
                        }
                        ui.horizontal(|ui| {
                            if let Some(glyph) = tab.icon {
                                ui.add(egui::Label::new(RichText::new(glyph).color(ink)).selectable(false));
                            }
                            ui.add(
                                egui::Label::new(RichText::new(tab.label).color(ink))
                                    .selectable(false)
                                    .truncate(),
                            );
                            let hovered = ui.rect_contains_pointer(ui.max_rect());
                            let glyph = if tab.modified && !hovered {
                                "●"
                            } else {
                                icon::X
                            };
                            let close = ui.add(
                                egui::Button::new(RichText::new(glyph).color(ink.gamma_multiply(0.7)).small())
                                    .frame(false),
                            );
                            if close.clicked() {
                                events.push(TabEvent::Close(tab.key));
                            }
                        });
                    });
            },
        )
        .response
    }

    /// A tab being dragged: a bar where it would land; dropped, it moves.
    fn drag(
        &self,
        ui: &egui::Ui,
        rects: &[Rect],
        from: usize,
        dropped: bool,
        p: &Palette,
        events: &mut Vec<TabEvent>,
    ) {
        let Some(pointer) = ui.ctx().pointer_latest_pos() else {
            return;
        };
        let (slot, to) = drop_slot(rects, from, pointer.x);
        if to == from {
            return;
        }
        if dropped {
            events.push(TabEvent::Move { from, to });
            return;
        }
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let x = rects
            .get(slot)
            .map_or(rects[rects.len() - 1].right() + 1.5, |r| r.left() - 1.5);
        ui.painter()
            .vline(x, rects[from].y_range(), egui::Stroke::new(3.0_f32, p.cyan));
    }
}

/// Where a tab dragged from index `from` goes when the pointer is at `x`:
/// the gap it is over (after the tabs whose middle is left of `x`), and its
/// index once moved there.
fn drop_slot(rects: &[Rect], from: usize, x: f32) -> (usize, usize) {
    let slot = rects.iter().filter(|r| r.center().x < x).count();
    let to = if slot > from { slot - 1 } else { slot };
    (slot, to)
}

/// Each tab's width when `tabs` of them share `room`, within bounds.
fn shrunk_width(room: f32, tabs: usize, min: f32, max: f32) -> f32 {
    if tabs == 0 {
        return max;
    }
    (room / tabs as f32 - SPACING).clamp(min, max)
}

/// Whether the active tab changed since the last frame (it is then scrolled
/// into view, once: the user may scroll away from it).
fn newly_active(ui: &egui::Ui, id: Id, tabs: &[TabView]) -> bool {
    let active = tabs.iter().find(|t| t.active).map(|t| t.key);
    let shown = id.with("active tab");
    ui.data_mut(|d| {
        let changed = d.get_temp::<Option<u64>>(shown) != Some(active);
        d.insert_temp(shown, active);
        changed
    })
}
```

Restore in `src/lib.rs`: `pub use tabs::{TabEvent, TabStrip, TabStripOutput, TabView};`

- [ ] **Step 4: Run the tests**

Run: `cargo test tabs`
Expected: `5 passed`. If `clicks_activate_and_middle_clicks_close` reports a `Close` from the cross instead of `Activate`, the click point hit the close button: use `layout.tab_rects[2].left() + 20.0` (over the label) as the click point.

- [ ] **Step 5: Commit**

```bash
git add src/tabs.rs src/lib.rs && git commit -m "feat: tab strip, shrinking or scrolling, with drag to reorder"
```

---

### Task 10: Widget kit

**Files:**
- Modify: `src/kit.rs`

- [ ] **Step 1: Copy `panel_kit.rs`**

Copy `C:\Users\alexa\dev\perso\tools\browsingUnicorns\src\ui\panel_kit.rs` to `src/kit.rs`, then apply exactly these changes:

1. Replace the header doc and imports with:
   ```rust
   //! The building blocks of panels: cards, switches, segmented choices,
   //! list rows, buttons, the search field. Colors from [`Palette::of`].

   use egui::{Color32, CornerRadius, Margin, Response, RichText, Sense, Stroke, TextEdit, UiBuilder};
   use egui_phosphor::regular as icon;

   use crate::HAIRLINE;
   use crate::palette::Palette;
   ```
2. Delete `pub const ACCENT` and use `Palette::of(ui).gradient[1]` where `ACCENT` was used (badges, switches, the chosen segment, `icon_tabs`).
3. Delete `site_badge` (browsing-only: it uses `domain::GroupColor`).
4. Replace each `theme::…` use, in the function where it is, with the palette field (`let p = Palette::of(ui);` at the top of the function):

   | browsing | kit |
   |---|---|
   | `theme::HAIRLINE` | `HAIRLINE` |
   | `card_colors`: `(theme::NIGHT, theme::dark::BORDER)` / `(Color32::WHITE, theme::light::BORDER)` | `(p.bg, p.border)` when `p.dark`, else `(Color32::WHITE, p.border)` |
   | `accent_text`: `0xc4b5ff` / `theme::light::ACCENT` | `p.accent_text` |
   | `cyan_text`: `theme::CYAN` / `0x0b6e8c` | `p.cyan` |
   | `ok_text`: `readable(ui, group_color(Green))` | `p.success` |
   | `hover_color`: `theme::NIGHT_HOVER` / `theme::light::HOVER` | `p.night_hover` when `p.dark`, else `p.hover` |
   | `card_frame`: `(0x33285a, 0x3d3068, OMNIBOX_STROKE)` / `(light::HOVER, 0xe4dcff, light::FIELD_BORDER)` | `(p.control, p.control_hover, p.field_border)` |
   | `field`: `(dark::FIELD, OMNIBOX_STROKE)` / `(light::FIELD, light::FIELD_BORDER)` | `(p.field, p.field_border)` |
   | `theme::NIGHT_DEEP` (text on a badge) | `p.night_deep` |
   | `theme::OMNIBOX_STROKE` (switch off) | `p.field_border` |
   | `theme::CYAN` (`icon_tabs` dot) | `p.cyan` |
   | `theme::hover_fill(…)` | `hover_fill(…)` (step 2) |

5. Keep `readable` as it is (it uses no theme constant).

- [ ] **Step 2: Add `hover_fill`**

Append to `src/kit.rs` (copied from browsing's `theme.rs`, unchanged but for its path):

```rust
/// `add`'s button with a light fill under the pointer (darker while
/// pressed), and the pointing hand.
pub fn hover_fill(
    ui: &mut egui::Ui,
    add: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    // Reserved before the button, so that the background is under it.
    let background = ui.painter().add(egui::Shape::Noop);
    let response = add(ui);
    if response.hovered() && response.enabled() {
        let pressed = response.is_pointer_button_down_on();
        let fill = match (ui.visuals().dark_mode, pressed) {
            (true, false) => Color32::from_white_alpha(30),
            (true, true) => Color32::from_white_alpha(56),
            (false, false) => Color32::from_black_alpha(18),
            (false, true) => Color32::from_black_alpha(36),
        };
        ui.painter().set(
            background,
            egui::epaint::RectShape::filled(response.rect.expand(2.0), CornerRadius::same(6), fill),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}
```

- [ ] **Step 3: Write a smoke test of every widget**

Append to `src/kit.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::frame;

    #[test]
    fn every_widget_draws_with_the_installed_palette() {
        let ctx = egui::Context::default();
        crate::install(&ctx, &crate::Palettes::family(), egui::ThemePreference::Dark);
        let mut on = true;
        let mut text = String::from("query");
        frame(&ctx, vec![], |ui| {
            card(ui, icon::GEAR, "Title", Some("hint"), |ui| {
                switch_row(ui, "Switch", Some("tip"), &mut on);
                segmented(ui, &[(icon::SUN, "Light"), (icon::MOON, "Dark")], 0);
                primary_button(ui, "Save", true);
                danger_button(ui, "Delete", true);
                search_field(ui, &mut text, "Search");
                chip(ui, "chip", Color32::RED);
                list_row(ui, |ui| {
                    ui.label("row");
                });
            });
            empty_state(ui, icon::TRAY, "Nothing here");
            icon_tabs(ui, &[(icon::HOUSE, "Home", false), (icon::GEAR, "Settings", true)], 0);
            assert_eq!(accent_text(ui), Palette::family(egui::Theme::Dark).accent_text);
        });
    }
}
```

If a widget's signature in the copied file differs from this call (the file is the source of truth), adapt the call to it, not the widget.

- [ ] **Step 4: Run the tests and lints**

Run: `cargo test kit && cargo clippy --all-targets -- -D warnings`
Expected: the test passes; no clippy warning. Fix any `unused` import left from the copy.

- [ ] **Step 5: Commit**

```bash
git add src/kit.rs && git commit -m "feat: widget kit (cards, switches, buttons, fields), colors from the palette"
```

---

### Task 11: Release v0.1.0

**Files:** none changed.

- [ ] **Step 1: Full check**

Run: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
Expected: no diff, no warning, every test passes.

- [ ] **Step 2: Ask the owner for the remote**

Stop and ask: "The crate is ready in `C:\Users\alexa\dev\perso\unicornsUi`. Has the GitHub repository `Ajustor/unicornsUi` been created? Give me its URL to add as `origin`." Wait for the answer.

- [ ] **Step 3: Push and tag**

```bash
cd /c/Users/alexa/dev/perso/unicornsUi
git remote add origin <URL given>
git push -u origin main
git tag v0.1.0 && git push origin v0.1.0
gh run list --limit 1
```

Expected: the CI run of `main` starts; watch it with `gh run watch <id> --exit-status` and report its result (all three OS green).
