use egui::Color32;

/// Per-channel linear interpolation. `t` is clamped to [0,1].
pub(crate) fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// Perceptual relative luminance in [0,1].
pub(crate) fn luminance(c: Color32) -> f32 {
    (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0
}

/// True if a colour is dark enough to want light text/surfaces lifted toward white.
pub(crate) fn is_dark(c: Color32) -> bool {
    luminance(c) < 0.5
}

/// Pick a readable text colour to draw *on top of* `c` (near-black on light fills, white on dark).
pub(crate) fn on(c: Color32) -> Color32 {
    if luminance(c) > 0.55 {
        Color32::from_rgb(20, 20, 20)
    } else {
        Color32::WHITE
    }
}

/// Semantic colours derived from the 3-colour `config::Theme` seed.
/// Single source of truth for UI rendering. `Copy` so renderers can take it by value.
#[derive(Clone, Copy)]
pub struct Palette {
    /// The crate's palette these colors come from: the title bar, the tabs
    /// and the widget kit draw with it.
    pub ui: unicorns_ui::Palette,
    // Surfaces (depth hierarchy)
    pub bg: Color32,
    pub surface: Color32,
    pub surface_raised: Color32,
    pub overlay: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    // Text
    pub text: Color32,
    pub text_muted: Color32,
    pub text_faint: Color32,
    // Accent
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_muted: Color32,
    pub on_accent: Color32,
    // Semantic
    pub error: Color32,
    pub warning: Color32,
    pub info: Color32,
    pub success: Color32,
    pub hint: Color32,
    // Git
    pub git_added: Color32,
    pub git_modified: Color32,
    pub git_removed: Color32,
    // Editor
    pub line_highlight: Color32,
    pub selection: Color32,
    pub selection_inactive: Color32,
}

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
pub fn ui_palettes(theme: &crate::config::Theme) -> (unicorns_ui::Palettes, egui::ThemePreference) {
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

/// Spacing + corner-rounding scale. Replaces scattered magic numbers. `Copy`.
#[derive(Clone, Copy)]
pub struct Spacing {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub round_sm: f32,
    pub round_md: f32,
    pub round_lg: f32,
}

impl Default for Spacing {
    fn default() -> Self {
        Self {
            xs: 2.0,
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
            round_sm: 4.0,
            round_md: 6.0,
            round_lg: 8.0,
        }
    }
}

/// The app's fonts: egui's defaults plus the Phosphor icons and a Symbola fallback.
pub fn app_fonts() -> egui::FontDefinitions {
    // Load Phosphor icon font so sidebar icons render correctly
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);

    // Add Symbola as a fallback so emoji and symbols (🦄, ●, ⚙, etc.) render correctly
    fonts.font_data.insert(
        "Symbola".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/Symbola.ttf")).into(),
    );
    fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .unwrap()
        .push("Symbola".to_owned());
    let mono = fonts
        .families
        .get_mut(&egui::FontFamily::Monospace)
        .unwrap();
    // An installed Nerd Font supplies the icons of shell prompts (oh-my-posh,
    // starship, powerlevel10k…) in the terminal, before the Symbola fallback.
    if let Some(data) = nerd_font() {
        mono.push(NERD_FONT.to_owned());
        fonts.font_data.insert(NERD_FONT.to_owned(), data);
    }
    mono.push("Symbola".to_owned());
    fonts
}

const NERD_FONT: &str = "NerdFont";

/// The first Nerd Font installed on this machine, read once (fonts are rebuilt
/// on zoom). `None` when there is none.
fn nerd_font() -> Option<std::sync::Arc<egui::FontData>> {
    use std::sync::{Arc, OnceLock};
    static FONT: OnceLock<Option<Arc<egui::FontData>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let path = pick_nerd_font(font_dirs().iter().flat_map(|d| font_files(d, 3)))?;
        let bytes = std::fs::read(path).ok()?;
        Some(Arc::new(egui::FontData::from_owned(bytes)))
    })
    .clone()
}

/// Folders fonts are installed in, for the current user and the system.
fn font_dirs() -> Vec<std::path::PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(std::path::PathBuf::from);
    let mut dirs = Vec::new();
    #[cfg(windows)]
    {
        dirs.extend(env("LOCALAPPDATA").map(|d| d.join(r"Microsoft\Windows\Fonts")));
        dirs.extend(env("WINDIR").map(|d| d.join("Fonts")));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.extend(env("HOME").map(|d| d.join("Library/Fonts")));
        dirs.push("/Library/Fonts".into());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        dirs.extend(env("XDG_DATA_HOME").map(|d| d.join("fonts")));
        if let Some(home) = env("HOME") {
            dirs.push(home.join(".local/share/fonts"));
            dirs.push(home.join(".fonts"));
        }
        dirs.push("/usr/local/share/fonts".into());
        dirs.push("/usr/share/fonts".into());
    }
    dirs
}

/// Font files under `dir`, down to `depth` levels of subfolders.
fn font_files(dir: &std::path::Path, depth: usize) -> Vec<std::path::PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => files.extend(font_files(&path, depth - 1)),
            Ok(t) if t.is_file() => files.push(path),
            _ => {}
        }
    }
    files
}

/// The Nerd Font to load among `files`: a regular weight, the `Mono` variant
/// first (its icons are one cell wide, which keeps the terminal grid aligned),
/// never the proportional `Propo` one.
fn pick_nerd_font(
    files: impl IntoIterator<Item = std::path::PathBuf>,
) -> Option<std::path::PathBuf> {
    files
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_lowercase();
            let font = name.ends_with(".ttf") || name.ends_with(".otf");
            let squashed = name.replace([' ', '-', '_'], "");
            if !font || !squashed.contains("nerdfont") || name.contains("propo") {
                return None;
            }
            // The variant suffix, not a family name such as "JetBrains Mono".
            let mono = squashed.contains("nerdfontmono") || squashed.contains("completemono");
            let stem = name.rsplit_once('.').map_or(name.as_str(), |(s, _)| s);
            let regular = stem.ends_with("regular") || !stem.contains('-');
            let rank = match (mono, regular) {
                (true, true) => 0,
                (false, true) => 1,
                (true, false) => 2,
                (false, false) => 3,
            };
            Some((rank, name, path))
        })
        .min_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)))
        .map(|(_, _, path)| path)
}

/// Rebuild the palette + spacing from config, push the matching egui `Visuals`
/// and UI `text_styles` into the context, and return them for renderers to read.
/// Called once per frame at the top of `layout::render`; cost is negligible.
pub fn apply_theme(ctx: &egui::Context, config: &crate::config::Config) -> (Palette, Spacing) {
    let p = Palette::from_theme(&config.theme);
    let spacing = Spacing::default();

    let mut v = if is_dark(p.bg) {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    v.panel_fill = p.surface;
    v.window_fill = p.surface_raised;
    v.extreme_bg_color = p.bg;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = p.accent;
    v.selection.bg_fill = p.selection;
    v.selection.stroke = egui::Stroke::new(1.0_f32, p.accent);
    v.widgets.inactive.weak_bg_fill = p.surface;
    v.widgets.hovered.weak_bg_fill = p.border;
    v.widgets.active.weak_bg_fill = p.border_strong;
    v.window_stroke = egui::Stroke::new(1.0_f32, p.border);
    ctx.set_visuals(v);

    ctx.style_mut(|style| {
        use egui::{FontFamily, FontId, TextStyle};
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Proportional),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(16.0, FontFamily::Proportional),
        );
    });

    (p, spacing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(names: &[&str]) -> Option<String> {
        pick_nerd_font(names.iter().map(std::path::PathBuf::from))
            .map(|p| p.to_string_lossy().into_owned())
    }

    #[test]
    fn nerd_font_prefers_the_regular_mono_variant() {
        let installed = [
            "Arial.ttf",
            "CaskaydiaCoveNerdFont-SemiBold.ttf",
            "CaskaydiaCoveNerdFontPropo-Regular.ttf",
            "CaskaydiaCoveNerdFont-Regular.ttf",
            "CaskaydiaCoveNerdFontMono-Bold.ttf",
            "CaskaydiaCoveNerdFontMono-Regular.ttf",
            "readme.md",
        ];
        assert_eq!(
            pick(&installed).as_deref(),
            Some("CaskaydiaCoveNerdFontMono-Regular.ttf")
        );
        // Without a Mono variant: the regular weight.
        assert_eq!(
            pick(&installed[..4]).as_deref(),
            Some("CaskaydiaCoveNerdFont-Regular.ttf")
        );
        // "Mono" in the family name is not the Mono variant.
        assert_eq!(
            pick(&[
                "JetBrainsMonoNerdFont-Regular.ttf",
                "MesloLGLNerdFontMono-Regular.ttf"
            ])
            .as_deref(),
            Some("MesloLGLNerdFontMono-Regular.ttf")
        );
        // Older naming, with spaces ("Nerd Font Complete").
        assert_eq!(
            pick(&["Hack Regular Nerd Font Complete Mono.ttf"]).as_deref(),
            Some("Hack Regular Nerd Font Complete Mono.ttf")
        );
    }

    #[test]
    fn no_nerd_font_without_one_installed() {
        assert_eq!(pick(&["Arial.ttf", "Consolas.ttf", "NerdFont.txt"]), None);
        assert_eq!(pick(&["FiraCodeNerdFontPropo-Regular.ttf"]), None);
    }

    #[test]
    fn font_files_walks_subfolders_up_to_the_depth() {
        let d = tempfile::tempdir().unwrap();
        let deep = d.path().join("a").join("b");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(d.path().join("top.ttf"), "").unwrap();
        std::fs::write(d.path().join("a").join("mid.ttf"), "").unwrap();
        std::fs::write(deep.join("low.ttf"), "").unwrap();
        let names = |depth| {
            let mut n: Vec<_> = font_files(d.path(), depth)
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            n.sort();
            n
        };
        assert_eq!(names(1), ["mid.ttf", "top.ttf"]);
        assert_eq!(names(2), ["low.ttf", "mid.ttf", "top.ttf"]);
        assert!(font_files(&d.path().join("missing"), 3).is_empty());
    }

    #[test]
    fn mix_midpoint_is_grey() {
        let m = mix(Color32::BLACK, Color32::WHITE, 0.5);
        assert!((127..=128).contains(&m.r()));
    }

    #[test]
    fn luminance_bounds() {
        assert!(luminance(Color32::WHITE) > 0.99);
        assert!(luminance(Color32::BLACK) < 0.01);
    }

    #[test]
    fn dark_detection() {
        assert!(is_dark(Color32::from_rgb(30, 30, 30)));
        assert!(!is_dark(Color32::from_rgb(246, 246, 246)));
    }

    #[test]
    fn on_picks_contrasting_text() {
        assert_eq!(on(Color32::from_rgb(0, 122, 204)), Color32::WHITE);
        assert_eq!(
            on(Color32::from_rgb(166, 226, 46)),
            Color32::from_rgb(20, 20, 20)
        );
    }

    fn dark_theme() -> crate::config::Theme {
        crate::config::Theme {
            name: "dark".into(),
            background: [30, 30, 30],
            foreground: [212, 212, 212],
            accent: [0, 122, 204],
        }
    }

    fn light_theme() -> crate::config::Theme {
        crate::config::Theme {
            name: "light".into(),
            background: [246, 246, 246],
            foreground: [40, 40, 40],
            accent: [166, 226, 46],
        }
    }

    #[test]
    fn mix_clamps_t_and_hits_endpoints() {
        let a = Color32::from_rgb(10, 20, 30);
        let b = Color32::from_rgb(200, 100, 0);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, -3.0), a);
        assert_eq!(mix(a, b, 7.0), b);
        // Per-channel, rounded, alpha dropped to opaque.
        assert_eq!(mix(a, b, 0.25), Color32::from_rgb(58, 40, 23));
        let translucent = Color32::from_rgba_unmultiplied(100, 100, 100, 10);
        assert_eq!(mix(translucent, translucent, 0.5).a(), 255);
    }

    #[test]
    fn luminance_weights_green_most() {
        let r = luminance(Color32::from_rgb(255, 0, 0));
        let g = luminance(Color32::from_rgb(0, 255, 0));
        let b = luminance(Color32::from_rgb(0, 0, 255));
        assert!(g > r && r > b);
        assert!((r + g + b - 1.0).abs() < 1e-4);
    }

    #[test]
    fn dark_and_on_thresholds() {
        // luminance exactly 0.5 is not dark
        let mid = Color32::from_gray(128);
        assert!(!is_dark(mid));
        assert!(is_dark(Color32::from_gray(127)));
        // `on` switches at 0.55
        assert_eq!(on(Color32::from_gray(140)), Color32::WHITE);
        assert_eq!(on(Color32::from_gray(141)), Color32::from_rgb(20, 20, 20));
    }

    #[test]
    fn palette_copies_seed_colours() {
        let t = dark_theme();
        let p = Palette::from_theme(&t);
        assert_eq!(p.bg, Color32::from_rgb(30, 30, 30));
        assert_eq!(p.text, Color32::from_rgb(212, 212, 212));
        assert_eq!(p.accent, Color32::from_rgb(0, 122, 204));
    }

    #[test]
    fn muted_text_sits_between_fg_and_bg() {
        let p = Palette::from_theme(&dark_theme());
        assert!(p.text.r() > p.text_muted.r());
        assert!(p.text_muted.r() > p.text_faint.r());
        assert!(p.text_faint.r() > p.bg.r());
        assert_eq!(p.hint, p.text_muted);
    }

    #[test]
    fn spacing_scale_is_monotonic() {
        let s = Spacing::default();
        assert!(s.xs < s.sm && s.sm < s.md && s.md < s.lg);
        assert!(s.round_sm < s.round_md && s.round_md < s.round_lg);
        assert_eq!(s.md, 8.0);
    }

    #[test]
    fn apply_theme_dark_config_sets_visuals_and_fonts() {
        let ctx = egui::Context::default();
        let config = crate::config::Config::default();
        let (p, s) = apply_theme(&ctx, &config);
        assert_eq!(p.bg, unicorns_ui::Palette::family(egui::Theme::Dark).bg);
        assert_eq!(s.md, Spacing::default().md);
        let style = ctx.style();
        let v = &style.visuals;
        assert!(v.dark_mode);
        assert_eq!(v.panel_fill, p.surface);
        assert_eq!(v.window_fill, p.surface_raised);
        assert_eq!(v.extreme_bg_color, p.bg);
        assert_eq!(v.override_text_color, Some(p.text));
        assert_eq!(v.hyperlink_color, p.accent);
        assert_eq!(v.selection.bg_fill, p.selection);
        assert_eq!(v.selection.stroke.color, p.accent);
        assert_eq!(v.widgets.inactive.weak_bg_fill, p.surface);
        assert_eq!(v.widgets.hovered.weak_bg_fill, p.border);
        assert_eq!(v.widgets.active.weak_bg_fill, p.border_strong);
        assert_eq!(v.window_stroke.color, p.border);
        use egui::TextStyle;
        let size = |ts: TextStyle| style.text_styles[&ts].size;
        assert_eq!(size(TextStyle::Small), 12.0);
        assert_eq!(size(TextStyle::Body), 13.0);
        assert_eq!(size(TextStyle::Button), 13.0);
        assert_eq!(size(TextStyle::Heading), 16.0);
    }

    #[test]
    fn apply_theme_light_config_uses_light_visuals() {
        let ctx = egui::Context::default();
        let config = crate::config::Config {
            theme: light_theme(),
            ..Default::default()
        };
        let (p, _) = apply_theme(&ctx, &config);
        let style = ctx.style();
        assert!(!style.visuals.dark_mode);
        assert_eq!(style.visuals.panel_fill, p.surface);
    }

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
        let (ps, pref) = ui_palettes(&preset(
            "light",
            [246, 246, 246],
            [40, 40, 40],
            [0, 103, 184],
        ));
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
            assert_eq!(
                (p.error, p.warning, p.success),
                (p.ui.error, p.ui.warning, p.ui.success)
            );
            assert_eq!(
                (
                    p.selection.a(),
                    p.selection_inactive.a(),
                    p.accent_muted.a()
                ),
                (95, 45, 48)
            );
            assert_eq!(p.overlay.a(), 150);
            assert_ne!(p.line_highlight, p.bg, "{}", theme.name);
        }
        // Git marks don't depend on the theme.
        let (a, b) = (
            Palette::from_theme(&dark_theme()),
            Palette::from_theme(&light_theme()),
        );
        assert_eq!(
            (a.git_added, a.git_modified, a.git_removed),
            (b.git_added, b.git_modified, b.git_removed)
        );
    }

    #[test]
    fn the_shared_look_crate_is_linked() {
        let family = unicorns_ui::Palette::family(egui::Theme::Dark);
        assert!(family.dark);
        assert_eq!(family.gradient.len(), 3);
    }
}
