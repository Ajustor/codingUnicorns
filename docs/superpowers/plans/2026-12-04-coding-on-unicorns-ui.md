# Coding Unicorns on unicorns-ui Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move Coding Unicorns onto the shared `unicorns-ui` crate: the family's frameless window with a gradient title bar (app icon, File/View/Git/Help menus, `project · branch`, window buttons), family-style tabs in each editor pane that never shrink, the family palette as the new default theme preset "unicorns", every other preset and custom colors driving the whole palette, and release it as 0.31.0.

**Architecture:** `unicorns-ui` (git dependency, tag `v0.2.0`) owns the look: `Palette` / `Palettes`, `install_with_fonts` (once, at startup, with Coding's fonts added to `unicorns_ui::fonts()`), `install_visuals` (each frame, from `ui::theme::apply_theme`), `TitleBar`, `TabStrip`, `window::resize_edges`, `kit`. Coding keeps its own `ui::theme::Palette` (the IDE's colors used by ~300 call sites) but derives it from the crate's palette, which it now carries in a new `ui` field. Config gets a default preset `unicorns` and a one-time migration of the old default `dark`. `TabManager` keeps its state and API; only its drawing moves to `TabStrip`, whose `TabEvent`s map onto the existing actions.

**Tech Stack:** Rust (edition 2021 app, toolchain ≥ 1.89), eframe/egui 0.31, egui-phosphor 0.9, unicorns-ui 0.2.0 (egui 0.31, edition 2024).

**Spec:** `docs/superpowers/specs/2026-12-04-unicorns-ui-design.md`, sub-project 2. The spec says "released as 0.30.0"; 0.30.0 already shipped (bracket folding), so this ships as the next minor, 0.31.0 (Task 12).

**Crate API used (v0.2.0, read from `C:\Users\alexa\dev\perso\unicornsUi\src`):**

| Item | Signature |
|---|---|
| `unicorns_ui::Palette` | `Copy + PartialEq + Debug`; fields `dark, bg, panel, side, hover, border, field, field_border, control, control_hover, gradient: [Color32; 3], night, night_deep, night_hover, chrome_text, chrome_text_weak, close_hover, text, text_weak, accent, accent_text, cyan, error, warning, success` |
| | `Palette::family(egui::Theme) -> Palette`, `Palette::from_seed(bg, fg, accent) -> Palette`, `Palette::of(&Ui) -> Palette`, `Palette::of_ctx(&Context, Theme) -> Palette` |
| `unicorns_ui::Palettes` | `{ dark, light }`, `Palettes::family()`, `Palettes::same(Palette)`, `PartialEq + Debug` |
| `unicorns_ui::fonts()` | `-> FontDefinitions` (system UI font first in Proportional, egui's, Phosphor) |
| `unicorns_ui::install_with_fonts(ctx, &Palettes, ThemePreference, FontDefinitions)` | once at startup |
| `unicorns_ui::install_visuals(ctx, &Palettes, ThemePreference)` | cheap; resets `item_spacing`, `button_padding`, `interact_size.y`, scroll bar widths |
| `unicorns_ui::TitleBar::new(&Palette).icon(Option<&TextureHandle>).height(f32).show(ui, \|ui\| …) -> R` | default height 36 |
| `unicorns_ui::TabStrip { id, shrink, on_gradient, min_width, max_width }`, `TabStrip::new(Id)` (shrink false, on_gradient false, 40, 210) | |
| `TabStrip::show(&self, ui, &[TabView], &Palette, context_menu: impl FnMut(&mut Ui, u64), trailing: impl FnOnce(&mut Ui)) -> TabStripOutput` | |
| `unicorns_ui::TabView { key: u64, active, label: &str, icon: Option<&str>, icon_color: Option<Color32>, modified, tooltip: Option<&str> }` | |
| `unicorns_ui::TabEvent::{Activate(u64), Close(u64), Move { from, to }}`, `TabStripOutput { events, tab_rects }` | |
| `unicorns_ui::window::resize_edges(ctx)` | no-op on macOS, maximized or full screen |
| `unicorns_ui::color::{readable_on, contrast}` | `readable_on(fg, bg, min) -> Color32`, `contrast(a, b) -> f32` |
| `unicorns_ui::kit::{segmented, switch_row, primary_button, danger_button, icon_button}` | `segmented(ui, &[(&str, &str)], usize) -> Option<usize>`, `switch_row(ui, &str, Option<&str>, &mut bool) -> bool`, `primary_button(ui, impl Into<String>, bool) -> Response`, `danger_button(…)`, `icon_button(ui, impl Into<WidgetText>, &str) -> Response` |
| `unicorns_ui::system_font::load()` | `-> Option<(PathBuf, Vec<u8>)>` |

**Commands.** Run from `C:\Users\alexa\dev\perso\writingUnicorns` in Git Bash. sccache is not installed, so every cargo command clears the wrapper:

- tests: `RUSTC_WRAPPER= cargo test` (about 1530 tests today, all must pass at the end of every task)
- one test: `RUSTC_WRAPPER= cargo test <name_filter>`
- lints: `RUSTC_WRAPPER= cargo clippy --all-targets -- -D warnings`
- format: `cargo fmt --check` (run `cargo fmt` first when it complains)

The user's CLAUDE.md asks to prefix shell commands with `rtk` (for example `RUSTC_WRAPPER= rtk cargo test`, `rtk git commit`); it only filters output.

**Repository rules:** commit only when executing this plan task by task (the steps say when); no `Co-Authored-By` nor "Generated with" lines. Work on a branch made from `master` (for example `feat/coding-on-unicorns-ui`), not on `docs/unicorns-ui-spec`.

---

## File Structure

| File | Change | Responsibility after the change |
|---|---|---|
| `Cargo.toml`, `Cargo.lock` | Modify | `unicorns-ui` git dependency pinned to `v0.2.0`; `rust-version = "1.89"`; version 0.31.0 (Task 12). |
| `src/config/mod.rs` | Modify | `UNICORNS_THEME`, `Theme` default `unicorns` (+ `PartialEq, Eq`), `Config::theme_migrated`, `Config::migrate_theme`, migration in `load_from`. |
| `src/ui/theme.rs` | Modify | `ui_palette`, `ui_palettes` (preset → crate palette), `Palette { ui, … }` derived with `Palette::from_ui`, `app_fonts` on top of `unicorns_ui::fonts()`, `apply_theme` through `install_visuals`. |
| `src/main.rs` | Modify | `install_with_fonts` once; `viewport()` frameless (macOS: transparent title bar); `app_icon_texture()`. |
| `src/editor/highlight.rs` | Modify | `TokenKind::color_on(bg)`: token colors readable on the editor background. |
| `src/editor/mod.rs` | Modify | Editor background, text and minimap accent from the palette; tokens through `color_on`. |
| `src/terminal/mod.rs` | Modify | `show_content` takes the crate palette instead of the config. |
| `src/tabs/mod.rs` | Modify | `TabManager::show` draws with `TabStrip` (`shrink: false`), maps `TabEvent`s; `move_tab`; removed `seen_active`/`reveal`. |
| `src/ui/title_bar.rs` | Create | Coding's title bar: `MenuAction`, `menus`, `project_name`, `project_and_branch`, `is_markdown`, `show`. |
| `src/ui/mod.rs` | Modify | `pub mod title_bar;` |
| `src/app/mod.rs` | Modify | `app_icon: Option<egui::TextureHandle>` field. |
| `src/ui/layout.rs` | Modify | Title bar instead of `menu_bar`; palette colors instead of seed colors; `pane_tabs`/`pane_button` instead of `tab_bar_button`; status bar frame; `resize_edges`. |
| `src/ui/statusbar.rs` | Modify | `night_deep` fill, `chrome_text_weak` text. |
| `src/ui/widgets.rs` | Modify | Confirmation dialogs use `kit::danger_button` / `kit::primary_button`. |
| `src/ui/settings.rs` | Modify | Theme picker on `kit::segmented` with the Unicorns preset first; switches; custom colors leave the Unicorns preset. |
| `CHANGELOG.md`, `CHANGELOG.fr.md` | Modify | 0.31.0 entries, kept in step. |

---

### Task 1: Depend on unicorns-ui v0.2.0

**Files:**
- Modify: `Cargo.toml:5` (`rust-version`), `Cargo.toml` `[dependencies]`
- Modify: `Cargo.lock` (generated)
- Test: `src/ui/theme.rs` (tests module)

- [ ] **Step 1: Write the failing test**

Add at the end of the `mod tests` block of `src/ui/theme.rs` (before its closing `}`):

```rust
    #[test]
    fn the_shared_look_crate_is_linked() {
        let family = unicorns_ui::Palette::family(egui::Theme::Dark);
        assert!(family.dark);
        assert_eq!(family.gradient.len(), 3);
    }
```

- [ ] **Step 2: Run it to see it fail**

Run: `RUSTC_WRAPPER= cargo test the_shared_look_crate_is_linked`
Expected: compile error `use of undeclared crate or module 'unicorns_ui'`.

- [ ] **Step 3: Add the dependency**

In `Cargo.toml`, change `rust-version = "1.85"` to:

```toml
rust-version = "1.89"
```

(the crate is edition 2024 with `rust-version = "1.89"`; CI already builds with stable.)

In `[dependencies]`, right after `egui-phosphor = "0.9"`, add:

```toml
# The look shared by the Unicorns apps: palette, style, title bar, tabs, widgets.
unicorns-ui = { git = "https://github.com/Ajustor/unicorns-ui", tag = "v0.2.0" }
```

- [ ] **Step 4: Fetch and run the test**

Run: `RUSTC_WRAPPER= cargo test the_shared_look_crate_is_linked`
Expected: `test ui::theme::tests::the_shared_look_crate_is_linked ... ok`.

If the fetch fails with an authentication error (private repository), run `CARGO_NET_GIT_FETCH_WITH_CLI=true RUSTC_WRAPPER= cargo test the_shared_look_crate_is_linked` (cargo then uses git's credentials) and tell the owner that CI will need the same.

Then check that only one egui is built: `cargo tree -d -e normal | grep -E "^egui v"` must print nothing (the crate's `egui = "0.31"` unifies with the app's).

- [ ] **Step 5: Full check**

Run: `RUSTC_WRAPPER= cargo test` → all pass. `RUSTC_WRAPPER= cargo clippy --all-targets -- -D warnings` → no warning. `cargo fmt --check` → clean.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock src/ui/theme.rs
git commit -m "build: depend on unicorns-ui v0.2.0"
```

---

### Task 2: The Unicorns preset in the config, and the migration of the old default

**Files:**
- Modify: `src/config/mod.rs` (`Config` struct ~line 233, `Theme` ~line 351, `impl Default for Config` ~line 446, `load_from` ~line 483, tests)

- [ ] **Step 1: Write the failing tests**

In `src/config/mod.rs` tests, change `default_config_values`:

```rust
        let c = Config::default();
        assert_eq!(c.theme.name, "unicorns");
        assert_eq!(c.theme.background, [30, 30, 30]);
        assert!(c.theme_migrated, "a fresh config has nothing to migrate");
```

(replacing its first three lines `let c = Config::default(); assert_eq!(c.theme.name, "dark"); assert_eq!(c.theme.background, [30, 30, 30]);`).

In `load_from_missing_or_corrupt_file_falls_back_to_defaults`, change `assert_eq!(missing.theme.name, "dark");` to `assert_eq!(missing.theme.name, "unicorns");`.

Add these tests to the same module:

```rust
    /// A config saved with the default theme of 0.30 and earlier.
    const OLD_DEFAULT_THEME: &str = "[theme]\nname = \"dark\"\nbackground = [30, 30, 30]\n\
                                     foreground = [212, 212, 212]\naccent = [0, 122, 204]\n";

    #[test]
    fn the_old_default_theme_becomes_unicorns_once() {
        let mut c: Config = toml::from_str(OLD_DEFAULT_THEME).unwrap();
        assert!(!c.theme_migrated, "written before the Unicorns theme");
        c.migrate_theme();
        assert_eq!(c.theme, Theme::default());
        assert!(c.theme_migrated);
        // Dark picked again later stays Dark.
        c.theme.name = "dark".into();
        c.migrate_theme();
        assert_eq!(c.theme.name, "dark");
    }

    #[test]
    fn other_saved_themes_are_kept() {
        let kept = [
            ("dark", [31, 30, 30]),
            ("monokai", [39, 40, 34]),
            ("solarized-dark", [0, 43, 54]),
            ("one-dark", [40, 44, 52]),
            ("light", [246, 246, 246]),
            ("custom", [30, 30, 30]),
        ];
        for (name, background) in kept {
            let mut c = Config {
                theme: Theme {
                    name: name.into(),
                    background,
                    ..Theme::default()
                },
                theme_migrated: false,
                ..Config::default()
            };
            let before = c.theme.clone();
            c.migrate_theme();
            assert_eq!(c.theme, before, "{name}");
        }
    }

    #[test]
    fn loading_migrates_and_saving_remembers_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, OLD_DEFAULT_THEME).unwrap();
        let c = Config::load_from(&path);
        assert_eq!(c.theme.name, "unicorns");
        c.save_to(&path);
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("theme_migrated = true"), "{saved}");
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test config::tests`
Expected: compile errors (`no field theme_migrated`, `no method migrate_theme`, `Theme: PartialEq` not satisfied).

- [ ] **Step 3: Implement**

Replace the `Theme` struct and its `Default` (lines ~351–369):

```rust
/// The family's theme (unicorns-ui's palette, following the system's light
/// or dark mode), the default. Its seed colors are unused.
pub const UNICORNS_THEME: &str = "unicorns";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub name: String,
    pub background: [u8; 3],
    pub foreground: [u8; 3],
    pub accent: [u8; 3],
}

impl Theme {
    /// The default theme up to 0.30: `dark` with these seed colors.
    const OLD_DEFAULT: (&'static str, [u8; 3], [u8; 3], [u8; 3]) =
        ("dark", [30, 30, 30], [212, 212, 212], [0, 122, 204]);
}

impl Default for Theme {
    fn default() -> Self {
        let (_, background, foreground, accent) = Self::OLD_DEFAULT;
        Self {
            name: UNICORNS_THEME.to_string(),
            // Unused by the Unicorns theme. The former default's, so that a
            // partial `[theme]` section reads as it did.
            background,
            foreground,
            accent,
        }
    }
}
```

In `pub struct Config`, right after the `tour_seen` field, add:

```rust
    /// Whether the theme went through [`Config::migrate_theme`]. A config
    /// written before the Unicorns theme lacks it.
    #[serde(default)]
    pub theme_migrated: bool,
```

In `impl Default for Config`, after `tour_seen: false,` add `theme_migrated: true,`.

In `impl Config`, after `save_to`, add:

```rust
    /// Once per config: the former default theme (`dark` with its own seed
    /// colors) becomes the family's, `unicorns`. Any other theme, a `dark`
    /// with changed colors included, is kept.
    pub fn migrate_theme(&mut self) {
        if self.theme_migrated {
            return;
        }
        self.theme_migrated = true;
        let t = &self.theme;
        let (name, background, foreground, accent) = Theme::OLD_DEFAULT;
        if t.name == name
            && t.background == background
            && t.foreground == foreground
            && t.accent == accent
        {
            self.theme = Theme::default();
        }
    }
```

In `load_from`, replace

```rust
        match toml::from_str(&content) {
            Ok(config) => config,
```

with

```rust
        match toml::from_str::<Self>(&content) {
            Ok(mut config) => {
                config.migrate_theme();
                config
            }
```

- [ ] **Step 4: Run the tests**

Run: `RUSTC_WRAPPER= cargo test config::tests`
Expected: all pass, including `partial_config_keeps_what_it_sets` (a partial `[theme]` still gets the old seed colors) and `toml_round_trip_preserves_all_fields`.

Then `RUSTC_WRAPPER= cargo test`: all pass. Nothing renders differently yet: `Palette::from_theme` still reads the seed colors, which are the old default's.

- [ ] **Step 5: Lint, format, commit**

Run clippy and `cargo fmt --check` as in the header, then:

```bash
git add src/config/mod.rs
git commit -m "feat(config): Unicorns is the default theme; the old default moves to it once"
```

---

### Task 3: Coding's palette derived from the crate's

**Files:**
- Modify: `src/ui/theme.rs:29-108` (`Palette` and `impl Palette`), tests

- [ ] **Step 1: Write the failing tests**

In `src/ui/theme.rs` tests, delete these tests (they pin the old VS Code derivation): `dark_palette_preserves_current_look`, `light_background_lifts_surfaces_downward`, `dark_palette_lifts_toward_white_in_depth_order`, `light_palette_darkens_and_uses_dark_text_on_bright_accent`, `translucent_accents_and_fixed_semantics`.

In `apply_theme_dark_config_sets_visuals_and_fonts`, change `assert_eq!(p.bg, Color32::from_rgb(30, 30, 30));` to:

```rust
        assert_eq!(p.bg, unicorns_ui::Palette::family(egui::Theme::Dark).bg);
```

Add:

```rust
    fn preset(name: &str, bg: [u8; 3], fg: [u8; 3], accent: [u8; 3]) -> crate::config::Theme {
        crate::config::Theme {
            name: name.into(),
            background: bg,
            foreground: fg,
            accent,
        }
    }

    fn monokai() -> crate::config::Theme {
        preset("monokai", [39, 40, 34], [248, 248, 242], [166, 226, 46])
    }

    #[test]
    fn the_default_theme_is_the_familys() {
        let theme = crate::config::Theme::default();
        let p = Palette::from_theme(&theme);
        assert_eq!(p.ui, unicorns_ui::Palette::family(egui::Theme::Dark));
        assert_eq!((p.bg, p.text, p.accent), (p.ui.bg, p.ui.text, p.ui.accent));
        // Its seed colors are not used.
        assert_ne!(p.bg, Color32::from_rgb(30, 30, 30));
        // It follows the system's light or dark mode.
        assert_eq!(
            ui_palette(&theme, egui::Theme::Light),
            unicorns_ui::Palette::family(egui::Theme::Light)
        );
    }

    #[test]
    fn presets_and_custom_colors_seed_the_palette() {
        let theme = monokai();
        let seed = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
        let p = Palette::from_theme(&theme);
        assert_eq!(
            p.ui,
            unicorns_ui::Palette::from_seed(
                seed(theme.background),
                seed(theme.foreground),
                seed(theme.accent)
            )
        );
        assert_eq!(p.bg, seed(theme.background));
        // The system's mode does not change a seeded palette.
        assert_eq!(ui_palette(&theme, egui::Theme::Light), p.ui);
    }

    #[test]
    fn choosing_a_preset_changes_the_title_bar_gradient() {
        let gradient = |t: &crate::config::Theme| ui_palette(t, egui::Theme::Dark).gradient;
        let unicorns = gradient(&crate::config::Theme::default());
        let solarized = gradient(&preset(
            "solarized-dark",
            [0, 43, 54],
            [131, 148, 150],
            [38, 139, 210],
        ));
        assert_ne!(gradient(&monokai()), unicorns);
        assert_ne!(solarized, unicorns);
        assert_ne!(gradient(&monokai()), solarized);
    }

    #[test]
    fn a_seeded_theme_holds_egui_to_its_luminance() {
        let (ps, pref) = ui_palettes(&crate::config::Theme::default());
        assert_eq!(ps, unicorns_ui::Palettes::family());
        assert_eq!(pref, egui::ThemePreference::System);
        let (ps, pref) = ui_palettes(&preset("light", [246, 246, 246], [40, 40, 40], [0, 103, 184]));
        assert_eq!(pref, egui::ThemePreference::Light);
        assert_eq!(ps.dark, ps.light);
        assert!(!ps.light.dark);
        assert_eq!(ui_palettes(&dark_theme()).1, egui::ThemePreference::Dark);
    }

    #[test]
    fn ide_colors_derive_from_the_palette() {
        for theme in [crate::config::Theme::default(), dark_theme(), light_theme()] {
            let p = Palette::from_theme(&theme);
            assert_eq!(p.surface, p.ui.panel, "{}", theme.name);
            assert_eq!(p.surface_raised, p.ui.control);
            assert_eq!(p.border, p.ui.border);
            assert_eq!(p.border_strong, p.ui.field_border);
            assert_eq!(p.text_muted, p.ui.text_weak);
            assert_eq!((p.error, p.warning, p.success), (p.ui.error, p.ui.warning, p.ui.success));
            assert_eq!(
                (p.selection.a(), p.selection_inactive.a(), p.accent_muted.a()),
                (95, 45, 48)
            );
            assert_eq!(p.overlay.a(), 150);
            assert_ne!(p.line_highlight, p.bg, "{}", theme.name);
        }
        // Git marks don't depend on the theme.
        let (a, b) = (Palette::from_theme(&dark_theme()), Palette::from_theme(&light_theme()));
        assert_eq!(
            (a.git_added, a.git_modified, a.git_removed),
            (b.git_added, b.git_modified, b.git_removed)
        );
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test ui::theme::tests`
Expected: compile errors (`no field ui on Palette`, `cannot find function ui_palette`, `ui_palettes`).

- [ ] **Step 3: Implement**

In `src/ui/theme.rs`, add a field at the top of `pub struct Palette` (before `// Surfaces (depth hierarchy)`):

```rust
    /// The crate's palette these colors come from: the title bar, the tabs
    /// and the widget kit draw with it.
    pub ui: unicorns_ui::Palette,
```

Replace the whole `impl Palette { pub fn from_theme … }` block (lines ~65–108) with:

```rust
/// The crate's palette of `theme` when egui shows `system`: the family's
/// for the Unicorns preset (light or dark as the system), else one made
/// from the three seed colors, whatever the system's mode.
pub fn ui_palette(theme: &crate::config::Theme, system: egui::Theme) -> unicorns_ui::Palette {
    if theme.name == crate::config::UNICORNS_THEME {
        return unicorns_ui::Palette::family(system);
    }
    let seed = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    unicorns_ui::Palette::from_seed(
        seed(theme.background),
        seed(theme.foreground),
        seed(theme.accent),
    )
}

/// What to install for `theme`: both palettes and egui's theme preference.
/// The Unicorns preset follows the system; a seeded one is the same palette
/// in both, egui held to its luminance so the system cannot override it.
pub fn ui_palettes(
    theme: &crate::config::Theme,
) -> (unicorns_ui::Palettes, egui::ThemePreference) {
    if theme.name == crate::config::UNICORNS_THEME {
        return (
            unicorns_ui::Palettes::family(),
            egui::ThemePreference::System,
        );
    }
    let p = ui_palette(theme, egui::Theme::Dark);
    let preference = if p.dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    };
    (unicorns_ui::Palettes::same(p), preference)
}

impl Palette {
    /// The palette of `theme` on a dark system (callers without a context:
    /// tests, the first frame).
    pub fn from_theme(theme: &crate::config::Theme) -> Self {
        Self::from_ui(ui_palette(theme, egui::Theme::Dark))
    }

    /// The IDE's colors over the crate's palette `ui`.
    pub fn from_ui(ui: unicorns_ui::Palette) -> Self {
        let bg = ui.bg;
        let toward = if ui.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        let alpha = |c: Color32, a: u8| Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a);
        Self {
            ui,
            bg,
            surface: ui.panel,
            surface_raised: ui.control,
            overlay: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
            border: ui.border,
            border_strong: ui.field_border,
            text: ui.text,
            text_muted: ui.text_weak,
            text_faint: mix(ui.text_weak, bg, 0.40),
            accent: ui.accent,
            accent_hover: mix(ui.accent, toward, 0.15),
            accent_muted: alpha(ui.accent, 48),
            on_accent: on(ui.accent),
            error: ui.error,
            warning: ui.warning,
            info: Color32::from_rgb(86, 156, 214),
            success: ui.success,
            hint: ui.text_weak,
            git_added: Color32::from_rgb(80, 200, 80),
            git_modified: Color32::from_rgb(80, 150, 255),
            git_removed: Color32::from_rgb(220, 80, 80),
            line_highlight: mix(bg, toward, 0.06),
            selection: alpha(ui.accent, 95),
            selection_inactive: alpha(ui.accent, 45),
        }
    }
}
```

- [ ] **Step 4: Run the tests**

Run: `RUSTC_WRAPPER= cargo test ui::theme::tests` → all pass (`palette_copies_seed_colours` and `muted_text_sits_between_fg_and_bg` still hold for seeded themes).

Run: `RUSTC_WRAPPER= cargo test` → all pass. The default theme now renders with the family's colors in every headless test that builds `Palette::from_theme(&Theme::default())`; those tests check layout and text, not literal colors (checked: `diff_view::plain_text_takes_the_theme_colour` compares with `palette.text`, which `from_seed` keeps equal to the seed).

- [ ] **Step 5: Lint, format, commit**

```bash
git add src/ui/theme.rs
git commit -m "feat(theme): the IDE's colors derive from unicorns-ui's palette"
```

---

### Task 4: Fonts once, visuals from the crate each frame

**Files:**
- Modify: `src/ui/theme.rs` (`app_fonts`, `apply_theme`, tests)
- Modify: `src/main.rs:279` (font setup)

- [ ] **Step 1: Write the failing tests**

In `src/ui/theme.rs` tests, delete `apply_theme_dark_config_sets_visuals_and_fonts` and `apply_theme_light_config_uses_light_visuals`, and add:

```rust
    #[test]
    fn app_fonts_extend_the_familys() {
        let f = app_fonts();
        assert!(f.font_data.keys().any(|k| k.contains("phosphor")));
        let prop = &f.families[&egui::FontFamily::Proportional];
        assert_eq!(prop.last().map(String::as_str), Some("Symbola"));
        let mono = &f.families[&egui::FontFamily::Monospace];
        assert_eq!(mono.last().map(String::as_str), Some("Symbola"));
        if unicorns_ui::system_font::load().is_some() {
            assert_eq!(prop[0], "system", "the system's UI font comes first");
        }
    }

    #[test]
    fn apply_theme_installs_the_familys_look_by_default() {
        let ctx = egui::Context::default();
        let (p, s) = apply_theme(&ctx, &crate::config::Config::default());
        let family = unicorns_ui::Palette::family(egui::Theme::Dark);
        assert_eq!(p.ui, family);
        assert_eq!(s.md, Spacing::default().md);
        assert_eq!(
            unicorns_ui::Palette::of_ctx(&ctx, egui::Theme::Light),
            unicorns_ui::Palette::family(egui::Theme::Light)
        );
        let style = ctx.style();
        let v = &style.visuals;
        assert!(v.dark_mode);
        assert_eq!(v.panel_fill, family.panel);
        assert_eq!(v.override_text_color, Some(family.text));
        assert_eq!(v.widgets.inactive.corner_radius, egui::CornerRadius::same(8));
        // The IDE keeps egui's denser spacing and its own text sizes.
        let dense = egui::style::Spacing::default();
        assert_eq!(style.spacing.item_spacing, dense.item_spacing);
        assert_eq!(style.spacing.button_padding, dense.button_padding);
        assert_eq!(style.spacing.interact_size, dense.interact_size);
        use egui::TextStyle;
        let size = |ts: TextStyle| style.text_styles[&ts].size;
        assert_eq!(size(TextStyle::Small), 12.0);
        assert_eq!(size(TextStyle::Body), 13.0);
        assert_eq!(size(TextStyle::Button), 13.0);
        assert_eq!(size(TextStyle::Heading), 16.0);
    }

    #[test]
    fn apply_theme_holds_a_light_preset_to_light() {
        let ctx = egui::Context::default();
        let config = crate::config::Config {
            theme: light_theme(),
            ..Default::default()
        };
        let (p, _) = apply_theme(&ctx, &config);
        let style = ctx.style();
        assert!(!style.visuals.dark_mode);
        assert!(!p.ui.dark);
        assert_eq!(p.bg, Color32::from_rgb(246, 246, 246));
        assert_eq!(style.visuals.panel_fill, p.ui.panel);
    }

    #[test]
    fn apply_theme_follows_the_system_for_the_unicorns_theme() {
        let ctx = egui::Context::default();
        let config = crate::config::Config::default();
        let raw = egui::RawInput {
            system_theme: Some(egui::Theme::Light),
            ..Default::default()
        };
        let mut p = None;
        let _ = ctx.run(raw, |ctx| p = Some(apply_theme(ctx, &config).0));
        assert_eq!(p.unwrap().ui, unicorns_ui::Palette::family(egui::Theme::Light));
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test ui::theme::tests`
Expected: `app_fonts_extend_the_familys` fails on `prop[0] == "system"` (on a machine with a system UI font; elsewhere it passes, which is fine), `apply_theme_installs_the_familys_look_by_default` fails on `v.panel_fill` (the old code sets `p.surface`, the panel of egui's dark visuals is not the family's) or on the 8 px corner radius, `apply_theme_follows_the_system_for_the_unicorns_theme` fails (the old code ignores the system's theme).

- [ ] **Step 3: Implement `app_fonts`**

Replace the first lines of `app_fonts` (from `// Load Phosphor icon font…` through `egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);`) with:

```rust
    // The family's: the system's UI font, egui's, the Phosphor icons. Reads
    // the system's font from disk: built once at startup.
    let mut fonts = unicorns_ui::fonts();
```

Change its doc comment to `/// The app's fonts: the family's (unicorns-ui), plus a Symbola fallback and an installed Nerd Font for the terminal.` The rest (Symbola, Nerd Font) is unchanged.

- [ ] **Step 4: Implement `apply_theme`**

Replace the body and doc comment of `apply_theme` with:

```rust
/// Install the theme's palettes (unicorns-ui's visuals, cheap: fonts are
/// installed once at startup), keep the IDE's dense spacing and text sizes,
/// and return the IDE's palette for the mode egui is in. Called once per
/// frame at the top of `layout::render`.
pub fn apply_theme(ctx: &egui::Context, config: &crate::config::Config) -> (Palette, Spacing) {
    let (palettes, preference) = ui_palettes(&config.theme);
    unicorns_ui::install_visuals(ctx, &palettes, preference);
    // install_visuals sets the family's roomier spacing; an editor's lists
    // and gutters keep egui's.
    let dense = egui::style::Spacing::default();
    ctx.all_styles_mut(|style| {
        use egui::{FontFamily, FontId, TextStyle};
        style.spacing.item_spacing = dense.item_spacing;
        style.spacing.button_padding = dense.button_padding;
        style.spacing.interact_size = dense.interact_size;
        style.spacing.scroll = dense.scroll;
        for (text_style, size) in [
            (TextStyle::Small, 12.0),
            (TextStyle::Body, 13.0),
            (TextStyle::Button, 13.0),
            (TextStyle::Heading, 16.0),
        ] {
            style
                .text_styles
                .insert(text_style, FontId::new(size, FontFamily::Proportional));
        }
    });
    let p = Palette::from_ui(unicorns_ui::Palette::of_ctx(ctx, ctx.theme()));
    (p, Spacing::default())
}
```

- [ ] **Step 5: Install the fonts once in `main.rs`**

In `src/main.rs`, replace `cc.egui_ctx.set_fonts(ui::theme::app_fonts());` with:

```rust
            // Fonts once (the system's is read from disk); the theme's
            // palettes are installed again each frame by `ui::theme::apply_theme`.
            unicorns_ui::install_with_fonts(
                &cc.egui_ctx,
                &unicorns_ui::Palettes::family(),
                egui::ThemePreference::System,
                ui::theme::app_fonts(),
            );
```

- [ ] **Step 6: Run the tests**

Run: `RUSTC_WRAPPER= cargo test ui::theme::tests` → pass.
Run: `RUSTC_WRAPPER= cargo test` → all pass. Watch `ui::layout::tests::sidebar_tabs_do_not_widen_the_sidebar` and `ui::widgets::tests::toasts_keep_their_width`: they use `app_fonts` and `apply_theme`; the dense spacing kept them as before. If one fails only because the system font is wider than egui's, report it instead of loosening the test.

- [ ] **Step 7: Lint, format, commit**

```bash
git add src/ui/theme.rs src/main.rs
git commit -m "feat(theme): install unicorns-ui's look, fonts once and visuals each frame"
```

---

### Task 5: Syntax colors readable on the editor background

**Files:**
- Modify: `src/editor/highlight.rs:22-38` (`impl TokenKind`), tests
- Modify: `src/editor/mod.rs` (`append_with_inlays` ~line 125; `Editor::show` token formats near lines 3241, 3682, 4059)

- [ ] **Step 1: Write the failing test**

In `src/editor/highlight.rs` tests, add:

```rust
    #[test]
    fn token_colors_read_on_the_unicorns_editor_backgrounds() {
        use TokenKind::*;
        let all = [
            Keyword,
            KeywordType,
            String,
            Comment,
            Number,
            Function,
            Macro,
            Normal,
            Class,
            TypeParam,
            Operator,
            Property,
        ];
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            let bg = unicorns_ui::Palette::family(theme).bg;
            for kind in all {
                let c = kind.color_on(bg);
                let ratio = unicorns_ui::color::contrast(c, bg);
                assert!(ratio >= 4.5, "{kind:?} on {theme:?}: {ratio:.2}");
            }
        }
        // Already readable on the dark background: unchanged there.
        let dark = unicorns_ui::Palette::family(egui::Theme::Dark).bg;
        for kind in all {
            assert_eq!(kind.color_on(dark), kind.color(), "{kind:?}");
        }
    }
```

- [ ] **Step 2: Run it to see it fail**

Run: `RUSTC_WRAPPER= cargo test token_colors_read_on_the_unicorns_editor_backgrounds`
Expected: compile error `no method named color_on`.

- [ ] **Step 3: Implement**

In `impl TokenKind`, after `color`, add:

```rust
    /// The token's color drawn on `bg`: as is when it reads there (4.5:1),
    /// else moved toward black or white until it does. Only the color drawn
    /// on that background changes.
    pub fn color_on(self, bg: egui::Color32) -> egui::Color32 {
        unicorns_ui::color::readable_on(self.color(), bg, 4.5)
    }
```

In `src/editor/mod.rs`:
- in `append_with_inlays`, replace `color: tok.kind.color(),` with `color: tok.kind.color_on(palette.bg),`;
- in `Editor::show` (starts at line ~1163, `palette` is its parameter), replace each of the three `color: tok.kind.color(),` (near lines 3241, 3682 and 4059) with `color: tok.kind.color_on(palette.bg),`.

Check none is left: `grep -n "tok.kind.color()" src/editor/mod.rs` prints nothing.

- [ ] **Step 4: Run the tests**

Run: `RUSTC_WRAPPER= cargo test editor::` → pass (the inlay test compares with `TokenKind::Normal.color()`, unchanged on the default dark background, 10.98:1).
Run: `RUSTC_WRAPPER= cargo test` → all pass.

- [ ] **Step 5: Lint, format, commit**

```bash
git add src/editor/highlight.rs src/editor/mod.rs
git commit -m "feat(editor): syntax colors stay readable on the editor background"
```

---

### Task 6: Seed colors replaced by the palette in the editor, terminal and panels

The editor, the terminal and `layout.rs` read `config.theme.background/foreground/accent` directly; the Unicorns preset ignores those, so they must take the palette's colors.

**Files:**
- Modify: `src/editor/mod.rs:1392-1401`, `src/editor/mod.rs:4001-4005`
- Modify: `src/terminal/mod.rs:399-411` and its test helper (~line 1079-1090)
- Modify: `src/ui/layout.rs` (activity button, terminal panel, activity bar, sidebar, central panel, split separator, pane borders, tab bar backgrounds)
- Test: `src/editor/mod.rs`, `src/terminal/mod.rs`, `src/ui/layout.rs` tests

- [ ] **Step 1: Write the failing tests**

In `src/editor/mod.rs` tests (next to the `Harness`), add:

```rust
    /// The fills of the rectangles among `shapes`, and the colors of texts.
    fn fills_and_text_colors(
        shape: &egui::Shape,
        fills: &mut Vec<egui::Color32>,
        texts: &mut Vec<egui::Color32>,
    ) {
        match shape {
            egui::Shape::Rect(r) => fills.push(r.fill),
            egui::Shape::Text(t) => {
                texts.extend(t.galley.job.sections.iter().map(|s| s.format.color))
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| fills_and_text_colors(s, fills, texts)),
            _ => {}
        }
    }

    #[test]
    fn the_editor_ignores_the_seed_colors_of_the_unicorns_theme() {
        let mut h = Harness::new();
        h.config.theme = crate::config::Theme {
            name: crate::config::UNICORNS_THEME.into(),
            background: [1, 2, 3],
            foreground: [4, 5, 6],
            accent: [7, 8, 9],
        };
        let mut ed = Editor::new();
        ed.set_content("fn main() {}\n".to_string(), Some(PathBuf::from("main.rs")));
        let out = h.frame(&mut ed, vec![], Modifiers::NONE);
        let (mut fills, mut texts) = (Vec::new(), Vec::new());
        for c in &out.shapes {
            fills_and_text_colors(&c.shape, &mut fills, &mut texts);
        }
        let bg = crate::ui::theme::Palette::from_theme(&h.config.theme).bg;
        assert!(fills.contains(&bg), "{fills:?}");
        assert!(!fills.contains(&egui::Color32::from_rgb(1, 2, 3)));
        assert!(!texts.contains(&egui::Color32::from_rgb(4, 5, 6)));
    }
```

(If `PathBuf` is not already imported in that tests module, write `std::path::PathBuf::from("main.rs")`.)

In `src/terminal/mod.rs` tests, add:

```rust
    #[test]
    fn the_terminal_is_painted_with_the_palettes_background() {
        fn fills(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Rect(r) => out.push(r.fill),
                egui::Shape::Vec(v) => v.iter().for_each(|s| fills(s, out)),
                _ => {}
            }
        }
        let (mut t, _tx, _out) = fake_terminal();
        let frame = run_frame_full(&egui::Context::default(), &mut t, vec![], egui::Modifiers::NONE);
        let mut painted = Vec::new();
        for c in &frame.shapes {
            fills(&c.shape, &mut painted);
        }
        let bg = unicorns_ui::Palette::family(egui::Theme::Dark).bg;
        assert!(painted.contains(&bg), "{painted:?}");
    }
```

In `src/ui/layout.rs` tests (`mod tests`), add:

```rust
    /// The seed colors are the theme's input: everything else draws with
    /// the palette (the Unicorns theme ignores them).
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
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test seed_colors` and `RUSTC_WRAPPER= cargo test the_terminal_is_painted_with_the_palettes_background`
Expected: the editor test fails (`[1, 2, 3]` is painted), the guard test fails on `src/ui/layout.rs reads theme.background`, the terminal test fails (it paints `(30, 30, 30)`).

- [ ] **Step 3: Editor**

In `Editor::show` (`src/editor/mod.rs` ~1392), replace

```rust
        let bg_color = egui::Color32::from_rgb(
            config.theme.background[0],
            config.theme.background[1],
            config.theme.background[2],
        );
        let fg_color = egui::Color32::from_rgb(
            config.theme.foreground[0],
            config.theme.foreground[1],
            config.theme.foreground[2],
        );
```

with

```rust
        let bg_color = palette.bg;
        let fg_color = palette.text;
```

and in the minimap data (~4001) replace

```rust
                        accent_color: egui::Color32::from_rgb(
                            config.theme.accent[0],
                            config.theme.accent[1],
                            config.theme.accent[2],
                        ),
```

with `accent_color: palette.accent,`.

- [ ] **Step 4: Terminal**

In `src/terminal/mod.rs`, change `show_content`'s signature and its first colors:

```rust
    pub fn show_content(&mut self, ui: &mut egui::Ui, palette: &unicorns_ui::Palette) {
        self.update();

        let term_bg = palette.bg;
        let default_fg = palette.text;
```

(replacing the two `egui::Color32::from_rgb(config.theme…)` blocks). In its tests' `run_frame_full`, replace `let cfg = crate::config::Config::default();` with `let palette = unicorns_ui::Palette::family(egui::Theme::Dark);` and `t.show_content(ui, &cfg)` with `t.show_content(ui, &palette)`.

- [ ] **Step 5: Layout**

In `src/ui/layout.rs`:

1. Replace `activity_button` (lines 39–74) with:

```rust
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
    if response.hovered() {
        painter.rect_filled(rect, 0.0, p.hover);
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
```

2. Terminal panel: in `.frame(egui::Frame::new().fill(egui::Color32::from_rgb(app.config.theme.background[0], …))` use `.fill(app.palette.bg)`; replace the `let tab_bg = egui::Color32::from_rgb(… saturating_add(7) …);` statement with `let tab_bg = app.palette.ui.panel;`; in the `TERMINAL` label replace `.color(egui::Color32::from_gray(150))` with `.color(app.palette.text_muted)`; replace

```rust
                    let tab_color = if is_active {
                        egui::Color32::WHITE
                    } else {
                        egui::Color32::from_gray(140)
                    };
                    let active_bar = egui::Color32::from_rgb(
                        app.config.theme.accent[0],
                        app.config.theme.accent[1],
                        app.config.theme.accent[2],
                    );
```

with

```rust
                    let tab_color = if is_active {
                        app.palette.text
                    } else {
                        app.palette.text_muted
                    };
                    let active_bar = app.palette.accent;
```

and change `term.show_content(ui, &app.config);` to `term.show_content(ui, &app.palette.ui);`.

3. Activity bar: replace the three statements `let accent = Color32::from_rgb(…); let bar_bg = Color32::from_rgb(…); let hover_bg = Color32::from_rgb(…);` (lines ~566–580) with `let p = app.palette.ui;`, the frame's `.fill(bar_bg)` with `.fill(p.side)`, both `activity_button(…, hover_bg, accent)` calls' last two arguments with `&p` (the built-in/module loop and the Databases button), and in the settings gear block `painter.rect_filled(rect, 0.0, hover_bg);` with `painter.rect_filled(rect, 0.0, p.hover);` and

```rust
                    let gear_color = if response.hovered() {
                        Color32::from_gray(220)
                    } else {
                        Color32::from_gray(160)
                    };
```

with

```rust
                    let gear_color = if response.hovered() {
                        p.text
                    } else {
                        p.text_weak
                    };
```

4. Sidebar: after `SidePanel::left("sidebar")` add `.frame(egui::Frame::side_top_panel(&ctx.style()).fill(app.palette.ui.side))` (before `.resizable(true)`).

5. Central panel (~1136): replace `.fill(egui::Color32::from_rgb(app.config.theme.background[0], app.config.theme.background[1], app.config.theme.background[2]))` with `.fill(app.palette.bg)`.

6. Split separator (~1205): replace the color argument `egui::Color32::from_rgb(app.config.theme.background[0].saturating_add(30), …)` of `ui.painter().rect_filled(sep_rect, 0.0, …)` with `app.palette.ui.border`; replace `let accent_color = egui::Color32::from_rgb(app.config.theme.accent[0], …);` with `let accent_color = app.palette.accent;`.

7. The three tab bar backgrounds (left pane ~1260, right pane ~1393, single pane ~1477): replace each color argument `egui::Color32::from_rgb(app.config.theme.background[0].saturating_add(7), …)` with `app.palette.ui.panel` (Task 7 replaces these blocks entirely).

Then check: `grep -n "theme\.\(background\|foreground\|accent\)" src/ui/layout.rs src/editor/mod.rs src/terminal/mod.rs` prints only the guard test's `format!("theme.{field}")` line (which does not match). If the compiler then reports `Color32` as unused in the `use egui::{…}` line of `layout.rs`, remove it from that line.

- [ ] **Step 6: Run the tests**

Run: `RUSTC_WRAPPER= cargo test` → all pass.

- [ ] **Step 7: Lint, format, commit**

```bash
git add src/editor/mod.rs src/terminal/mod.rs src/ui/layout.rs
git commit -m "feat(ui): the editor, terminal and side bars draw with the palette"
```

---

### Task 7: Editor tabs on the crate's TabStrip

**Files:**
- Modify: `src/tabs/mod.rs` (`TabManager` fields, `new`, `show`, new helpers, tests)
- Modify: `src/ui/layout.rs` (`tab_bar_button` → `pane_tabs`/`pane_button`; three tab bar blocks)

- [ ] **Step 1: Update the tab tests to the crate's drawing, and add the new ones**

In `src/tabs/mod.rs` tests:

1. In `Harness::frame`, replace `result = tm.show(ui);` with:

```rust
                    result = tm.show(
                        ui,
                        egui::Id::new("tabs"),
                        &unicorns_ui::Palette::family(egui::Theme::Dark),
                        |_| {},
                    );
```

2. In `show_renders_every_tab_without_actions_when_idle`, replace

```rust
        // Modified tabs get a bullet prefix; others show their plain title.
        h.rect_of("● a.rs");
```

with

```rust
        // Every tab shows its plain title; a modified one has a dot in
        // place of its cross.
        h.rect_of("a.rs");
        h.rect_of("●");
```

3. In `close_button_on_active_tab_returns_new_active_path`, `close_button_on_inactive_tab_returns_nothing` and `closing_the_active_file_tab_when_a_pr_tab_takes_over_opens_no_file`, replace `t == "×"` with `t == egui_phosphor::regular::X` (the crate's cross).

4. In `closing_a_modified_tab_asks_instead_of_closing`, replace `h.click(&mut tm, "● b.rs", egui::PointerButton::Middle);` with `h.click(&mut tm, "b.rs", egui::PointerButton::Middle);`, and replace

```rust
        let pos = h
            .texts
            .iter()
            .filter(|(t, _)| t == "×")
            .map(|(_, r)| r.center())
            .nth(1)
            .unwrap();
```

with

```rust
        // The dot of the modified tab: the pointer over it shows the cross.
        let pos = h
            .texts
            .iter()
            .find(|(t, _)| t == "●")
            .map(|(_, r)| r.center())
            .unwrap();
```

5. Add:

```rust
    fn text_colors(shape: &egui::Shape, out: &mut Vec<(String, egui::Color32)>) {
        match shape {
            egui::Shape::Text(t) => {
                let color = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(egui::Color32::TRANSPARENT, |s| s.format.color);
                out.push((t.galley.text().to_string(), color));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| text_colors(s, out)),
            _ => {}
        }
    }

    #[test]
    fn file_tabs_show_their_icon_in_the_file_types_color() {
        let mut tm = manager_with(&["src/main.rs"]);
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 200.0),
            )),
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tm.show(
                    ui,
                    egui::Id::new("tabs"),
                    &unicorns_ui::Palette::family(egui::Theme::Dark),
                    |_| {},
                );
            });
        });
        let mut painted = Vec::new();
        for c in &out.shapes {
            text_colors(&c.shape, &mut painted);
        }
        let (glyph, color) = crate::filetree::file_icon("main.rs");
        assert!(painted.contains(&(glyph.to_string(), color)), "{painted:?}");
    }

    #[test]
    fn tabs_keep_their_width_and_scroll_when_they_overflow() {
        let names: Vec<String> = (0..40)
            .map(|i| format!("a_long_file_name_{i}.rs"))
            .collect();
        let paths: Vec<&str> = names.iter().map(String::as_str).collect();
        // The first tab's label, with `n` tabs open and the first one active.
        let first_label = |n: usize| {
            let mut tm = manager_with(&paths[..n]);
            tm.active_tab = Some(tm.tabs[0].id);
            let mut h = Harness::new();
            for _ in 0..30 {
                h.frame(&mut tm, vec![]);
            }
            let last_shown = h
                .texts
                .iter()
                .any(|(t, r)| t == paths[n - 1] && r.right() <= 1600.0);
            (h.rect_of("a_long_file_name_0.rs").width(), last_shown)
        };
        let (few, few_last_shown) = first_label(3);
        let (many, many_last_shown) = first_label(40);
        assert_eq!(few, many, "tabs don't shrink");
        assert!(few_last_shown);
        assert!(!many_last_shown, "past the pane's width the strip scrolls");
    }

    #[test]
    fn dragging_a_tab_reorders_the_tabs() {
        let mut tm = manager_with(&["a.rs", "b.rs", "c.rs"]);
        let mut h = Harness::new();
        h.frame(&mut tm, vec![]);
        let from = h.rect_of("a.rs").center();
        // Past the middle of the last tab.
        let to = h.rect_of("c.rs").right_center() + egui::vec2(10.0, 0.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(&mut tm, vec![egui::Event::PointerMoved(from), button(from, true)]);
        for i in 1..=5 {
            let at = from.lerp(to, i as f32 / 5.0);
            h.frame(&mut tm, vec![egui::Event::PointerMoved(at)]);
        }
        h.frame(&mut tm, vec![button(to, false)]);
        let titles: Vec<&str> = tm.tabs.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["b.rs", "c.rs", "a.rs"]);
    }

    #[test]
    fn move_tab_moves_and_ignores_out_of_range() {
        let mut tm = manager_with(&["a.rs", "b.rs", "c.rs"]);
        let active = tm.active_tab;
        tm.move_tab(2, 0);
        let titles: Vec<&str> = tm.tabs.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["c.rs", "a.rs", "b.rs"]);
        assert_eq!(tm.active_tab, active, "the active tab follows its id");
        tm.move_tab(0, 9);
        tm.move_tab(9, 0);
        assert_eq!(tm.tabs.len(), 3);
        assert_eq!(tm.tabs[0].title, "c.rs");
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test tabs::tests`
Expected: compile errors (`show` takes 1 argument but 4 were supplied; no method `move_tab`).

- [ ] **Step 3: Implement in `src/tabs/mod.rs`**

Remove the `seen_active` and `reveal` fields (and their doc comments) from `TabManager`, and `seen_active: None, reveal: None,` from `TabManager::new`.

Add after `ids_in_scope`:

```rust
    /// Move the tab at index `from` to index `to` (a tab dragged in the
    /// strip). Out of range: nothing.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
    }
```

Replace the whole `pub fn show(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> { … }` with:

```rust
    /// Draw the tabs with the family's tab strip (each tab at its full
    /// width, the strip scrolled when they overflow) and apply what was done
    /// to them; `trailing` draws after the last tab (the split button).
    /// Returns the file to load: a file tab activated, or the one that took
    /// over from a closed active tab.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        id: egui::Id,
        palette: &unicorns_ui::Palette,
        trailing: impl FnOnce(&mut egui::Ui),
    ) -> Option<PathBuf> {
        let labels: Vec<String> = self.tabs.iter().map(tab_label).collect();
        let icons: Vec<(&'static str, Option<egui::Color32>)> =
            self.tabs.iter().map(tab_icon).collect();
        let views: Vec<unicorns_ui::TabView> = self
            .tabs
            .iter()
            .zip(&labels)
            .zip(&icons)
            .map(|((t, label), (icon, icon_color))| unicorns_ui::TabView {
                key: t.id as u64,
                active: self.active_tab == Some(t.id),
                label,
                icon: Some(*icon),
                icon_color: *icon_color,
                modified: t.is_modified,
                tooltip: None,
            })
            .collect();
        let mut menu_close: Option<usize> = None;
        let mut bulk: Option<(CloseScope, usize)> = None;
        let strip = unicorns_ui::TabStrip {
            shrink: false,
            on_gradient: false,
            ..unicorns_ui::TabStrip::new(id)
        };
        let out = strip.show(
            ui,
            &views,
            palette,
            |ui, key| tab_menu(ui, key as usize, &mut menu_close, &mut bulk),
            trailing,
        );
        if bulk.is_some() {
            self.bulk_close = bulk;
        }

        let mut to_open: Option<PathBuf> = None;
        let mut to_close = menu_close;
        for event in out.events {
            match event {
                unicorns_ui::TabEvent::Activate(key) => {
                    let id = key as usize;
                    let file = self
                        .tabs
                        .iter()
                        .find(|t| t.id == id)
                        .map(|t| t.is_file().then(|| t.path.clone()));
                    if let Some(file) = file {
                        self.active_tab = Some(id);
                        to_open = file;
                    }
                }
                unicorns_ui::TabEvent::Close(key) => to_close = Some(key as usize),
                unicorns_ui::TabEvent::Move { from, to } => self.move_tab(from, to),
            }
        }

        // A tab with unsaved changes is only closed once the user confirms.
        if let Some(id) =
            to_close.filter(|id| self.tabs.iter().any(|t| t.id == *id && t.is_modified))
        {
            self.close_request = Some(id);
            to_close = None;
        }
        if let Some(id) = to_close {
            let was_active = self.active_tab == Some(id);
            self.close(id);
            // If the active tab was closed, load the new active tab's file
            if was_active && to_open.is_none() {
                to_open = self
                    .active_tab
                    .and_then(|new_id| self.tabs.iter().find(|t| t.id == new_id))
                    .filter(|t| t.is_file())
                    .map(|t| t.path.clone());
            }
        }
        to_open
    }
```

Add after `impl TabManager { … }` (before `pr_tab_title`):

```rust
/// What a tab shows as its name.
fn tab_label(t: &Tab) -> String {
    if t.is_deleted {
        format!("{} (deleted)", t.title)
    } else {
        t.title.clone()
    }
}

/// A tab's icon: its kind's for a pull request, a module page or the
/// settings (in the tab's text color), the file type's otherwise (in the
/// file type's color).
fn tab_icon(t: &Tab) -> (&'static str, Option<egui::Color32>) {
    use egui_phosphor::regular as ph;
    if t.pr.is_some() {
        (ph::GIT_PULL_REQUEST, None)
    } else if t.page.is_some() {
        (ph::PUZZLE_PIECE, None)
    } else if t.is_settings {
        (ph::GEAR, None)
    } else {
        let name = t
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| t.title.clone());
        let (icon, color) = crate::filetree::file_icon(&name);
        (icon, Some(color))
    }
}

/// A tab's right-click menu: close it, or close a group of tabs around it.
fn tab_menu(
    ui: &mut egui::Ui,
    id: usize,
    close: &mut Option<usize>,
    bulk: &mut Option<(CloseScope, usize)>,
) {
    if ui.button("Close").clicked() {
        *close = Some(id);
        ui.close_menu();
    }
    let scopes = [
        ("Close Others", CloseScope::Others),
        ("Close to the Right", CloseScope::ToTheRight),
        ("Close Saved", CloseScope::Saved),
        ("Close All", CloseScope::All),
    ];
    for (label, scope) in scopes {
        if ui.button(label).clicked() {
            *bulk = Some((scope, id));
            ui.close_menu();
        }
    }
}
```

- [ ] **Step 4: Draw each pane's tabs with it in `src/ui/layout.rs`**

Replace `tab_bar_button` (lines 24–36) with:

```rust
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
            tabs.show(ui, egui::Id::new("editor_tabs").with(pane), p, trailing)
        })
        .inner
}

/// An icon button after a pane's tabs. True when clicked.
fn pane_button(ui: &mut egui::Ui, icon: &str, tooltip: &str) -> bool {
    unicorns_ui::kit::icon_button(ui, RichText::new(icon).size(15.0), tooltip).clicked()
}
```

Left pane of the split view: replace the block from `if !app.tab_manager.tabs.is_empty() {` (the one using `left_ui.allocate_exact_size(egui::vec2(left_ui.available_width(), 32.0), …)`) through its closing `}` (after `app.settings_panel.open = app.tab_manager.tabs.iter().any(|t| t.is_settings);`) with:

```rust
                if !app.tab_manager.tabs.is_empty() {
                    let p = app.palette.ui;
                    if let Some(path) =
                        pane_tabs(&mut left_ui, &mut app.tab_manager, 0, &p, |_| {})
                    {
                        app.active_pane = 0;
                        app.open_file(path);
                    } else if app.tab_manager.tabs.is_empty() && app.editor.current_path.is_some() {
                        app.load_active_tab();
                    }
                    app.settings_panel.open = app.tab_manager.tabs.iter().any(|t| t.is_settings);
                }
```

Right pane: replace the block

```rust
                if let Some(ref mut tm2) = app.tab_manager2 {
                    if !tm2.tabs.is_empty() {
                        let (tab_rect2, _) = right_ui.allocate_exact_size(
```

through its closing `}` `}` (after `close_split = tab_bar_button(…);`) with:

```rust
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
```

Single pane: replace the block from `if !app.tab_manager.tabs.is_empty() {` (the one under `// ── Single pane (existing behavior)`, with `// Draw the tab bar background explicitly…`) through its closing `}` (after `app.settings_panel.open = app.tab_manager.tabs.iter().any(|t| t.is_settings);`) with:

```rust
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
```

- [ ] **Step 5: Run the tests**

Run: `RUSTC_WRAPPER= cargo test tabs::tests` → all pass (the context menu, middle click, PR tabs, deleted suffix, close confirmation and scroll-to-active tests included).
Run: `RUSTC_WRAPPER= cargo test` → all pass.

- [ ] **Step 6: Lint, format, commit**

```bash
git add src/tabs/mod.rs src/ui/layout.rs
git commit -m "feat(tabs): editor panes draw their tabs with unicorns-ui's tab strip"
```

---

### Task 8: The gradient title bar with the app's icon, menus, project and branch

The window keeps its system frame in this task (two title bars until Task 9), so every commit stays usable.

**Files:**
- Create: `src/ui/title_bar.rs`
- Modify: `src/ui/mod.rs` (module list)
- Modify: `src/main.rs` (`app_icon_texture`, test)
- Modify: `src/app/mod.rs` (`app_icon` field and its initialization)
- Modify: `src/ui/layout.rs:186-359` (the `menu_bar` panel)

- [ ] **Step 1: Write the failing tests**

Create `src/ui/title_bar.rs` with only its tests for now:

```rust
#[cfg(test)]
mod tests {
    use super::*;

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
            let out = self.ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| body(ui));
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
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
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
```

Register it in `src/ui/mod.rs`, after `pub mod theme;`:

```rust
pub mod title_bar;
```

In `src/main.rs` tests, add:

```rust
    #[test]
    fn the_title_bar_icon_is_a_small_square_texture() {
        let ctx = egui::Context::default();
        let icon = super::app_icon_texture(&ctx).expect("assets/icon.png must decode");
        assert_eq!(icon.size(), [36, 36]);
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test title_bar`
Expected: compile errors (`cannot find function menus`, `MenuAction`, `app_icon_texture`, …).

- [ ] **Step 3: Write the module**

Put above the `#[cfg(test)]` block of `src/ui/title_bar.rs`:

```rust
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
pub fn show(app: &mut CodingUnicorns, ctx: &egui::Context) {
    let p = app.palette.ui;
    let icon = app.app_icon.clone();
    let recent = app.config.recent_workspaces.clone();
    let project = project_name(app.workspace_path.as_deref());
    let branch = app.git_status.branch.clone();
    let can_preview = is_markdown(app.editor.current_path.as_deref());
    let preview_on = app.show_md_preview;
    let mut actions = Vec::new();
    let mut open_git = false;
    egui::TopBottomPanel::top("title_bar")
        .exact_height(HEIGHT)
        .frame(egui::Frame::NONE)
        .show_separator_line(false)
        .show(ctx, |ui| {
            unicorns_ui::TitleBar::new(&p)
                .icon(icon.as_ref())
                .height(HEIGHT)
                .show(ui, |ui| {
                    actions = menus(ui, &recent);
                    ui.add_space(12.0);
                    open_git = project_and_branch(ui, project.as_deref(), &branch);
                    if can_preview && preview_toggle(ui, preview_on) {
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
    egui::menu::bar(ui, |ui| {
        ui.menu_button("File", |ui| file_menu(ui, recent, &mut actions));
        ui.menu_button("View", |ui| view_menu(ui, &mut actions));
        ui.menu_button("Git", |ui| {
            item(ui, "Refresh Status", MenuAction::GitRefresh, &mut actions);
        });
        ui.menu_button("Help", |ui| {
            item(ui, "Report an Issue…", MenuAction::ReportIssue, &mut actions);
            ui.separator();
            item(ui, "Welcome Tour", MenuAction::WelcomeTour, &mut actions);
            item(ui, "Keyboard Shortcuts  F1", MenuAction::Shortcuts, &mut actions);
        });
    });
    actions
}

/// A menu entry: clicked, it asks for `action` and closes the menu.
fn item(ui: &mut egui::Ui, label: &str, action: MenuAction, actions: &mut Vec<MenuAction>) {
    if ui.button(label).clicked() {
        actions.push(action);
        ui.close_menu();
    }
}

fn file_menu(ui: &mut egui::Ui, recent: &[String], actions: &mut Vec<MenuAction>) {
    use crate::keybinds::platform_label as label;
    item(ui, &label("New File          Ctrl+N"), MenuAction::NewFile, actions);
    ui.separator();
    item(ui, &label("Open Folder…     Ctrl+O"), MenuAction::OpenFolder, actions);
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
            ui.close_menu();
        }
    });
    item(ui, &label("Open File…  Ctrl+Shift+O"), MenuAction::OpenFile, actions);
    ui.separator();
    item(ui, &label("Save              Ctrl+S"), MenuAction::Save, actions);
    ui.separator();
    item(ui, "Quit", MenuAction::Quit, actions);
}

fn view_menu(ui: &mut egui::Ui, actions: &mut Vec<MenuAction>) {
    use crate::keybinds::platform_label as label;
    item(ui, &label("Toggle Sidebar  Ctrl+B"), MenuAction::ToggleSidebar, actions);
    item(ui, &label("Toggle Terminal  Ctrl+`"), MenuAction::ToggleTerminal, actions);
    item(ui, &label("Command Palette  Ctrl+P"), MenuAction::CommandPalette, actions);
    item(
        ui,
        &label("Markdown Preview  Ctrl+Shift+V"),
        MenuAction::ToggleMarkdownPreview,
        actions,
    );
    ui.separator();
    item(ui, &label("Settings   Ctrl+,"), MenuAction::Settings, actions);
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

/// The Markdown preview toggle, lit when on. True when clicked.
fn preview_toggle(ui: &mut egui::Ui, on: bool) -> bool {
    let p = unicorns_ui::Palette::of(ui);
    let color = if on { p.chrome_text } else { p.chrome_text_weak };
    ui.add(egui::Button::new(egui::RichText::new("👁 Preview").small().color(color)).frame(false))
        .on_hover_text(crate::keybinds::platform_label(
            "Toggle Markdown preview (Ctrl+Shift+V)",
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
```

- [ ] **Step 4: The icon texture and the app's field**

In `src/main.rs`, after `load_icon`, add:

```rust
/// The app's icon for the title bar, uploaded once, at twice its 18 points
/// (sharp on HiDPI screens; a 256 px image scaled on the GPU aliases).
fn app_icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    const SIDE: u32 = 36;
    let bytes = include_bytes!("../assets/icon.png");
    let rgba = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .ok()?
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let image =
        egui::ColorImage::from_rgba_unmultiplied([SIDE as usize, SIDE as usize], rgba.as_raw());
    Some(ctx.load_texture("app-icon", image, egui::TextureOptions::LINEAR))
}
```

In `src/app/mod.rs`, in `pub struct CodingUnicorns`, after `pub spacing: crate::ui::theme::Spacing,` add:

```rust
    /// The app's icon in the title bar.
    pub app_icon: Option<egui::TextureHandle>,
```

and in `CodingUnicorns::new`, after `spacing: crate::ui::theme::Spacing::default(),` add:

```rust
            app_icon: crate::app_icon_texture(&cc.egui_ctx),
```

- [ ] **Step 5: Use it in place of the menu bar**

In `src/ui/layout.rs::render`, delete the whole statement that starts with `    TopBottomPanel::top("menu_bar").show(ctx, |ui| {` (line ~186) and ends with the `    });` right before `    let status = TopBottomPanel::bottom("status_bar")` (line ~359), and put in its place:

```rust
    crate::ui::title_bar::show(app, ctx);
```

- [ ] **Step 6: Run the tests**

Run: `RUSTC_WRAPPER= cargo test title_bar` → pass. Run: `RUSTC_WRAPPER= cargo test` → all pass.

- [ ] **Step 7: Lint, format, commit**

```bash
git add src/ui/title_bar.rs src/ui/mod.rs src/main.rs src/app/mod.rs src/ui/layout.rs
git commit -m "feat(ui): gradient title bar with the app's icon, menus, project and branch"
```

---

### Task 9: Frameless window, resized from its edges

**Files:**
- Modify: `src/main.rs` (`viewport()`, `main`, tests)
- Modify: `src/ui/layout.rs` (end of `render`)

- [ ] **Step 1: Write the failing test**

In `src/main.rs` tests, add:

```rust
    #[test]
    fn the_window_draws_its_own_title_bar() {
        let v = super::viewport(None);
        if cfg!(target_os = "macos") {
            // macOS keeps its buttons, over the app's title bar.
            assert_eq!(v.fullsize_content_view, Some(true));
            assert_eq!(v.titlebar_shown, Some(false));
            assert_eq!(v.title_shown, Some(false));
        } else {
            assert_eq!(v.decorations, Some(false));
        }
        assert_eq!(v.app_id.as_deref(), Some("coding-unicorns"));
        assert_eq!(v.min_inner_size, Some(egui::vec2(600.0, 400.0)));
    }
```

- [ ] **Step 2: Run it to see it fail**

Run: `RUSTC_WRAPPER= cargo test the_window_draws_its_own_title_bar`
Expected: compile error `cannot find function viewport`.

- [ ] **Step 3: Implement**

In `src/main.rs`, add after `app_icon_texture`:

```rust
/// The main window: without the system's frame, the title bar being the
/// app's (unicorns-ui), except on macOS, which keeps its buttons over it.
fn viewport(icon: Option<egui::IconData>) -> egui::ViewportBuilder {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Coding Unicorns")
        // Wayland app id / X11 WM_CLASS: matches the AppImage's coding-unicorns.desktop,
        // so the desktop shows its icon and name for the window.
        .with_app_id("coding-unicorns")
        .with_inner_size([1280.0, 800.0])
        .with_min_inner_size([600.0, 400.0]);
    if let Some(icon_data) = icon {
        viewport = viewport.with_icon(std::sync::Arc::new(icon_data));
    }
    if cfg!(target_os = "macos") {
        viewport
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false)
    } else {
        viewport.with_decorations(false)
    }
}
```

In `main`, replace everything from `let icon = load_icon();` through the closing `};` of `let options = eframe::NativeOptions { … };` with:

```rust
    let options = eframe::NativeOptions {
        viewport: viewport(load_icon()),
        ..Default::default()
    };
```

In `src/ui/layout.rs`, at the very end of `render` (after the `render_toasts` `if` block), add:

```rust
    // Without the system's frame, the window is resized from its edges
    // (Windows, Linux; a no-op on macOS, maximized or full screen).
    unicorns_ui::window::resize_edges(ctx);
```

- [ ] **Step 4: Run the tests**

Run: `RUSTC_WRAPPER= cargo test` → all pass (`app_icon_decodes_to_square_rgba` still uses `load_icon`).

- [ ] **Step 5: Look at it**

Run: `RUSTC_WRAPPER= cargo run` and check: no system frame on Windows/Linux, the gradient bar with the icon, menus open, the window moves by dragging the bar's empty space, double click maximizes/restores, the three buttons work, the edges resize the window. (The full manual list is at the end of this plan.)

- [ ] **Step 6: Lint, format, commit**

```bash
git add src/main.rs src/ui/layout.rs
git commit -m "feat(window): frameless window, resized from its edges"
```

---

### Task 10: Status bar on the chrome's night blue

**Files:**
- Modify: `src/ui/statusbar.rs` (`StatusBar::show`, tests)
- Modify: `src/ui/layout.rs` (the `status_bar` panel)

- [ ] **Step 1: Write the failing test**

In `src/ui/statusbar.rs` tests, add:

```rust
    fn fills_and_text_colors(
        shape: &egui::Shape,
        fills: &mut Vec<egui::Color32>,
        texts: &mut Vec<(String, egui::Color32)>,
    ) {
        match shape {
            egui::Shape::Rect(r) => fills.push(r.fill),
            egui::Shape::Text(t) => {
                if let Some(s) = t.galley.job.sections.first() {
                    texts.push((t.galley.text().to_string(), s.format.color));
                }
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| fills_and_text_colors(s, fills, texts)),
            _ => {}
        }
    }

    #[test]
    fn the_bar_is_night_blue_with_the_chromes_weak_text() {
        let editor = Editor::new();
        let git = GitStatus::new();
        let palette =
            crate::ui::theme::Palette::from_theme(&crate::config::Config::default().theme);
        let ctx = egui::Context::default();
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                StatusBar::default().show(ui, &editor, &git, LspStatus::Ready, None, palette);
            });
        });
        let (mut fills, mut texts) = (Vec::new(), Vec::new());
        for c in &out.shapes {
            fills_and_text_colors(&c.shape, &mut fills, &mut texts);
        }
        assert!(fills.contains(&palette.ui.night_deep), "{fills:?}");
        assert!(!fills.contains(&palette.accent));
        let ln = texts.iter().find(|(t, _)| t == "Ln 1, Col 1").expect("cursor shown");
        assert_eq!(ln.1, palette.ui.chrome_text_weak);
        let lsp = texts.iter().find(|(t, _)| t == "⬤ LSP").expect("LSP dot shown");
        assert!(unicorns_ui::color::contrast(lsp.1, palette.ui.night_deep) >= 3.0);
    }
```

- [ ] **Step 2: Run it to see it fail**

Run: `RUSTC_WRAPPER= cargo test the_bar_is_night_blue`
Expected: FAIL, `fills` holds the accent, not `night_deep`.

- [ ] **Step 3: Implement**

In `StatusBar::show`, replace `let bg = palette.accent;` with:

```rust
        // On the chrome's night blue, as the title bar's chrome.
        let bg = palette.ui.night_deep;
        let ink = palette.ui.chrome_text_weak;
        let dot = |c: egui::Color32| unicorns_ui::color::readable_on(c, bg, 3.0);
```

Then in the same function replace all ten `.color(palette.on_accent)` with `.color(ink)`, the three `.color(palette.warning)` with `.color(dot(palette.warning))`, `.color(palette.success)` with `.color(dot(palette.success))` and `.color(palette.error)` with `.color(dot(palette.error))`. Check: `grep -n "on_accent" src/ui/statusbar.rs` prints nothing.

In `src/ui/layout.rs`, change the status panel to have no panel-colored rim around the bar:

```rust
    let status = TopBottomPanel::bottom("status_bar")
        .exact_height(22.0)
        .frame(
            egui::Frame::new()
                .fill(app.palette.ui.night_deep)
                .inner_margin(egui::Margin::symmetric(8, 2)),
        )
```

(the rest of the statement, `.show(ctx, |ui| { … })`, is unchanged).

- [ ] **Step 4: Run the tests**

Run: `RUSTC_WRAPPER= cargo test statusbar` → all pass (the text and click tests too). Run: `RUSTC_WRAPPER= cargo test` → all pass.

- [ ] **Step 5: Lint, format, commit**

```bash
git add src/ui/statusbar.rs src/ui/layout.rs
git commit -m "feat(statusbar): night blue with the chrome's text, like the title bar"
```

---

### Task 11: Settings theme picker, switches and dialogs with the kit

**Files:**
- Modify: `src/ui/settings.rs` (theme section ~366–473, `checkbox` ~667, `ThemePreset`/`theme_button` ~674–715, new tests)
- Modify: `src/ui/widgets.rs:19-92` (`confirm_dialog`, `action_dialog`, `choice_dialog`), tests

- [ ] **Step 1: Write the failing tests**

At the end of `src/ui/settings.rs`, add:

```rust
#[cfg(test)]
mod tests {
    use super::*;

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
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| body(ui));
        });
        let mut texts = Vec::new();
        for c in &out.shapes {
            collect_texts(&c.shape, &mut texts);
        }
        texts
    }

    fn collect_texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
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
        frame(ctx, vec![egui::Event::PointerMoved(pos), button(true)], body);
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
        leave_family_preset(&mut theme);
        assert_eq!(theme.name, "custom");
        let mut monokai = crate::config::Theme {
            name: "monokai".into(),
            ..crate::config::Theme::default()
        };
        leave_family_preset(&mut monokai);
        assert_eq!(monokai.name, "monokai");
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
}
```

In `src/ui/widgets.rs` tests, add:

```rust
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
            let out = ctx.run(input(vec![]), |ctx| {
                action_dialog(ctx, palette(), "t", "Title", "Message", "Open");
            });
            for c in &out.shapes {
                fills(&c.shape, &mut painted);
            }
        }
        let primary = unicorns_ui::Palette::family(egui::Theme::Dark).gradient[1];
        assert!(painted.contains(&primary), "{painted:?}");
    }
```

- [ ] **Step 2: Run them to see them fail**

Run: `RUSTC_WRAPPER= cargo test settings::tests` and `RUSTC_WRAPPER= cargo test dialogs_use_the_familys_buttons`
Expected: compile errors (`PRESETS`, `theme_picker`, `leave_family_preset` not found) and the dialog test failing (the button is filled with the accent).

- [ ] **Step 3: Theme picker, presets, custom colors**

In `src/ui/settings.rs`, replace `struct ThemePreset { … }` and `fn theme_button(…) { … }` (lines ~674–715) with:

```rust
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

/// The presets side by side, the current one lit (none for custom colors).
/// Returns whether one was picked.
fn theme_picker(ui: &mut egui::Ui, config: &mut crate::config::Config) -> bool {
    let options: Vec<(&str, &str)> = PRESETS.iter().map(|p| (p.label, "")).collect();
    let chosen = PRESETS
        .iter()
        .position(|p| p.name == config.theme.name)
        .unwrap_or(usize::MAX);
    let Some(i) = unicorns_ui::kit::segmented(ui, &options, chosen) else {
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

/// Custom colors replace the family's preset, which ignores them.
fn leave_family_preset(theme: &mut crate::config::Theme) {
    if theme.name == crate::config::UNICORNS_THEME {
        theme.name = "custom".into();
    }
}
```

In `show_inline`'s THEME section:
- add `"unicorns",` to both keyword lists (the section's `&[ "theme", "color", … "preset", ]` and the presets' `&["theme", "preset", "dark", "monokai", "solarized", "light"]`);
- replace the presets block body (from `const PRESETS: &[ThemePreset] = &[` through the `ui.horizontal(|ui| { for preset in PRESETS { theme_button(ui, preset, config, &mut changed); } });`) with:

```rust
                    changed |= theme_picker(ui, config);
```

- replace the three `color_picker_row(…, &mut changed);` lines with:

```rust
                    let mut colors_changed = false;
                    color_picker_row(ui, "Background", &mut config.theme.background, &mut colors_changed);
                    color_picker_row(ui, "Foreground", &mut config.theme.foreground, &mut colors_changed);
                    color_picker_row(ui, "Accent", &mut config.theme.accent, &mut colors_changed);
                    if colors_changed {
                        leave_family_preset(&mut config.theme);
                        changed = true;
                    }
```

- in the preview below, replace the three `let bg = …; let fg = …; let ac = …;` statements (each `egui::Color32::from_rgb(config.theme.…)`) with:

```rust
                    // The colors the theme gives (the family's for Unicorns).
                    let shown = crate::ui::theme::ui_palette(&config.theme, ui.ctx().theme());
                    let (bg, fg, ac) = (shown.bg, shown.text, shown.accent);
```

Replace `checkbox`'s body:

```rust
/// A setting's switch (the whole row toggles it). Returns true if the value
/// changed.
fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str) -> bool {
    let changed = unicorns_ui::kit::switch_row(ui, label, None, value);
    ui.add_space(2.0);
    changed
}
```

- [ ] **Step 4: Dialogs**

In `src/ui/widgets.rs`, replace `confirm_dialog`, `action_dialog` and `choice_dialog`'s signature and confirm button line with:

```rust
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
```

and inside `choice_dialog`, replace `let confirm = ui.add(confirm);` with `let confirm = confirm(ui);`. The rest of the body is unchanged.

- [ ] **Step 5: Run the tests**

Run: `RUSTC_WRAPPER= cargo test settings::tests`, `RUSTC_WRAPPER= cargo test widgets::tests` → pass (the confirm dialog's focus, Enter, Escape and backdrop tests included). Run: `RUSTC_WRAPPER= cargo test` → all pass.

- [ ] **Step 6: Lint, format, commit**

```bash
git add src/ui/settings.rs src/ui/widgets.rs
git commit -m "feat(settings): Unicorns preset, family switches and dialog buttons"
```

---

### Task 12: Release 0.31.0

**Files:**
- Modify: `Cargo.toml:3`, `Cargo.lock`
- Modify: `CHANGELOG.md`, `CHANGELOG.fr.md`

- [ ] **Step 1: Bump the version**

Read `Cargo.toml`'s `version`. If it is `0.30.0` or a `0.30.x` patch (a 0.30.1 may have shipped meanwhile), set it to:

```toml
version = "0.31.0"
```

Then `RUSTC_WRAPPER= cargo build` to update `Cargo.lock`.

- [ ] **Step 2: Changelog (English)**

In `CHANGELOG.md`, insert above the newest release section (`## [0.30.0]`, or `## [0.30.1]` if it exists), with the release day as the date:

```markdown
## [0.31.0] - 2026-12-04

### Changed

- Coding Unicorns takes the look of the Unicorns family (browsingUnicorns,
  sendingUnicorns): a title bar on a gradient, with the app's icon, the File,
  View, Git and Help menus, the project and its branch (a click on the branch
  opens the Git panel) and the window's buttons, in place of the system's
  frame. Drag it to move the window, double-click it to maximize; the window
  is resized from its edges. macOS keeps its own window buttons.
- New **Unicorns** theme, the default: night purple and cyan, light or dark
  as the system. A config still on the former default Dark theme moves to it
  once. Dark, Monokai, Solarized, One Dark, Light and custom colors stay, and
  now color the title bar and the tabs too.
- Each editor pane shows its tabs in the family's style: the file type's
  colored icon, a dot for unsaved changes (the cross under the pointer), drag
  a tab to reorder it. Tabs keep their full width and scroll when they don't
  fit. The split button follows the last tab.
- The status bar is night blue instead of the accent; the settings use
  switches and a bar of theme presets; confirmation dialogs use the family's
  buttons. The interface uses the system's font.

### Fixed

- Syntax colors stay readable on light backgrounds.
```

- [ ] **Step 3: Changelog (French), in step**

In `CHANGELOG.fr.md`, insert above the same section:

```markdown
## [0.31.0] - 2026-12-04

### Modifié

- Coding Unicorns prend l'allure de la famille Unicorns (browsingUnicorns,
  sendingUnicorns) : une barre de titre en dégradé, avec l'icône de
  l'application, les menus File, View, Git et Help, le projet et sa branche
  (un clic sur la branche ouvre le panneau Git) et les boutons de la fenêtre,
  à la place du cadre du système. On la fait glisser pour déplacer la
  fenêtre, un double clic l'agrandit ; la fenêtre se redimensionne par ses
  bords. macOS garde ses propres boutons de fenêtre.
- Nouveau thème **Unicorns**, par défaut : violet nuit et cyan, clair ou
  sombre comme le système. Une configuration restée sur l'ancien thème Dark
  par défaut y passe une fois. Dark, Monokai, Solarized, One Dark, Light et
  les couleurs personnalisées restent, et colorent désormais aussi la barre
  de titre et les onglets.
- Chaque panneau d'éditeur montre ses onglets dans le style de la famille :
  l'icône colorée du type de fichier, un point pour les modifications non
  enregistrées (la croix sous le pointeur), un onglet se déplace en le
  faisant glisser. Les onglets gardent leur pleine largeur et défilent quand
  ils ne tiennent pas. Le bouton de division suit le dernier onglet.
- La barre d'état est bleu nuit au lieu de la couleur d'accent ; les
  réglages utilisent des interrupteurs et une barre de thèmes ; les dialogues
  de confirmation utilisent les boutons de la famille. L'interface utilise la
  police du système.

### Corrigé

- Les couleurs de la coloration syntaxique restent lisibles sur fond clair.
```

- [ ] **Step 4: Full verification**

Run, in order, and read every output:

```bash
cargo fmt --check
RUSTC_WRAPPER= cargo clippy --all-targets -- -D warnings
RUSTC_WRAPPER= cargo test
```

Expected: no formatting diff, no warning, all tests pass (about 1550: the ~1530 of today, minus the 7 removed theme tests, plus the new ones).

- [ ] **Step 5: Manual check**

Go through the manual check list below on Windows, then Linux (Wayland and X11) and macOS (build them or ask the owner). Do not tag the release before it is done.

- [ ] **Step 6: Commit**

```bash
git add Cargo.toml Cargo.lock CHANGELOG.md CHANGELOG.fr.md
git commit -m "chore(release): 0.31.0"
```

---

## Manual check list

Headless tests cannot prove these; check each on Windows, Linux Wayland, Linux X11 and macOS with `RUSTC_WRAPPER= cargo run --release`:

1. **System frame:** Windows/Linux show no system title bar nor border; macOS shows its three buttons over the left of the gradient bar, the app's icon right after them, nothing hidden under them.
2. **Drag:** dragging the empty part of the title bar (and the space around `project · branch`) moves the window; dragging a menu title does not; Windows Aero Snap (drag to a screen edge) still works.
3. **Double click** on the bar's empty part maximizes, again restores.
4. **Window buttons** (Windows/Linux): minimize, maximize/restore (icon changes), close (red on hover); close with unsaved files still asks "Unsaved Changes".
5. **Resize** from each of the 4 edges and 4 corners (corners grab 12 px): cursor changes, the window resizes; not when maximized. The minimum size 600×400 holds.
6. **Maximize** covers the work area without a gap or a stray system caption; restoring gives the previous size. On Windows with several monitors, maximize on the second one too.
7. **Full screen:** macOS green button enters and leaves full screen, the title bar keeps its room. (Coding has no full-screen shortcut on Windows/Linux: F11 is the debugger's step in.)
8. **Menus** File/View/Git/Help open from the gradient, read well (chrome style), every entry does what it did (Open Recent lists and prunes, Quit closes).
9. **Project · branch:** shows the workspace folder and branch; a click on the branch opens the Git side panel; switching branch updates it.
10. **Icon** in the title bar is sharp at 100 %, 150 % and 200 % scaling.
11. **Tabs** in a single pane and in both panes of a split: colored file icons, unsaved dot turning into the cross on hover, middle click closes, right-click menu (Close, Close Others, Close to the Right, Close Saved, Close All), drag to reorder, the wheel scrolls an overflowing strip, a newly active tab scrolls into view, PR/settings/module tabs show their icons, the split / close-split button works, Ctrl+Shift+W and Ctrl+\\ still work.
12. **Themes:** with an old config whose theme is the former default Dark, the app opens in Unicorns; switching the system between light and dark switches Unicorns live; each preset (Dark, Monokai, Solarized, One Dark, Light) recolors the title bar gradient, tabs, status bar, side bars, editor and terminal; editing a custom color while on Unicorns switches to custom colors.
13. **Light Unicorns:** check every side panel (Explorer, Search, Git, Extensions, Run, Outline, Debug), the terminal header, Problems, References, Claude and Markdown panels for text that hard-codes white or gray and becomes unreadable (see risks).
14. **Linux Wayland:** the window can be moved and resized (compositors that refuse `StartDrag`/`BeginResize` from a client are noted).

---

## Self-review

**Spec coverage (sub-project 2):**

| Spec item | Task |
|---|---|
| `with_decorations(false)` on Windows/Linux, macOS under transparent title bar, `resize_edges` each frame | 9 |
| `menu_bar` replaced by `TitleBar`: app icon (`assets/icon.png`, uploaded once), File/View/Git/Help with the same entries in `chrome_style`, `project · branch` (click → Git panel), window buttons | 8 |
| Tabs in each pane with `TabStrip { shrink: false, on_gradient: false }`, modified dot, PR tabs, context menu entries, split button as `trailing`, Ctrl+Shift+W, middle click; `TabManager` state unchanged, `TabEvent`s mapped | 7 |
| Activity bar, sidebar, status bar (`night_deep` + `chrome_text_weak`), terminal and panels take the palette | 6, 10 |
| Dialogs, settings use the kit; duplicate helpers of `widgets.rs` removed | 11 (no helper of `widgets.rs` duplicates the kit: `popup_frame`, the dialogs and toasts stay; the dialogs' buttons move to the kit) |
| `theme.rs` keeps the IDE colors derived from the crate's `Palette`, and `Spacing` | 3, 4 |
| Unicorns preset default, `Palette::family` following the system, seeds ignored | 2, 3, 4 |
| Other presets/custom → `Palette::from_seed`, installed as both palettes, preference forced to luminance | 3, 4 |
| Migration of the old default `dark`, once; other themes kept | 2 |
| Syntax colors: contrast test on Unicorns dark and light, adjusted for that background only | 5 |
| 0.29 caret work kept | untouched (the caret takes `fg_color`, now `palette.text`, as the spec's "text-colored caret") |
| Tests: existing pass; migration; preset changes the gradient; tabs don't shrink and scroll | 2, 3, 7, every task's full run |
| Release with EN + FR changelog, manual check | 12, manual list |

**Placeholders:** none; every code step has its code, every run its command and expected result.

**Type consistency against the crate (v0.2.0):** `TitleBar::new(&Palette).icon(Option<&TextureHandle>).height(f32).show(ui, FnOnce(&mut Ui) -> R)`; `TabStrip { shrink, on_gradient, ..TabStrip::new(id) }`, `show(ui, &[TabView], &Palette, FnMut(&mut Ui, u64), FnOnce(&mut Ui)) -> TabStripOutput`; `TabView` has `icon_color` (v0.2.0); `TabEvent::Move { from, to }` indexes into the slice given (the tabs' order, which `move_tab` uses); `install_with_fonts(ctx, &Palettes, ThemePreference, FontDefinitions)`, `install_visuals(ctx, &Palettes, ThemePreference)`; `Palette::of_ctx(ctx, Theme)`; `kit::segmented(ui, &[(&str, &str)], usize) -> Option<usize>`, `kit::switch_row(ui, &str, Option<&str>, &mut bool) -> bool`, `kit::primary_button/danger_button(ui, impl Into<String>, bool) -> Response`, `kit::icon_button(ui, impl Into<WidgetText>, &str) -> Response`; `color::readable_on`, `color::contrast`; `window::resize_edges(ctx)`; `system_font::load()`. Within the plan: `ui_palette`/`ui_palettes`/`Palette::from_ui`/`Palette.ui` (Task 3) are what Tasks 4, 6, 7, 8, 10, 11 use; `UNICORNS_THEME` (Task 2) is what Tasks 3, 6, 11 use; `TabManager::show(ui, Id, &unicorns_ui::Palette, trailing)` (Task 7) matches its three call sites through `pane_tabs`; `Terminal::show_content(ui, &unicorns_ui::Palette)` (Task 6) matches its caller and test; `app.app_icon` (Task 8) is what `title_bar::show` reads.
