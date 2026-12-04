# Unicorns UI — Shared Look for the Unicorns Apps

**Date:** 2026-12-04
**Scope:** A shared Rust crate, `unicorns-ui`, carrying the look of the Unicorns
apps (browsingUnicorns, sendingUnicorns, Coding Unicorns), and Coding Unicorns
moved onto it with the family's frameless, gradient title bar.

---

## Goals

- **One look everywhere.** browsingUnicorns and sendingUnicorns already share a
  look (night purple and cyan, a gradient title bar without the system frame,
  the system's UI font, Phosphor icons, 8 px corners, light/dark following the
  system), but by copying the same files into each repository. Coding Unicorns
  looks like VSCode. All three should take their look from one place.
- **Coding Unicorns can override it.** The family look is Coding's default
  theme; its presets and custom colors change everything, title bar gradient
  included.
- **No look change for browsing and sending** when they move onto the crate.

## Decisions

| Question | Decision |
|---|---|
| How far does Coding follow the family? | All the way: frameless window, gradient title bar, family palette and widgets. |
| Where does the shared code live? | A new repository, `Ajustor/unicornsUi`, one crate `unicorns-ui`, used as a git dependency pinned to a tag. |
| What can Coding override? | Everything. Default = family palette; a preset or custom colors replace the whole palette, the gradient derived from the accent. |
| Title bar with Coding's menus and split editor | Layout B: the title bar holds the app's icon, the File/View/Git/Help menus, `project · branch` and the window buttons; each editor pane shows its own tabs above its code. |
| Tab width in Coding | Tabs never shrink: full width with the file name, scrolled horizontally (wheel, active tab scrolled into view) when they overflow. |
| App mark in the title bar | The app's own icon (`assets/icon.png`), never an emoji. |
| Crate location | A sibling folder of the apps, `C:\Users\alexa\dev\perso\unicornsUi`; the GitHub repository is created by the owner and added as its remote. |
| Crate scope | Foundations and building blocks (approach 1): palette, install, font, window, title bar, tab strip, widget kit. Not an application framework. |

## Delivery

Four sub-projects, in this order. This spec details the first two; the last
two get a short spec of their own in their repository.

1. **`unicornsUi` v0.1.0** — new repository in `../unicornsUi` (next to
   `writingUnicorns`), the crate extracted from
   browsingUnicorns and sendingUnicorns, tests, CI, tag `v0.1.0`.
2. **Coding Unicorns on `unicorns-ui`** — released as 0.30.0.
3. **sendingUnicorns on `unicorns-ui`** — its copies of `theme`, `window_frame`,
   `system_font` and its title bar removed. No visible change.
4. **browsingUnicorns on `unicorns-ui`** — likewise, plus `panel_kit` and
   `tab_strip` (`shrink: true`). No visible change.

---

## Sub-project 1 — The `unicorns-ui` crate

### Repository

`Ajustor/unicornsUi`, a single library crate `unicorns-ui`, edition 2024,
`rust-version = "1.89"` (as browsing and sending), MIT. Dependencies: `egui`
0.31, `egui-phosphor` 0.9, `log`. `publish = false`. Apps depend on it with:

```toml
unicorns-ui = { git = "https://github.com/Ajustor/unicornsUi", tag = "v0.1.0" }
```

Semver: any visible or API change bumps the minor version while in 0.x. Apps
upgrade when they choose.

CI: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
`cargo test` on Windows, Linux and macOS.

### Modules

The code is taken from browsingUnicorns and sendingUnicorns (their `theme.rs`,
`window_frame.rs`, `system_font.rs`, `panel_kit.rs`, `tab_strip.rs`, title
bar), which are near copies of each other; where they differ, browsing's
version wins unless sending's is a strict improvement (noted in the plan).

#### `palette`

```rust
pub struct Palette {
    pub dark: bool,
    // Surfaces
    pub bg: Color32,          // main content (editor, page)
    pub panel: Color32,       // panels, cards' surroundings
    pub side: Color32,        // side bars
    pub hover: Color32,
    pub border: Color32,
    pub field: Color32,       // text fields
    pub field_border: Color32,
    // Chrome (title bar and what sits on the gradient)
    pub gradient: [Color32; 3],
    pub night: Color32,       // active tab, toolbars
    pub night_deep: Color32,  // fields on the chrome, status bar
    pub night_hover: Color32,
    pub chrome_text: Color32,
    pub chrome_text_weak: Color32,
    // Text and accents
    pub text: Color32,
    pub text_weak: Color32,
    pub accent: Color32,      // violet (light) / cyan (dark), as today
    pub accent_text: Color32, // accent readable as text on `panel`
    pub cyan: Color32,
    // Semantics
    pub error: Color32,
    pub warning: Color32,
    pub success: Color32,
}

impl Palette {
    /// The family's colors, as browsing and sending have them today.
    pub fn family(theme: egui::Theme) -> Self;
    /// A palette from three seed colors: surfaces mixed toward white (dark
    /// background) or black (light), the gradient derived from the accent.
    pub fn from_seed(bg: Color32, fg: Color32, accent: Color32) -> Self;
}

pub struct Palettes { pub dark: Palette, pub light: Palette }
```

`from_seed` takes over Coding's current derivation (`src/ui/theme.rs`,
`Palette::from_theme`): luminance decides light or dark, surfaces are mixed
toward white or black, `text_weak = mix(fg, bg, 0.40)`. The chrome stays dark
whatever the seed: the gradient is the accent darkened in three steps, each
darkened further until the chrome text reads on it (contrast ≥ 4.5:1), so it
keeps the accent's hue.

#### `install`

- `install(ctx, &Palettes, ThemePreference)` — stores the palettes in egui's
  data (`Palette::of(ui)` returns the one of `ui.visuals().dark_mode`), then
  fonts, both `Visuals`, the
  theme preference, scroll bar sizes (`floating_width = 6`, `bar_width = 12`),
  spacing (`button_padding = (8, 4)`, `item_spacing = (8, 6)`,
  `interact_size.y = 24`).
- `visuals(&Palette) -> Visuals` — 8 px corners (10 px windows), 1 px
  outlines, fills and strokes as browsing's `visuals()` today.
- `chrome_style(ui, &Palette)` — the style of widgets drawn on the gradient
  or on `night`.
- `fonts() -> FontDefinitions` — the system font first in `Proportional`,
  then egui's, then Phosphor. Apps that add fonts (Coding's Symbola,
  monospace) extend the returned definitions.

#### `system_font`

Unchanged from browsing: candidate paths per OS, first one found is loaded.

#### `window`

From `window_frame.rs`: `resizable(ctx)`, `resize_edges(ctx)` (4 px border,
12 px corners), `fullscreen_commands`. macOS keeps its frame; the content is
drawn under its transparent title bar (`MACOS_BUTTONS` room left).

#### `title_bar`

```rust
pub struct TitleBar<'a> { palette: &'a Palette, height: f32, icon: Option<&'a TextureHandle> }
impl TitleBar<'_> {
    pub fn show<R>(self, ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R;
}
```

Paints the gradient, draws the app's icon (`icon`, 18 px, at the left; left
out when `None`), makes the empty space drag the window (double click:
maximize/restore), draws minimize/maximize/close on Windows and Linux, leaves
room for macOS's buttons, and gives `content` the space in between with
`chrome_style` applied.

#### `tabs`

```rust
pub struct TabStrip { pub id: Id, pub shrink: bool, pub on_gradient: bool, pub min_width: f32, pub max_width: f32 }
pub struct TabView<'a> { pub key: u64, pub active: bool, pub label: &'a str,
                         pub icon: Option<&'a str>, pub modified: bool, pub tooltip: Option<&'a str> }
pub enum TabEvent { Activate(u64), Close(u64), Move { from: usize, to: usize } }

impl TabStrip {
    pub fn show(&self, ui: &mut Ui, tabs: &[TabView], palette: &Palette,
                context_menu: impl FnMut(&mut Ui, u64),
                trailing: impl FnOnce(&mut Ui)) -> TabStripOutput; // events + each tab's rect
}
```

Active tab on `night` (or `bg` when not on the gradient) with top corners
rounded, inactive ones transparent with `chrome_text_weak`/`text_weak`;
modified dot replaced by ✕ on hover; middle click closes; drag to reorder; a
hidden-bar horizontal scroll area driven by the wheel, the newly active tab
scrolled into view. `shrink: true` shares the room between tabs down to
`min_width` before scrolling (browsing); `shrink: false` keeps each tab at
its natural width up to `max_width` (Coding). `trailing` draws after the last
tab (browsing's +, Coding's split button). `context_menu` fills the
right-click menu of the tab with that key (egui's `context_menu` on the tab's
response), so each app keeps its own entries.

#### `kit`

browsing's `panel_kit`, taking colors from the `Palette` stored by `install`
in egui's data (`Palette::of(ui)`): `card`, `card_frame`, `card_title`,
`list_row`, `list_heading`, `primary_button`, `danger_button`, `icon_button`,
`field`, `search_field`, `switch`, `switch_row`, `segmented`, `icon_tabs`,
`chip`, `badge`, `empty_state`, `pill`. browsing-only helpers (`site_badge`)
stay in browsing.

### Tests (crate)

- WCAG contrast ≥ 4.5:1 for `text`/`bg`, `text`/`panel`, `chrome_text`/each
  gradient stop, `accent_text`/`panel`, in `family(Dark)`, `family(Light)` and
  `from_seed` of Coding's presets.
- `from_seed`: a light seed gives a light palette; the gradient keeps the
  accent's hue and the chrome text reads on every stop.
- `TabStrip`, rendered headless (`egui::Context::run` with set input): a
  click activates, a middle click closes, a drag reorders; with `shrink:
  false` the tab widths don't change as tabs are added, and past the room the
  strip scrolls instead.
- `TitleBar`: the content closure gets the room between the app's mark and
  the window buttons.

---

## Sub-project 2 — Coding Unicorns on `unicorns-ui`

### Window and title bar

- Windows and Linux: `ViewportBuilder::with_decorations(false)`,
  `unicorns_ui::window::resize_edges` each frame. macOS keeps its frame and
  draws under the transparent title bar.
- The `menu_bar` panel (`src/ui/layout.rs`) is replaced by a `TitleBar`: the
  app's icon (`assets/icon.png`, already decoded by `load_icon` in
  `src/main.rs`, uploaded once as a texture),
  the File / View / Git / Help menus (same entries as today, in
  `chrome_style`), `project · branch` (a click on the branch opens the Git
  panel), the window buttons.

### Editor tabs

- Each editor pane (main and split) shows its tabs above its code with
  `TabStrip { shrink: false, on_gradient: false, .. }`.
- Kept as today: modified dot, pull request tabs, the right-click menu
  (Close Others, Close to the Right, Close Saved, Close All), the split
  button (as `trailing`), Ctrl+Shift+W, middle click. `TabManager` is
  unchanged; only the drawing moves to the crate, `TabEvent`s are mapped to
  the existing actions.

### Rest of the layout

Activity bar, sidebar, status bar, terminal, Problems / References / Claude /
Markdown panels keep their places and take the palette's colors. The status
bar uses `night_deep` with `chrome_text_weak` (instead of the accent). Dialogs,
command palette, settings and popups use the `kit` (cards, buttons, switches,
segmented choices); the helpers of `src/ui/widgets.rs` that duplicate the kit
are removed, the others stay.

### Theme and overrides

- `src/ui/theme.rs` keeps only the IDE's own colors (current line, word
  occurrences, selection, diff gutter, minimap, diagnostics), derived from the
  crate's `Palette`, and `Spacing`.
- New preset **Unicorns**, the default: `Palette::family`, following the
  system's light or dark theme. Config: `Theme { name: "unicorns", .. }`; the
  three seed colors are ignored for this preset.
- The existing presets (dark, monokai, solarized-dark, one-dark, light) and
  custom colors go through `Palette::from_seed`; they change everything, the
  title bar gradient included. Coding then installs that palette as both
  `Palettes::dark` and `Palettes::light`, with the preference forced to its
  luminance (dark or light), so the system's theme does not override it.
- **Migration:** a saved theme named `dark` with the old default colors
  (`[30,30,30]`, `[212,212,212]`, `[0,122,204]`) becomes `unicorns`, once, on
  load. Any other saved theme is kept.
- **Syntax colors** (`editor/highlight.rs`) are unchanged, but a test checks
  each token color's contrast on the Unicorns editor background, dark and
  light; a color under 4.5:1 is adjusted for that background only.
- The 0.29 caret work stays (text-colored caret with a background edge,
  width and blink settings).

### Tests (Coding)

- The existing headless editor and layout tests pass.
- Config migration: old default → `unicorns`; a custom `dark` and every
  other preset untouched.
- Choosing a preset changes the palette's gradient.
- Tabs don't shrink: adding tabs keeps their widths; past the pane's width the
  strip scrolls and the active tab is visible.

### Release

Coding Unicorns 0.30.0, with English and French changelog entries. Before the
release, a manual check on Windows, Linux (Wayland and X11) and macOS:
dragging, double click, resizing from every edge and corner, window buttons,
fullscreen.

## Risks

- **Frameless window on Linux** (Wayland/X11 resizing, dragging): taken as-is
  from browsing and sending, which ship it; checked by hand on each OS.
- **Coding's tab features** (PR tabs, context menu, split) must survive the
  move to `TabStrip`: covered by the existing tab tests plus the new ones.

## Out of scope

- An application framework or layout manager in the crate.
- A theme editor beyond the existing presets and three colors.
- Changing browsing's or sending's look.
