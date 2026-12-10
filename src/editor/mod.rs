pub mod auto_close;
pub mod autocomplete;
pub mod bracket_match;
pub mod buffer;
pub mod cursor;
pub mod diff;
pub mod folding;
pub mod highlight;
pub mod hover;
pub mod indent;
pub mod text_format;
pub mod utils;

mod input;
mod line_diff;
mod multi_cursor;
mod search;
mod word_analysis;
mod wrap;

use autocomplete::Autocomplete;
use bracket_match::find_matching_bracket;

/// Documents longer than this rebuild their whole-file data (folds, minimap)
/// only once typing pauses for [`SCAN_PAUSE`].
const BIG_DOCUMENT_LINES: usize = 5_000;
const SCAN_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);

/// Past this size a document is a large file ([`Editor::large_file`]).
pub const LARGE_FILE_BYTES: usize = 10 * 1024 * 1024;
pub const LARGE_FILE_LINES: usize = 200_000;

/// Lines longer than this (bytes) are drawn only where visible and measured
/// as monospace: laying out a megabyte-long line (minified JSON…) every frame
/// freezes the editor.
pub(crate) const LONG_LINE_BYTES: usize = 4_000;
/// Documents with a line longer than this (chars) are not syntax highlighted,
/// like VS Code's `editor.maxTokenizationLineLength`.
pub(crate) const MAX_TOKENIZED_LINE_CHARS: usize = 20_000;
/// Documents with more lines than this are highlighted only around what is
/// visible, not as a whole.
pub(crate) const VIEWPORT_THRESHOLD: usize = 4000;

/// Space left each side of an inlay, in character widths.
const INLAY_MARGIN: f32 = 0.3;

/// A hint drawn inside a line (see [`crate::plugin::InlineHint`]).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Inlay {
    /// The column it is drawn at, between the characters `col - 1` and `col`.
    pub col: usize,
    /// The characters `from..col` are hidden behind it (a key behind its
    /// translation); `from == col` hides nothing.
    pub from: usize,
    pub text: String,
    /// File and 0-based line Ctrl+click on it (or on what it stands for) opens.
    pub target: Option<(std::path::PathBuf, usize)>,
}

impl Inlay {
    /// Characters hidden behind it.
    fn hidden(&self) -> usize {
        self.col - self.from
    }
}

/// Width of an inlay showing `text`: the text with a space each side (in the
/// editor's monospace font, which makes it exact) and its margins.
fn inlay_width(text: &str, char_width: f32) -> f32 {
    (text.chars().count() as f32 + 2.0 + 2.0 * INLAY_MARGIN) * char_width
}

/// Pixels the inlays of a line (sorted by column) add before column `col`,
/// less the characters they hide. `at_char`: where the character at `col`
/// starts, after an inlay standing at `col`; otherwise where the caret at
/// `col` stands, before it. A column hidden behind an inlay is at its start.
fn inlay_shift(inlays: &[Inlay], col: usize, at_char: bool, char_width: f32) -> f32 {
    inlays
        .iter()
        .map(|inlay| {
            if inlay.col < col || (at_char && inlay.col == col) {
                inlay_width(&inlay.text, char_width) - inlay.hidden() as f32 * char_width
            } else if col > inlay.from {
                -((col - inlay.from) as f32) * char_width
            } else {
                0.0
            }
        })
        .sum()
}

/// The tokens of a line with its inlays between them: each inlay in a muted,
/// italic pill (a space each side on a raised background), `INLAY_MARGIN`
/// from the text around it, in place of the characters it hides.
fn append_with_inlays(
    job: &mut egui::text::LayoutJob,
    tokens: &[highlight::Token],
    inlays: &[Inlay],
    font_id: &egui::FontId,
    char_width: f32,
    palette: &crate::ui::theme::Palette,
    syntax: &highlight::SyntaxColors,
) {
    let margin = INLAY_MARGIN * char_width;
    let mut pending = inlays.iter().peekable();
    let mut col = 0;
    // Space owed before the next text, right after a pill.
    let mut lead = 0.0;
    let pill = |job: &mut egui::text::LayoutJob, text: &str, lead: &mut f32| {
        job.append(
            &format!(" {text} "),
            *lead + margin,
            egui::TextFormat {
                font_id: font_id.clone(),
                color: palette.text_muted,
                background: palette.surface_raised,
                italics: true,
                ..Default::default()
            },
        );
        *lead = margin;
    };
    for tok in tokens {
        let format = egui::TextFormat {
            font_id: font_id.clone(),
            color: syntax.get(tok.kind),
            ..Default::default()
        };
        let mut piece = String::new();
        for ch in tok.text.chars() {
            while let Some(inlay) = pending.next_if(|i| i.col == col) {
                if !piece.is_empty() {
                    job.append(&std::mem::take(&mut piece), lead, format.clone());
                    lead = 0.0;
                }
                pill(job, &inlay.text, &mut lead);
            }
            // The pill coming next stands for this character.
            if pending.peek().is_none_or(|i| i.from > col) {
                piece.push(ch);
            }
            col += 1;
        }
        if !piece.is_empty() {
            job.append(&piece, lead, format);
            lead = 0.0;
        }
    }
    // Inlays at the end of the line (or past it, from a stale answer).
    for inlay in pending {
        pill(job, &inlay.text, &mut lead);
    }
}

/// Pixel width of the first `cols` chars of `line`.
/// Characters in one indent level: `size` spaces, or a single tab.
fn indent_unit_chars(spaces: bool, size: usize) -> usize {
    if spaces {
        size.max(1)
    } else {
        1
    }
}

/// Whole indent levels in `line`'s leading spaces (or tabs).
fn indent_levels(line: &str, spaces: bool, unit: usize) -> usize {
    let indent = if spaces { ' ' } else { '\t' };
    line.chars().take_while(|&c| c == indent).count() / unit.max(1)
}

fn prefix_width(
    ui: &egui::Ui,
    line: &str,
    cols: usize,
    font_id: &egui::FontId,
    char_width: f32,
) -> f32 {
    if line.len() > LONG_LINE_BYTES {
        return cols as f32 * char_width;
    }
    ui.fonts_mut(|f| {
        f.layout_no_wrap(
            line.chars().take(cols).collect(),
            font_id.clone(),
            egui::Color32::WHITE,
        )
        .size()
        .x
    })
}
use buffer::Buffer;
use cursor::Cursor;
use diff::{DIFF_ADDED, DIFF_MODIFIED, DIFF_UNCHANGED};
use folding::compute_fold_regions;

/// Width of the fold-marker column at the right edge of the gutter: the
/// markers are drawn centered in it and a click anywhere in it toggles a fold.
const FOLD_MARKER_W: f32 = 14.0;

/// Horizontal center of the fold markers, relative to the editor's left edge.
fn fold_marker_x(gutter_width: f32) -> f32 {
    gutter_width - FOLD_MARKER_W / 2.0
}
use highlight::Highlighter;
use hover::{inline_markdown_job, parse_hover_sections, HoverSection, ProseColors};
use indent::detect_indent;
use std::path::PathBuf;
use utils::{find_next_occurrence, get_word_at};

/// A modified file's editing state, kept in memory while another tab is shown
/// (a tab holds no content of its own). Made by [`Editor::park`].
pub struct ParkedDoc {
    buffer: Buffer,
    cursor: Cursor,
    extra_cursors: Vec<Cursor>,
    text_format: text_format::TextFormat,
    decoded_lossy: bool,
    scroll_offset: egui::Vec2,
}

impl ParkedDoc {
    /// The bytes to write to disk: the buffer in the file's own line endings/BOM.
    pub fn encoded(&self) -> Vec<u8> {
        text_format::encode(&self.buffer.to_string(), self.text_format)
    }
}

/// Shortcuts follow the platform's conventions.
const MAC: bool = cfg!(target_os = "macos");

/// The modifier that moves, selects and deletes by word: Option on macOS,
/// Ctrl elsewhere (where Alt+Left/Right navigate back/forward).
fn word_modifier(m: &egui::Modifiers, mac: bool) -> bool {
    if mac {
        m.alt && !m.ctrl && !m.mac_cmd
    } else {
        m.ctrl && !m.alt
    }
}

/// One highlighted occurrence of the word under the caret: a tinted box with
/// an accent outline, so every use stands out from the selection color.
fn paint_occurrence(
    painter: &egui::Painter,
    rect: egui::Rect,
    palette: &crate::ui::theme::Palette,
) {
    painter.rect_filled(rect, 2.0, palette.accent_muted);
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(1.0_f32, palette.accent.gamma_multiply(0.7)),
        egui::StrokeKind::Inside,
    );
}

/// Badge text and color of a diagnostic severity.
fn diagnostic_badge(sev: &crate::lsp::client::DiagSeverity) -> (&'static str, egui::Color32) {
    use crate::lsp::client::DiagSeverity;
    match sev {
        DiagSeverity::Error => ("⛔ Error", egui::Color32::from_rgb(230, 70, 70)),
        DiagSeverity::Warning => ("⚠ Warning", egui::Color32::from_rgb(230, 185, 30)),
        _ => ("ℹ Info", egui::Color32::from_rgb(80, 130, 220)),
    }
}

/// A diagnostic in a tooltip on the palette's raised surface: its severity
/// badge, then its message.
fn diagnostic_label(
    ui: &mut egui::Ui,
    msg: &str,
    sev: &crate::lsp::client::DiagSeverity,
    palette: &crate::ui::theme::Palette,
) {
    let (badge, color) = diagnostic_badge(sev);
    let color = unicorns_ui::color::readable_on(color, palette.surface_raised, 4.5);
    ui.label(egui::RichText::new(badge).color(color).size(11.0));
    ui.add_space(2.0);
    ui.label(egui::RichText::new(msg).color(palette.text).size(13.0));
}

/// The blame of a line, a few columns after `end` (its text's end, at the
/// row's vertical middle), dimmed.
fn paint_inline_blame(
    painter: &egui::Painter,
    end: egui::Pos2,
    text: &str,
    font: &egui::FontId,
    char_width: f32,
    color: egui::Color32,
) {
    painter.text(
        end + egui::vec2(3.0 * char_width, 0.0),
        egui::Align2::LEFT_CENTER,
        text,
        egui::FontId::new(font.size * 0.9, font.family.clone()),
        color,
    );
}

/// A caret: a vertical bar from `top`, `height` tall, edged with the
/// background color so it stands out from what touches it (the box of a
/// matching bracket, of an occurrence, a selection).
fn paint_caret(
    painter: &egui::Painter,
    top: egui::Pos2,
    height: f32,
    stroke: egui::Stroke,
    bg: egui::Color32,
) {
    // Centered on the slot between two glyphs, whatever its width.
    let x = top.x.round();
    let seg = [egui::pos2(x, top.y), egui::pos2(x, top.y + height)];
    painter.line_segment(seg, egui::Stroke::new(stroke.width + 2.0, bg));
    painter.line_segment(seg, stroke);
}

/// The box around a bracket matching the one at the caret, `cell` being the
/// bracket's character cell. Inset from the cell's sides: the caret stands on
/// one of them and was lost in the box's edge.
fn paint_bracket_match(painter: &egui::Painter, cell: egui::Rect) {
    let r = cell.shrink2(egui::vec2(2.0, 1.0));
    painter.rect_filled(
        r,
        2.0,
        egui::Color32::from_rgba_unmultiplied(100, 160, 255, 40),
    );
    painter.rect_stroke(
        r,
        2.0,
        egui::Stroke::new(
            1.0_f32,
            egui::Color32::from_rgba_unmultiplied(100, 160, 255, 160),
        ),
        egui::StrokeKind::Inside,
    );
}

/// macOS: Cmd+Left/Right jump to the line start/end.
fn line_edge_modifier(m: &egui::Modifiers, mac: bool) -> bool {
    mac && m.mac_cmd && !m.alt && !m.ctrl
}

/// Whether `key` with `m` held types a char (sent as a `Text` event along with
/// the key press) rather than running a command or moving the caret.
fn types_text(key: egui::Key, m: &egui::Modifiers) -> bool {
    use egui::Key as K;
    // Letters and digits: the only keys named by one alphanumeric char.
    let alphanumeric = matches!(key.name().as_bytes(), [c] if c.is_ascii_alphanumeric());
    !m.command
        && !m.ctrl
        && !m.alt
        && !m.mac_cmd
        && (alphanumeric
            || matches!(
                key,
                K::Space
                    | K::Colon
                    | K::Comma
                    | K::Backslash
                    | K::Slash
                    | K::Pipe
                    | K::Questionmark
                    | K::Exclamationmark
                    | K::OpenBracket
                    | K::CloseBracket
                    | K::OpenCurlyBracket
                    | K::CloseCurlyBracket
                    | K::Backtick
                    | K::Minus
                    | K::Period
                    | K::Plus
                    | K::Equals
                    | K::Semicolon
                    | K::Quote
            ))
}

/// Editor state right after the last typed char: primary cursor position, whether
/// it has a selection, extra cursor count and content version. Typing continues
/// the current undo burst only while this is unchanged.
type TypingBurstState = ((usize, usize), bool, usize, i32);

/// What the last typed char of a run was, to cut the run into undo steps the
/// way VS Code does: one per word, a space opening the next word's step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum TypingKind {
    /// Anything but a space or tab.
    Other,
    /// A space or tab after something else.
    FirstSpace,
    /// A space or tab after another one.
    MoreSpace,
}

impl TypingKind {
    fn of(ch: char, prev: Option<TypingKind>) -> Self {
        match (ch, prev) {
            (' ' | '\t', Some(TypingKind::FirstSpace | TypingKind::MoreSpace)) => Self::MoreSpace,
            (' ' | '\t', _) => Self::FirstSpace,
            _ => Self::Other,
        }
    }

    /// Whether typing a `next` char after `self` starts a new undo step: where
    /// words and spaces meet, except right after the first space.
    fn splits_before(self, next: TypingKind) -> bool {
        let is_space = |k| k != TypingKind::Other;
        self != TypingKind::FirstSpace && is_space(self) != is_space(next)
    }
}

pub struct Editor {
    pub buffer: Buffer,
    pub cursor: Cursor,
    pub extra_cursors: Vec<Cursor>,
    pub highlighter: Highlighter,
    pub autocomplete: Autocomplete,
    pub scroll_offset: egui::Vec2,
    pub current_path: Option<PathBuf>,
    pub is_modified: bool,
    pub line_height: f32,
    pub char_width: f32,
    pub show_find: bool,
    pub find_query: String,
    find_matches: Vec<search::FindMatch>,
    find_current: usize,
    /// Focus (and select) the find field on the next frame.
    find_focus_pending: bool,
    pub show_goto_line: bool,
    pub goto_line_input: String,
    /// Set to true to scroll the viewport so the cursor is visible on the next frame.
    pub scroll_to_cursor: bool,
    /// Set to true to request keyboard focus on the next frame (e.g. after opening a file).
    pub focus_requested: bool,
    /// Whether the editor held the keyboard focus during the last `show()`
    /// (tells which split pane is active).
    pub has_focus: bool,
    /// Whether another widget (a text field…) held the keyboard focus during the
    /// last `show()`. While set, the editor doesn't reclaim a free focus: a field
    /// that just gave it up on Enter would otherwise hand that Enter to the editor.
    other_had_focus: bool,
    /// Populated by Ctrl+click; consumed by the app to navigate to definition.
    pub go_to_definition_request: Option<String>,
    /// Populated by Ctrl+click on an inlay with a target (a translation key);
    /// consumed by the app to open that file at that 0-based line.
    pub go_to_location_request: Option<(std::path::PathBuf, usize)>,
    /// Word under the mouse when Ctrl is held: (row, start_col, end_col).
    pub ctrl_hover_word_bounds: Option<(usize, usize, usize)>,
    /// Word currently under the mouse pointer (for hover tooltip).
    hover_word: Option<String>,
    /// Screen position of the mouse (updated every frame the mouse is over the editor).
    hover_pos: egui::Pos2,
    /// When the current `hover_word` was first detected.
    hover_start: Option<std::time::Instant>,
    /// Resolved signature string to display in the tooltip (empty string = looked up, nothing found).
    hover_signature: Option<String>,
    /// Root path of the open workspace, used to search for definitions across files.
    pub workspace_path: Option<std::path::PathBuf>,
    /// Monotonically increasing counter bumped on every edit; used to detect changes for LSP didChange.
    pub content_version: i32,
    /// Debounce state for full-document re-highlighting: the content_version we're
    /// waiting to tokenize, and when it last changed. Avoids re-tokenizing huge
    /// files on every keystroke (which lags the UI).
    pub hl_pending_version: i32,
    pub hl_pending_at: Option<std::time::Instant>,
    /// Set while a run of typed characters is being coalesced into a single undo
    /// step (see `insert_char`). Cleared by any non-text key, and implicitly broken
    /// by cursor movement or any other edit, so each typing burst is one undo unit.
    typing_burst: Option<TypingBurstState>,
    /// The kind of the last char typed in the current burst.
    typing_kind: Option<TypingKind>,
    /// Cached longest line length (chars) + the content_version it was computed for.
    /// Avoids an O(file) max-width scan every frame for the horizontal scrollbar.
    max_line_chars: usize,
    max_line_chars_version: i32,
    /// Set when an LSP hover request has been fired; cleared when the response arrives.
    pub hover_lsp_request_pending: bool,
    /// Cursor row when the LSP hover request was triggered.
    pub hover_row: u32,
    /// Cursor column when the LSP hover request was triggered.
    pub hover_col: u32,
    /// Fixed screen position where the tooltip is anchored (set once when hover fires).
    hover_tooltip_anchor: Option<egui::Pos2>,
    /// Diagnostics for the current file, updated by the app each frame from the LSP client.
    pub diagnostics: Vec<crate::lsp::client::Diagnostic>,
    /// Set by the keyboard handler when Ctrl+Space is pressed; consumed by the app.
    pub completion_request_pending: bool,
    /// Cursor row when the completion request was triggered.
    pub completion_trigger_row: usize,
    /// Cursor column when the completion request was triggered.
    pub completion_trigger_col: usize,
    /// Diagnostic hover tooltip message.
    pub diag_hover_msg: Option<String>,
    /// Severity of the hovered diagnostic.
    pub diag_hover_severity: crate::lsp::client::DiagSeverity,
    /// Git blame data for the current file.
    pub blame_data: Vec<crate::git::BlameEntry>,
    /// Path that blame_data was loaded for.
    pub blame_path: Option<std::path::PathBuf>,
    /// `content_version` of the text blame_data was computed for (-1: none).
    pub blame_version: i32,
    /// Whether to show git blame in the gutter.
    pub show_blame: bool,
    /// Text the language module shows at the end of lines, by line.
    inline_hints: std::collections::HashMap<usize, String>,
    /// Hints drawn inside lines, at a column (a translation in place of its
    /// key), by line, sorted by column. See [`Editor::line_inlays`].
    pub(super) inlays: std::collections::HashMap<usize, Vec<Inlay>>,
    /// Content version the hints were asked for, and when.
    inline_hints_asked: Option<(i32, std::time::Instant)>,
    /// Set when a signature help request should be sent.
    pub signature_help_request_pending: bool,
    /// The signature help text to display.
    pub signature_help_text: Option<String>,
    /// Cursor row when signature help was triggered.
    pub signature_help_row: u32,
    /// Cursor column when signature help was triggered.
    pub signature_help_col: u32,
    /// Rect of the hover popup last frame — used to keep popup open when mouse enters it.
    hover_popup_rect: Option<egui::Rect>,
    /// When the mouse left the hovered word / editor — used for the dismissal grace period.
    hover_leave_instant: Option<std::time::Instant>,
    // ── Indent detection ────────────────────────────────────────────────────
    /// Whether the open file uses spaces (true) or tabs (false) for indentation.
    pub detected_indent_spaces: bool,
    /// Detected indent unit size (e.g. 2 or 4).
    pub detected_indent_size: usize,
    // ── On-disk format ──────────────────────────────────────────────────────
    /// Line ending and BOM of the open file, re-applied on save (the buffer itself
    /// is always LF-only without a BOM).
    pub text_format: text_format::TextFormat,
    /// The file was not valid UTF-8 and was decoded lossily: saving it would
    /// replace the invalid bytes with U+FFFD.
    pub decoded_lossy: bool,
    // ── Find & Replace ───────────────────────────────────────────────────────
    pub show_replace: bool,
    pub replace_query: String,
    pub find_case_sensitive: bool,
    pub find_use_regex: bool,
    // ── Git diff gutter ────────────────────────────────────────────────────
    /// Per-line diff status: 0=unchanged, 1=added, 2=modified, 3=deleted(marker)
    pub line_diff: Vec<u8>,
    /// Path for which line_diff was computed.
    pub line_diff_path: Option<PathBuf>,
    // ── LSP formatting ─────────────────────────────────────────────────────
    pub format_request_pending: bool,
    // ── Word wrap ───────────────────────────────────────────────────────────
    /// Visual-row layout for soft wrap; inactive (0 cols) unless
    /// `config.editor.word_wrap` is on. Updated each frame from the view width.
    wrap: wrap::WrapLayout,
    // ── Bracket matching ────────────────────────────────────────────────────
    /// (open_row, open_col, close_row, close_col) of the matching bracket pair.
    bracket_match: Option<(usize, usize, usize, usize)>,
    /// Content version and cursor `bracket_match` was found for: a long line
    /// is not rescanned every frame.
    bracket_match_key: Option<(i32, usize, usize)>,
    /// A very large document (see [`LARGE_FILE_BYTES`]): folding and the
    /// minimap are off, and the app opens it without a language server or a
    /// git diff, so editing stays responsive.
    pub large_file: bool,
    /// Last content change seen and when: big documents rescan the whole file
    /// (folds, minimap) only once typing pauses.
    last_change_seen: (i32, std::time::Instant),
    /// Row (0-based) whose breakpoint was toggled by a click in the gutter this
    /// frame. Breakpoints belong to the debugger, so the app takes it from here.
    pub breakpoint_toggle_request: Option<usize>,
    // ── Code folding ────────────────────────────────────────────────────────
    /// Lines that are the *start* of folded regions.
    pub folded_lines: std::collections::HashSet<usize>,
    /// Cached (start, end) foldable region list.
    fold_regions: Vec<(usize, usize)>,
    /// content_version for which `fold_regions` was last computed (avoids an
    /// O(file) recompute every frame on files that have no foldable regions).
    fold_regions_version: i32,
    // ── Breadcrumbs ─────────────────────────────────────────────────────────
    /// Set true for one frame after an explicit Ctrl+S save, so the app can toast.
    pub just_saved: bool,
    /// Successful saves so far, however made: the app tells the language
    /// server (`didSave`) when it grows.
    pub save_count: u64,
    /// A language server completion just inserted that changes more of the
    /// file (its `use`): the app applies or resolves it.
    pub accepted_completion: Option<crate::lsp::client::CompletionItem>,
    /// Ctrl+S on an untitled buffer: the app asks where to save it.
    pub save_as_requested: bool,
    /// Why the last Ctrl+S failed, for the app to report.
    pub save_error: Option<String>,
    // ── Cursor blink ────────────────────────────────────────────────────────
    /// Epoch-ms of the last cursor movement / keypress, used to reset blink.
    cursor_blink_epoch: std::time::Instant,
    /// Caret position the blink last saw: a move restarts the blink visible.
    blink_cursor_pos: (usize, usize),
    // ── Word highlighting ───────────────────────────────────────────────
    /// Visible occurrences of the word under the caret or selected: (row,
    /// col_start, col_end).
    word_occurrences: Vec<(usize, usize, usize)>,
    /// Content version when word_occurrences was last computed.
    word_occurrences_version: i32,
    /// Visible lines (first, last) word_occurrences was computed for.
    word_occurrences_range: (usize, usize),
    /// Cached per-line shape data for the minimap (indent + length).
    minimap_lines: Vec<crate::ui::minimap::LineShape>,
    /// Content version when minimap_lines was last computed.
    minimap_lines_version: i32,
    /// The word that was highlighted (to avoid recomputing when cursor moves within same word).
    word_occurrences_word: String,
    /// Salt of this editor's widget ids: two editors shown side by side
    /// (the split view) never share one.
    ui_salt: u64,
}

impl Editor {
    /// The currently selected text, if any.
    pub fn selected_text_pub(&self) -> Option<String> {
        let ((sr, sc), (er, ec)) = self.cursor.selection_range()?;
        let start = self.buffer.char_index(sr, sc);
        let end = self.buffer.char_index(er, ec);
        Some(self.buffer.rope_slice(start, end))
    }

    /// The 1-based inclusive line range of the selection, if any.
    pub fn selection_line_range_pub(&self) -> Option<(usize, usize)> {
        let ((sr, _), (er, _)) = self.cursor.selection_range()?;
        Some((sr + 1, er + 1))
    }

    pub fn new() -> Self {
        static NEXT_SALT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Self {
            ui_salt: NEXT_SALT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            buffer: Buffer::new(),
            cursor: Cursor::new(),
            extra_cursors: vec![],
            highlighter: Highlighter::new(),
            autocomplete: Autocomplete::new(),
            scroll_offset: egui::Vec2::ZERO,
            current_path: None,
            is_modified: false,
            line_height: 20.0,
            char_width: 8.5,
            show_find: false,
            find_query: String::new(),
            find_matches: vec![],
            find_current: 0,
            find_focus_pending: false,
            show_goto_line: false,
            goto_line_input: String::new(),
            scroll_to_cursor: false,
            focus_requested: false,
            has_focus: false,
            other_had_focus: false,
            go_to_definition_request: None,
            go_to_location_request: None,
            ctrl_hover_word_bounds: None,
            hover_word: None,
            hover_pos: egui::Pos2::ZERO,
            hover_start: None,
            hover_signature: None,
            workspace_path: None,
            content_version: 0,
            hl_pending_version: -1,
            hl_pending_at: None,
            typing_burst: None,
            typing_kind: None,
            max_line_chars: 0,
            max_line_chars_version: -1,
            hover_lsp_request_pending: false,
            hover_row: 0,
            hover_col: 0,
            hover_tooltip_anchor: None,
            diagnostics: vec![],
            completion_request_pending: false,
            completion_trigger_row: 0,
            completion_trigger_col: 0,
            diag_hover_msg: None,
            diag_hover_severity: crate::lsp::client::DiagSeverity::Info,
            blame_data: vec![],
            blame_path: None,
            blame_version: -1,
            show_blame: false,
            inline_hints: std::collections::HashMap::new(),
            inlays: std::collections::HashMap::new(),
            inline_hints_asked: None,
            signature_help_request_pending: false,
            signature_help_text: None,
            signature_help_row: 0,
            signature_help_col: 0,
            hover_popup_rect: None,
            hover_leave_instant: None,
            detected_indent_spaces: true,
            detected_indent_size: 4,
            text_format: text_format::TextFormat::default(),
            decoded_lossy: false,
            show_replace: false,
            replace_query: String::new(),
            find_case_sensitive: false,
            find_use_regex: false,
            bracket_match: None,
            bracket_match_key: None,
            large_file: false,
            last_change_seen: (0, std::time::Instant::now() - SCAN_PAUSE),
            breakpoint_toggle_request: None,
            folded_lines: std::collections::HashSet::new(),
            fold_regions: Vec::new(),
            fold_regions_version: -1,
            just_saved: false,
            save_count: 0,
            accepted_completion: None,
            save_as_requested: false,
            save_error: None,
            line_diff: Vec::new(),
            line_diff_path: None,
            format_request_pending: false,
            wrap: wrap::WrapLayout::default(),
            cursor_blink_epoch: std::time::Instant::now(),
            blink_cursor_pos: (0, 0),
            word_occurrences: vec![],
            word_occurrences_version: -1,
            word_occurrences_range: (0, 0),
            minimap_lines: vec![],
            minimap_lines_version: -1,
            word_occurrences_word: String::new(),
        }
    }

    pub fn set_content(&mut self, content: String, path: Option<PathBuf>) {
        let lang = path.as_ref().and_then(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.to_string())
        });
        // Keep the buffer LF-only without a BOM; remember the on-disk format so
        // `save` can restore it. Callers that decode lossily set `decoded_lossy`
        // after this call.
        let (content, format) = text_format::normalize(content);
        self.text_format = format;
        self.decoded_lossy = false;
        self.buffer = Buffer::from_str(&content);
        self.large_file =
            content.len() > LARGE_FILE_BYTES || self.buffer.num_lines() > LARGE_FILE_LINES;
        self.cursor = Cursor::new();
        self.extra_cursors.clear();
        self.autocomplete = Autocomplete::new();
        self.current_path = path;
        self.is_modified = false;
        self.content_version = 0;
        self.last_change_seen = (0, std::time::Instant::now() - SCAN_PAUSE);
        self.bracket_match_key = None;
        self.hover_lsp_request_pending = false;
        self.hover_signature = None;
        self.hover_word = None;
        self.hover_start = None;
        self.diagnostics.clear();
        self.scroll_offset = egui::Vec2::ZERO;
        self.show_find = false;
        self.find_query.clear();
        self.find_matches.clear();
        self.diag_hover_msg = None;
        self.blame_data.clear();
        self.blame_path = None;
        self.blame_version = -1;
        self.inline_hints.clear();
        self.inlays.clear();
        self.inline_hints_asked = None;
        self.signature_help_text = None;
        self.signature_help_request_pending = false;
        self.folded_lines.clear();
        self.fold_regions.clear();
        self.fold_regions_version = -1;
        self.hover_tooltip_anchor = None;
        self.hover_popup_rect = None;
        self.word_occurrences.clear();
        self.word_occurrences_version = -1;
        // Invalidate the minimap cache too — content_version resets to 0 on every
        // load, so without this the new file can collide with the previous file's
        // cached version and the minimap shows a stale ("ghost") overview.
        self.minimap_lines.clear();
        self.minimap_lines_version = -1;
        self.typing_burst = None;
        self.max_line_chars_version = -1;
        // content_version restarts at 0, so the wrap layout key could collide.
        self.wrap.invalidate();
        // Detect indentation style from file content
        let (spaces, size) = detect_indent(&content);
        self.detected_indent_spaces = spaces;
        self.detected_indent_size = size;
        // Always invalidate the highlight cache — even when the language
        // hasn't changed, the tokens from the previous file must be discarded.
        self.highlighter.invalidate();
        if let Some(name) = lang {
            self.highlighter.set_language_from_filename(&name);
        }
    }

    /// Take the open document out of the editor, to keep a modified file in
    /// memory while another tab is shown (see [`Editor::unpark`]). The editor is
    /// left on an empty buffer for the caller to load the next file into.
    pub fn park(&mut self) -> ParkedDoc {
        // The emptied buffer must never be saved over the parked file.
        self.is_modified = false;
        ParkedDoc {
            buffer: std::mem::replace(&mut self.buffer, Buffer::new()),
            cursor: std::mem::replace(&mut self.cursor, Cursor::new()),
            extra_cursors: std::mem::take(&mut self.extra_cursors),
            text_format: self.text_format,
            decoded_lossy: self.decoded_lossy,
            scroll_offset: self.scroll_offset,
        }
    }

    /// Show a parked document again as `path`: its text, undo history, cursors
    /// and scroll come back as they were, still modified.
    pub fn unpark(&mut self, doc: ParkedDoc, path: PathBuf) {
        // Reset every per-file cache and pick the language, as for a fresh load.
        self.set_content(String::new(), Some(path));
        let (spaces, size) = detect_indent(&doc.buffer.to_string());
        self.detected_indent_spaces = spaces;
        self.detected_indent_size = size;
        self.buffer = doc.buffer;
        self.cursor = doc.cursor;
        self.extra_cursors = doc.extra_cursors;
        self.text_format = doc.text_format;
        self.decoded_lossy = doc.decoded_lossy;
        self.scroll_offset = doc.scroll_offset;
        self.is_modified = true;
    }

    /// Apply language-server text edits (start line/col, end line/col, new
    /// text), all expressed against the current text, as one undo step. Each
    /// range is replaced exactly, whatever lines it spans; ranges past the end
    /// of a line or of the document are clamped. The cursors follow the text
    /// they were in: a `use` added above moves them down a line.
    pub fn apply_text_edits(&mut self, mut edits: Vec<(u32, u32, u32, u32, String)>) {
        if edits.is_empty() {
            return;
        }
        // Bottom-to-top, so earlier ranges keep their positions.
        edits.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
        self.buffer.checkpoint();
        // Cursor char indices in the original text, then in the edited one.
        let original: Vec<usize> = std::iter::once(&self.cursor)
            .chain(&self.extra_cursors)
            .map(|c| self.clamped_char_index(c.row, c.col))
            .collect();
        let mut moved = original.clone();
        for (sl, sc, el, ec, new_text) in edits {
            let start = self.clamped_char_index(sl as usize, sc as usize);
            let end = self.clamped_char_index(el as usize, ec as usize).max(start);
            self.buffer.delete_range(start, end);
            // The buffer is LF-only (CRLF is re-applied on save).
            let text = new_text.replace("\r\n", "\n");
            let (row, col) = self.buffer.position_of(start);
            self.buffer.insert_str(row, col, &text);
            let len = text.chars().count();
            for (&at, new) in original.iter().zip(&mut moved) {
                if at >= end {
                    *new = *new + len - (end - start);
                } else if at > start {
                    // Inside the replaced text: as far into the new one.
                    *new = *new - (at - start) + (at - start).min(len);
                }
            }
        }
        let place = |c: &mut Cursor, buf: &Buffer, idx: usize| {
            let (row, col) = buf.position_of(idx.min(buf.rope_len()));
            c.clear_selection();
            c.set_position(row, col);
        };
        place(&mut self.cursor, &self.buffer, moved[0]);
        for (c, &idx) in self.extra_cursors.iter_mut().zip(&moved[1..]) {
            place(c, &self.buffer, idx);
        }
        self.dedup_cursors();
        self.is_modified = true;
        self.content_version = self.content_version.wrapping_add(1);
    }

    /// Char index of (row, col), clamped to the line's length and to the end
    /// of the document.
    fn clamped_char_index(&self, row: usize, col: usize) -> usize {
        if row >= self.buffer.num_lines() {
            return self.buffer.rope_len();
        }
        self.buffer
            .char_index(row, col.min(self.buffer.line_len(row)))
    }

    /// Longest line length (chars), cached and recomputed only when the content
    /// changes — used to size the horizontal scrollbar and clamp horizontal scroll.
    /// Avoids an allocating O(file) scan every frame.
    /// Row whose breakpoint a click at `local` (relative to the editor rect)
    /// toggles: the gutter left of the fold markers, on an existing line.
    fn gutter_breakpoint_row(
        &self,
        local: egui::Vec2,
        gutter_width: f32,
        blame_width: f32,
        line_height: f32,
        char_width: f32,
    ) -> Option<usize> {
        // The last FOLD_MARKER_W px of the gutter hold the fold markers.
        if local.x < blame_width || local.x >= gutter_width - FOLD_MARKER_W || local.y < 0.0 {
            return None;
        }
        if !self.wrap.active()
            && ((local.y + self.scroll_offset.y) / line_height) as usize >= self.buffer.num_lines()
        {
            return None;
        }
        Some(
            self.hit_test(local, gutter_width, line_height, char_width)
                .0,
        )
    }

    /// Fold the innermost `{}` `()` `[]` block around the cursor. The cursor,
    /// if it was in the hidden lines, moves to the end of the block's first line.
    fn fold_at_cursor(&mut self) {
        if self.large_file {
            return;
        }
        let (row, col) = self.cursor.position();
        let Some(block) = folding::enclosing_block(&self.buffer, row, col) else {
            return;
        };
        if self.fold_regions_version != self.content_version {
            self.fold_regions = compute_fold_regions(&self.buffer);
            self.fold_regions_version = self.content_version;
        }
        let start = block.open.0;
        let Some(&(_, end)) = self.fold_regions.iter().find(|(s, _)| *s == start) else {
            return;
        };
        self.folded_lines.insert(start);
        if row > start && row <= end {
            let len = self.buffer.line(start).chars().count();
            self.cursor.clear_selection();
            self.cursor.set_position(start, len);
        }
    }

    /// Unfold the folded block starting on the cursor's line, else the
    /// innermost folded block holding it.
    fn unfold_at_cursor(&mut self) {
        let row = self.cursor.row;
        if self.folded_lines.remove(&row) {
            return;
        }
        let inner = self
            .fold_regions
            .iter()
            .filter(|(s, e)| self.folded_lines.contains(s) && *s <= row && row <= *e + 1)
            .map(|&(s, _)| s)
            .max();
        if let Some(s) = inner {
            self.folded_lines.remove(&s);
        }
    }

    /// Whether derived data scanning the whole document (folds, minimap) may
    /// be rebuilt now: always for ordinary files; for big ones, once typing
    /// pauses, so each keystroke stays cheap.
    fn whole_file_scan_due(&mut self, ctx: &egui::Context) -> bool {
        if self.buffer.num_lines() <= BIG_DOCUMENT_LINES {
            return true;
        }
        if self.last_change_seen.0 != self.content_version {
            self.last_change_seen = (self.content_version, std::time::Instant::now());
        }
        let wait = SCAN_PAUSE.saturating_sub(self.last_change_seen.1.elapsed());
        if wait.is_zero() {
            true
        } else {
            ctx.request_repaint_after(wait);
            false
        }
    }

    fn cached_max_line_chars(&mut self) -> usize {
        if self.large_file
            && self.max_line_chars_version != -1
            && self.max_line_chars_version != self.content_version
        {
            // Measured once on load; then only the edited lines can grow it
            // (a full scan of a large file costs hundreds of ms per keystroke).
            for row in self.all_cursor_rows() {
                self.max_line_chars = self.max_line_chars.max(self.buffer.line_char_len_fast(row));
            }
            self.max_line_chars_version = self.content_version;
        }
        if self.max_line_chars_version != self.content_version {
            self.max_line_chars = (0..self.buffer.num_lines())
                .map(|i| self.buffer.line_char_len_fast(i))
                .max()
                .unwrap_or(0);
            self.max_line_chars_version = self.content_version;
        }
        self.max_line_chars
    }

    /// Write the buffer to its file. An untitled buffer has nowhere to go: that
    /// is an error, never a silent success (see `save_as_requested`).
    pub fn save(&mut self) -> anyhow::Result<()> {
        let Some(path) = &self.current_path else {
            anyhow::bail!("untitled file: choose where to save it");
        };
        let bytes = text_format::encode(&self.buffer.to_string(), self.text_format);
        std::fs::write(path, bytes)?;
        self.buffer.mark_saved();
        self.save_count += 1;
        self.is_modified = false;
        self.invalidate_line_diff();
        Ok(())
    }

    /// Give the (untitled) buffer a file, picking its language from the name.
    /// The text is kept; the caller then saves it.
    pub fn set_path(&mut self, path: PathBuf) {
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            self.highlighter.set_language_from_filename(name);
        }
        self.highlighter.invalidate();
        self.current_path = Some(path);
    }

    fn typing_burst_state(&self) -> TypingBurstState {
        (
            self.cursor.position(),
            self.cursor.has_selection(),
            self.extra_cursors.len(),
            self.content_version,
        )
    }

    /// What the end of line `line_idx` shows of its blame: only on the
    /// caret's line, and only once the blame matches the text (not while it is
    /// being computed after an edit, when its lines may have moved).
    fn inline_blame_text(&self, line_idx: usize, config: &crate::config::Config) -> Option<String> {
        if !config.editor.inline_blame
            || line_idx != self.cursor.position().0
            || self.blame_version != self.content_version
            || self.blame_path.is_none()
            || self.blame_path != self.current_path
        {
            return None;
        }
        let entry = self
            .blame_data
            .get(line_idx)
            .filter(|e| e.line == line_idx)?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        Some(entry.inline_text(now))
    }

    /// Duplicate current line(s) below.
    fn duplicate_line(&mut self) {
        self.buffer.checkpoint();
        let row = self.cursor.row;
        let line = self.buffer.line(row);
        self.buffer.insert_line(row + 1, &line);
        self.cursor.row += 1;
        self.is_modified = true;
        self.content_version = self.content_version.wrapping_add(1);
    }

    /// Ask the language module for its end-of-line hints when the content
    /// changed, and every 2 s otherwise: what they show (a translation file)
    /// changes without the buffer changing.
    fn refresh_inline_hints(
        &mut self,
        enabled: bool,
        plugin_manager: &crate::plugin::manager::PluginManager,
    ) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(2);
        let path = match &self.current_path {
            Some(path) if enabled && !self.large_file => path,
            _ => {
                self.inline_hints.clear();
                self.inlays.clear();
                self.inline_hints_asked = None;
                return;
            }
        };
        if matches!(self.inline_hints_asked,
            Some((version, at)) if version == self.content_version && at.elapsed() < EVERY)
        {
            return;
        }
        self.inline_hints_asked = Some((self.content_version, std::time::Instant::now()));
        let hints = plugin_manager
            .inline_hints(
                &self.highlighter.language,
                &path.to_string_lossy(),
                &self.buffer.to_string(),
            )
            .unwrap_or_default();
        self.inline_hints.clear();
        self.inlays.clear();
        for hint in hints {
            if let Some(col) = hint.col {
                let line = self.inlays.entry(hint.line).or_default();
                let at = line.partition_point(|i| i.col <= col);
                // What it hides ends where the previous one is drawn.
                let floor = at.checked_sub(1).map_or(0, |prev| line[prev].col);
                let inlay = Inlay {
                    col,
                    from: hint
                        .from
                        .filter(|&f| f <= col)
                        .map_or(col, |f| f.max(floor)),
                    text: hint.text,
                    target: hint
                        .target
                        .map(|t| (std::path::PathBuf::from(t.path), t.line)),
                };
                line.insert(at, inlay);
                continue;
            }
            self.inline_hints
                .entry(hint.line)
                .and_modify(|text| {
                    text.push_str("  ·  ");
                    text.push_str(&hint.text);
                })
                .or_insert(hint.text);
        }
    }

    /// The inlays drawn on `row`: none on a long line (drawn by its visible
    /// columns only); on a line being edited (a cursor or the selection on it)
    /// they hide nothing, so what they stand for can be read and changed.
    pub(super) fn line_inlays(&self, row: usize) -> Vec<Inlay> {
        let Some(inlays) = self.inlays.get(&row) else {
            return Vec::new();
        };
        if self.buffer.line(row).len() > LONG_LINE_BYTES {
            return Vec::new();
        }
        let selected = self
            .cursor
            .selection_range()
            .is_some_and(|((start, _), (end, _))| (start..=end).contains(&row));
        let editing = selected
            || self.cursor.position().0 == row
            || self.extra_cursors.iter().any(|c| c.position().0 == row);
        inlays
            .iter()
            .map(|inlay| Inlay {
                from: if editing { inlay.col } else { inlay.from },
                ..inlay.clone()
            })
            .collect()
    }

    /// Where Ctrl+click at `row`, `col` goes when it falls on an inlay or on
    /// what it stands for.
    pub fn inlay_target_at(&self, row: usize, col: usize) -> Option<(std::path::PathBuf, usize)> {
        self.inlays
            .get(&row)?
            .iter()
            .find(|i| (i.from..=i.col).contains(&col))?
            .target
            .clone()
    }

    // Render entry point: the parameter list is wide because it threads shared
    // services + the theme palette/spacing into one draw call.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        config: &crate::config::Config,
        plugin_manager: &crate::plugin::manager::PluginManager,
        lsp_hover: Option<String>,
        breakpoint_lines: &std::collections::HashSet<usize>,
        palette: crate::ui::theme::Palette,
        spacing: crate::ui::theme::Spacing,
    ) {
        ui.push_id(self.ui_salt, |ui| {
            self.show_scoped(
                ui,
                config,
                plugin_manager,
                lsp_hover,
                breakpoint_lines,
                palette,
                spacing,
            )
        });
    }

    /// [`Self::show`] inside this editor's own id scope.
    #[allow(clippy::too_many_arguments)]
    fn show_scoped(
        &mut self,
        ui: &mut egui::Ui,
        config: &crate::config::Config,
        plugin_manager: &crate::plugin::manager::PluginManager,
        lsp_hover: Option<String>,
        breakpoint_lines: &std::collections::HashSet<usize>,
        palette: crate::ui::theme::Palette,
        spacing: crate::ui::theme::Spacing,
    ) {
        // Find / Replace bar (floating overlay)
        if self.show_find {
            let ctx = ui.ctx().clone();
            let mut close_find = false;
            let mut do_find_next = false;
            let mut do_find_prev = false;
            let mut query_changed = false;
            let mut do_replace = false;
            let mut do_replace_all = false;

            egui::Window::new("Find")
                .collapsible(false)
                .resizable(false)
                .default_size(egui::vec2(430.0, 30.0))
                .show(&ctx, |ui| {
                    ui.horizontal(|ui| {
                        // Toggle replace row
                        let rep_icon = if self.show_replace { "▴" } else { "▾" };
                        if ui
                            .small_button(rep_icon)
                            .on_hover_text("Toggle replace")
                            .clicked()
                        {
                            self.show_replace = !self.show_replace;
                        }
                        if ui.button("✕").clicked() {
                            close_find = true;
                        }
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.find_query)
                                .hint_text("Find…")
                                .desired_width(160.0),
                        );
                        if std::mem::take(&mut self.find_focus_pending) {
                            resp.request_focus();
                            // Select the whole query so typing replaces it.
                            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                                let all = egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(self.find_query.chars().count()),
                                );
                                state.cursor.set_char_range(Some(all));
                                state.store(ui.ctx(), resp.id);
                            }
                        }
                        if resp.changed() {
                            query_changed = true;
                        }
                        // A single-line TextEdit gives up focus on Enter: step to the
                        // next/previous match and take focus back so Enter can repeat.
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            if ui.input(|i| i.modifiers.shift) {
                                do_find_prev = true;
                            } else {
                                do_find_next = true;
                            }
                            resp.request_focus();
                        }
                        // Case-sensitive toggle (Aa)
                        let cs_color = if self.find_case_sensitive {
                            palette.accent
                        } else {
                            egui::Color32::GRAY
                        };
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new("Aa").color(cs_color))
                                    .frame(false),
                            )
                            .on_hover_text("Case sensitive")
                            .clicked()
                        {
                            self.find_case_sensitive = !self.find_case_sensitive;
                            query_changed = true;
                        }
                        // Regex toggle (.*)
                        let re_color = if self.find_use_regex {
                            palette.accent
                        } else {
                            egui::Color32::GRAY
                        };
                        if ui
                            .add(
                                egui::Button::new(egui::RichText::new(".*").color(re_color))
                                    .frame(false),
                            )
                            .on_hover_text("Use regular expression")
                            .clicked()
                        {
                            self.find_use_regex = !self.find_use_regex;
                            query_changed = true;
                        }
                        if ui
                            .button("▲")
                            .on_hover_text("Previous match (Shift+Enter)")
                            .clicked()
                        {
                            do_find_prev = true;
                        }
                        if ui.button("▼").on_hover_text("Next match (Enter)").clicked() {
                            do_find_next = true;
                        }
                        let total = self.find_matches.len();
                        let label = if total > 0 {
                            format!("{}/{}", self.find_current + 1, total)
                        } else if !self.find_query.is_empty() {
                            "No results".to_string()
                        } else {
                            String::new()
                        };
                        ui.label(
                            egui::RichText::new(label)
                                .size(11.0)
                                .color(egui::Color32::GRAY),
                        );
                    });
                    if self.show_replace {
                        ui.horizontal(|ui| {
                            ui.add_space(28.0); // align with find field
                            ui.add(
                                egui::TextEdit::singleline(&mut self.replace_query)
                                    .hint_text("Replace…")
                                    .desired_width(160.0),
                            );
                            if ui.small_button("Replace").clicked() {
                                do_replace = true;
                            }
                            if ui.small_button("All").clicked() {
                                do_replace_all = true;
                            }
                        });
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close_find = true;
                    }
                });

            if close_find {
                self.show_find = false;
                self.show_replace = false;
                self.find_query.clear();
                self.find_matches.clear();
            }
            if query_changed {
                self.update_find_matches();
            }
            if do_find_next {
                self.find_next();
            }
            if do_find_prev {
                self.find_prev();
            }
            if do_replace {
                self.replace_current();
            }
            if do_replace_all {
                self.replace_all_matches();
            }
        }

        // Go to line dialog
        if self.show_goto_line {
            let ctx = ui.ctx().clone();
            let mut close_goto = false;
            let mut do_goto = false;

            egui::Window::new("Go to Line")
                .collapsible(false)
                .resizable(false)
                .default_size(egui::vec2(200.0, 30.0))
                .show(&ctx, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button("✕").clicked() {
                            close_goto = true;
                        }
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.goto_line_input)
                                .hint_text("Line number…")
                                .desired_width(120.0),
                        );
                        // Check for Enter (which makes the single-line edit drop focus)
                        // BEFORE re-requesting focus, or lost_focus() would never be true.
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            do_goto = true;
                            // Consume Enter so the editor (which regains focus this
                            // frame) doesn't also insert a newline at the target line.
                            ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            });
                        } else {
                            resp.request_focus();
                        }
                        if ui.button("Go").clicked() {
                            do_goto = true;
                        }
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close_goto = true;
                    }
                });

            if do_goto {
                if let Ok(n) = self.goto_line_input.trim().parse::<usize>() {
                    let row = n.saturating_sub(1);
                    let row = row.min(self.buffer.num_lines().saturating_sub(1));
                    self.cursor.set_position(row, 0);
                    self.extra_cursors.clear();
                    // Scroll to the line
                    let target_y = self.visual_pos(row, 0).0 as f32 * self.line_height;
                    self.scroll_offset.y = target_y;
                }
                close_goto = true;
            }
            if close_goto {
                self.show_goto_line = false;
                self.goto_line_input.clear();
            }
        }

        let bg_color = palette.bg;
        // Token colors readable on the editor background, once per frame.
        let syntax = highlight::SyntaxColors::on(bg_color);
        let fg_color = palette.text;
        let line_num_color = palette.text_muted;
        let line_num_color_active = palette.text;
        let (cur_row_for_gutter, _) = self.cursor.position();
        let find_highlight = egui::Color32::from_rgba_premultiplied(255, 200, 0, 35);
        let find_highlight_active = egui::Color32::from_rgba_premultiplied(255, 200, 0, 80);
        let blame_extra_width = if self.show_blame { 110.0f32 } else { 0.0f32 };
        let gutter_width = if config.editor.line_numbers {
            50.0
        } else {
            8.0
        } + blame_extra_width;

        let line_height = self.line_height;
        let font_id = egui::FontId::monospace(config.font.size);

        // The advance from one character to the next as egui lays text out
        // (rounded to pixels), averaged over a run: one "M" alone is wider by
        // a fraction of a pixel, and the step between two is rounded too
        // (`MM - M` is short by 0.02px under egui 0.38): mapping the pointer
        // with either drifted a column along a long line.
        let char_width = ui.fonts_mut(|f| {
            let mut width = |n: usize| {
                f.layout_no_wrap("M".repeat(n), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            };
            (width(101) - width(1)) / 100.0
        });
        self.char_width = char_width;

        let total_lines = self.buffer.num_lines();
        let total_height = total_lines as f32 * line_height + line_height;

        egui::Frame::new()
            .fill(bg_color)
            .inner_margin(egui::Margin::ZERO)
            .show(ui, |ui| {
                // Remove default spacing between elements inside the editor frame
                ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                let available = ui.available_size();
                let (rect, response) =
                    ui.allocate_exact_size(available, egui::Sense::click_and_drag());

                // Soft wrap: rows hold as many chars as fit between the gutter and
                // the vertical scrollbar / minimap overlay.
                let minimap_w = if config.editor.show_minimap && !self.large_file {
                    crate::ui::minimap::MINIMAP_WIDTH
                } else {
                    0.0
                };
                // Width of the text not hidden by the vertical scrollbar / minimap.
                let text_view_w = rect.width() - gutter_width - minimap_w - 12.0;
                let wrap_cols = if config.editor.word_wrap {
                    ((text_view_w / char_width) as usize).max(1)
                } else {
                    0
                };
                if wrap_cols > 0 {
                    self.wrap
                        .update(&self.buffer, wrap_cols, self.content_version);
                    self.scroll_offset.x = 0.0;
                } else if self.wrap.active() {
                    self.wrap.disable();
                }

                // Show text cursor when hovering over the editor area; switch to pointer when Ctrl is held.
                if response.hovered() {
                    if ui.input(|i| i.modifiers.command) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        // Compute the word bounds under the mouse for the underline.
                        if let Some(hover_pos) = ui.input(|i| i.pointer.hover_pos()) {
                            let local = hover_pos - rect.min;
                            let (row, col) =
                                self.hit_test(local, gutter_width, line_height, char_width);
                            let col = col.min(self.buffer.line_len(row));

                            let line_chars: Vec<char> = self.buffer.line(row).chars().collect();
                            let is_sym = |ch: char| ch.is_alphanumeric() || ch == '_';
                            if col < line_chars.len() && is_sym(line_chars[col]) {
                                let mut start = col;
                                while start > 0 && is_sym(line_chars[start - 1]) {
                                    start -= 1;
                                }
                                let mut end = col + 1;
                                while end < line_chars.len() && is_sym(line_chars[end]) {
                                    end += 1;
                                }
                                self.ctrl_hover_word_bounds = Some((row, start, end));
                            } else {
                                self.ctrl_hover_word_bounds = None;
                            }
                        }
                    } else {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                        self.ctrl_hover_word_bounds = None;
                    }
                } else {
                    self.ctrl_hover_word_bounds = None;
                }

                // Hover-word detection for signature tooltip (only when Ctrl is NOT held).
                if response.hovered() && !ui.input(|i| i.modifiers.command) {
                    if let Some(mouse_pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let local = mouse_pos - rect.min;
                        let (row, col) =
                            self.hit_test(local, gutter_width, line_height, char_width);
                        let col = col.min(self.buffer.line_len(row));

                        let word_now = get_word_at(&self.buffer, row, col);
                        let word_changed = word_now.as_deref() != self.hover_word.as_deref();
                        if word_changed {
                            if word_now.is_some() {
                                // Moved to a new word — immediately switch (cancel grace period).
                                self.hover_leave_instant = None;
                                self.hover_word = word_now;
                                self.hover_start = Some(std::time::Instant::now());
                                self.hover_signature = None;
                                self.hover_tooltip_anchor = None;
                                self.hover_lsp_request_pending = false;
                            } else {
                                // Moved to empty space — start grace period, keep popup visible.
                                if self.hover_leave_instant.is_none()
                                    && self.hover_signature.is_some()
                                {
                                    self.hover_leave_instant = Some(std::time::Instant::now());
                                } else if self.hover_signature.is_none() {
                                    self.hover_word = None;
                                    self.hover_start = None;
                                    self.hover_lsp_request_pending = false;
                                }
                            }
                        } else {
                            // Still on same word — cancel any pending dismissal.
                            self.hover_leave_instant = None;
                        }
                        self.hover_pos = mouse_pos;
                    }
                } else if !response.hovered() {
                    // Mouse left the editor — but keep tooltip if mouse is inside the popup.
                    let over_popup = ui.input(|i| {
                        i.pointer
                            .hover_pos()
                            .and_then(|p| self.hover_popup_rect.map(|r| r.contains(p)))
                            .unwrap_or(false)
                    });
                    if over_popup {
                        // Mouse is inside the popup — cancel grace period.
                        self.hover_leave_instant = None;
                    } else if self.hover_word.is_some() {
                        // Start grace period before clearing.
                        if self.hover_leave_instant.is_none() && self.hover_signature.is_some() {
                            self.hover_leave_instant = Some(std::time::Instant::now());
                        } else if self.hover_signature.is_none() {
                            self.hover_word = None;
                            self.hover_start = None;
                            self.hover_lsp_request_pending = false;
                            self.hover_popup_rect = None;
                        }
                    }
                }

                // Apply grace-period dismissal after 700 ms.
                const HOVER_DISMISS_MS: u128 = 700;
                if let Some(leave_t) = self.hover_leave_instant {
                    if leave_t.elapsed().as_millis() > HOVER_DISMISS_MS {
                        self.hover_word = None;
                        self.hover_start = None;
                        self.hover_signature = None;
                        self.hover_tooltip_anchor = None;
                        self.hover_lsp_request_pending = false;
                        self.hover_popup_rect = None;
                        self.hover_leave_instant = None;
                        // Request a repaint so the popup disappears promptly.
                        ui.ctx().request_repaint();
                    } else {
                        // Still in grace period — keep repainting.
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_millis(
                                HOVER_DISMISS_MS as u64 + 16,
                            ));
                    }
                }

                // Diagnostic hover detection: check if mouse is over a diagnostic span.
                if response.hovered() && !ui.input(|i| i.modifiers.command) {
                    if let Some(mouse_pos) = ui.input(|i| i.pointer.hover_pos()) {
                        let local = mouse_pos - rect.min;
                        let (row, col) =
                            self.hit_test(local, gutter_width, line_height, char_width);
                        let mut found_diag = false;
                        for diag in &self.diagnostics {
                            if diag.line as usize == row {
                                let start = diag.col as usize;
                                let end = if diag.end_col > diag.col {
                                    diag.end_col as usize
                                } else {
                                    start + 1
                                };
                                if col >= start && col <= end {
                                    self.diag_hover_msg = Some(diag.message.clone());
                                    self.diag_hover_severity = diag.severity.clone();
                                    found_diag = true;
                                    break;
                                }
                            }
                        }
                        if !found_diag {
                            self.diag_hover_msg = None;
                        }
                    }
                } else if !response.hovered() {
                    // The hover card shows the diagnostic: keep it while the
                    // pointer moves into the card (to its Go to Definition…).
                    let in_card = self.hover_popup_rect.is_some_and(|r| {
                        ui.input(|i| i.pointer.hover_pos())
                            .is_some_and(|p| r.contains(p))
                    });
                    if !in_card {
                        self.diag_hover_msg = None;
                    }
                }

                // If an LSP hover response has arrived, apply it (overrides regex result).
                if let Some(lsp_sig) = lsp_hover {
                    if !lsp_sig.is_empty() {
                        self.hover_signature = Some(lsp_sig);
                    }
                    self.hover_lsp_request_pending = false;
                }

                // Resolve signature once the hover timer has fired.
                if self.hover_signature.is_none() && !self.hover_lsp_request_pending {
                    if let (Some(word), Some(start)) = (self.hover_word.clone(), self.hover_start) {
                        if start.elapsed() > std::time::Duration::from_millis(500) {
                            // Mark pending so the app sends an LSP hover request.
                            // Use mouse hover position, not text cursor position.
                            self.hover_lsp_request_pending = true;
                            // One attempt per hover: when nothing answers, the
                            // flags above clear again and this would re-run every
                            // frame while the mouse rests on the word. Moving to
                            // another word re-arms the timer.
                            self.hover_start = None;
                            let local = self.hover_pos - rect.min;
                            let (h_row, h_col) =
                                self.hit_test(local, gutter_width, line_height, char_width);
                            self.hover_row = h_row as u32;
                            self.hover_col = h_col.min(self.buffer.line_len(h_row)) as u32;
                            // Anchor the tooltip below the hovered word — fixed for this hover session.
                            let (v_row, v_col) = self.visual_pos(h_row, self.hover_col as usize);
                            let anchor_x = rect.min.x + gutter_width + v_col as f32 * char_width
                                - self.scroll_offset.x;
                            let anchor_y = rect.min.y + (v_row + 1) as f32 * line_height
                                - self.scroll_offset.y
                                + 4.0;
                            self.hover_tooltip_anchor = Some(egui::pos2(anchor_x, anchor_y));
                            // Regex fallback: show something immediately while LSP
                            // responds. The open buffer only: searching the workspace
                            // reads files from disk, far too slow for the UI thread.
                            let lang = self.highlighter.language.clone();
                            let content = self.buffer.to_string();
                            let sig = plugin_manager
                                .hover_info(&lang, &word, &content)
                                .or_else(|| self.lookup_signature_in_buffer(&word))
                                .unwrap_or_default();
                            if !sig.is_empty() {
                                self.hover_signature = Some(sig);
                            }
                        }
                    }
                }

                // Manage keyboard focus. The editor is the primary keyboard target
                // unless a focus-grabbing modal (find bar, goto-line) is open.
                // The autocomplete popup is NOT excluded: it's a non-focusable hover
                // Area and the editor itself handles its arrow/Enter navigation, so
                // the editor must KEEP focus while it's open (otherwise arrow keys
                // can leak focus away and break completion navigation).
                // We only REQUEST focus when needed — never re-request when we
                // already have it, to avoid disrupting egui's key event delivery.
                // A free focus is only reclaimed once no other widget held it last
                // frame: when a text field gives focus up on Enter, that same Enter
                // is still in this frame's events and must not become a newline.
                // Pressing on the text always takes focus, even with the find bar
                // open: otherwise a selection made there could not be copied, as
                // Ctrl+C would still go to the find field.
                // Nothing is taken while a modal dialog is open over the editor:
                // the modal blocks clicks, not keys, so typing after a click on one
                // of its buttons would land in the file behind it.
                let has_focus = response.has_focus();
                let focused = ui.memory(|m| m.focused());
                let under_modal = !ui.memory(|m| m.is_above_modal_layer(ui.layer_id()));
                if !has_focus && (response.clicked() || response.drag_started()) {
                    ui.memory_mut(|m| m.request_focus(response.id));
                } else if !has_focus && !self.show_find && !self.show_goto_line && !under_modal {
                    let explicit = std::mem::take(&mut self.focus_requested);
                    let reclaim = focused.is_none() && !self.other_had_focus;
                    if response.clicked() || explicit || reclaim {
                        ui.memory_mut(|m| m.request_focus(response.id));
                    }
                }
                self.other_had_focus = focused.is_some_and(|id| id != response.id);

                // Capture Tab + arrow keys so egui's directional focus navigation
                // doesn't move focus out of the editor (into the file tree / terminal)
                // when the user presses an arrow key.
                self.has_focus = has_focus || response.has_focus();
                if has_focus || response.has_focus() {
                    ui.memory_mut(|m| {
                        m.set_focus_lock_filter(
                            response.id,
                            egui::EventFilter {
                                tab: true,
                                horizontal_arrows: true,
                                vertical_arrows: true,
                                escape: false,
                            },
                        );
                    });
                }

                // A key that moves the caret (End, arrows, typing…) brings it into view.
                let caret_before = self.cursor.position();
                if has_focus || response.has_focus() {
                    ui.input(|i| {
                        let mut text_typed = false;
                        let mut ac_confirm = false;
                        let mut ac_dismiss = false;
                        let mut ac_nav = false;

                        for event in &i.events {
                            match event {
                                // Don't insert text when Ctrl is held (shortcuts)
                                egui::Event::Text(text)
                                    if !i.modifiers.ctrl && !i.modifiers.command =>
                                {
                                    // insert_char checkpoints once per typing run, so
                                    // Ctrl+Z undoes the whole run (not per char).
                                    let auto_close = config.editor.auto_close_brackets;
                                    for ch in text.chars() {
                                        self.insert_char(ch, auto_close);
                                        // Signature help: trigger on '(' or ','
                                        if ch == '(' || ch == ',' {
                                            let (row, col) = self.cursor.position();
                                            self.signature_help_request_pending = true;
                                            self.signature_help_row = row as u32;
                                            self.signature_help_col = col as u32;
                                        }
                                        // Clear signature help on ')'
                                        if ch == ')' {
                                            self.signature_help_text = None;
                                        }
                                        // LSP completion: auto-trigger on '.' (member access)
                                        if ch == '.' {
                                            let (row, col) = self.cursor.position();
                                            self.completion_request_pending = true;
                                            self.completion_trigger_row = row;
                                            self.completion_trigger_col = col;
                                        }
                                    }
                                    text_typed = true;
                                }
                                egui::Event::Paste(text) => {
                                    // Each paste is a single undo step.
                                    let cursor_count = 1 + self.extra_cursors.len();
                                    let lines: Vec<&str> = text.lines().collect();
                                    if cursor_count > 1 && lines.len() == cursor_count {
                                        // One line per cursor, top to bottom.
                                        self.paste_lines_at_cursors(&lines);
                                    } else {
                                        self.paste_text_at_cursors(text);
                                    }
                                    // Typing after a paste starts a new undo step.
                                    self.typing_burst = None;
                                    text_typed = true;
                                }
                                egui::Event::Key {
                                    key,
                                    pressed: true,
                                    modifiers,
                                    ..
                                } => {
                                    // Any non-text key ends the current typing run, so
                                    // the next typed run becomes its own undo step. The
                                    // key press egui-winit sends with each typed char
                                    // must not: Ctrl+Z would take back one char only.
                                    if !types_text(*key, modifiers) {
                                        self.typing_burst = None;
                                    }
                                    match key {
                                        egui::Key::Enter
                                            if modifiers.command && modifiers.shift =>
                                        {
                                            self.buffer.checkpoint();
                                            let row = self.cursor.row;
                                            self.buffer.split_line(row, 0);
                                            self.cursor.col = 0;
                                            self.cursor.clear_selection();
                                            self.extra_cursors.clear();
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }
                                        egui::Key::Enter if modifiers.command => {
                                            self.buffer.checkpoint();
                                            let row = self.cursor.row;
                                            let line_len = self.buffer.line_len(row);
                                            self.buffer.split_line(row, line_len);
                                            self.cursor.row += 1;
                                            self.cursor.col = 0;
                                            self.cursor.clear_selection();
                                            self.extra_cursors.clear();
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }
                                        egui::Key::Enter => {
                                            if self.autocomplete.visible {
                                                ac_confirm = true;
                                                ac_nav = true;
                                            } else {
                                                self.insert_newline();
                                            }
                                        }
                                        // Ctrl+Backspace / Ctrl+Delete (Option on macOS) —
                                        // delete a whole word.
                                        egui::Key::Backspace if word_modifier(modifiers, MAC) => {
                                            self.delete_word(false);
                                            text_typed = true;
                                        }
                                        egui::Key::Delete if word_modifier(modifiers, MAC) => {
                                            self.delete_word(true);
                                            text_typed = true;
                                        }
                                        // delete_char_before/after push their own checkpoint.
                                        egui::Key::Backspace => {
                                            self.delete_char_before();
                                            text_typed = true;
                                        }
                                        egui::Key::Delete => {
                                            self.delete_char_after();
                                            text_typed = true;
                                        }

                                        egui::Key::ArrowUp
                                            if modifiers.command && modifiers.shift =>
                                        {
                                            let row = self.cursor.row;
                                            if row > 0 {
                                                self.buffer.checkpoint();
                                                let current = self.buffer.line(row);
                                                let above = self.buffer.line(row - 1);
                                                self.buffer.replace_line(row, &above);
                                                self.buffer.replace_line(row - 1, &current);
                                                self.cursor.row -= 1;
                                                self.is_modified = true;
                                                self.content_version =
                                                    self.content_version.wrapping_add(1);
                                            }
                                        }
                                        egui::Key::ArrowDown
                                            if modifiers.command && modifiers.shift =>
                                        {
                                            let row = self.cursor.row;
                                            if row + 1 < self.buffer.num_lines() {
                                                self.buffer.checkpoint();
                                                let current = self.buffer.line(row);
                                                let below = self.buffer.line(row + 1);
                                                self.buffer.replace_line(row, &below);
                                                self.buffer.replace_line(row + 1, &current);
                                                self.cursor.row += 1;
                                                self.is_modified = true;
                                                self.content_version =
                                                    self.content_version.wrapping_add(1);
                                            }
                                        }
                                        // Alt+Up — move current line up (VSCode: Alt+Up)
                                        egui::Key::ArrowUp
                                            if modifiers.alt
                                                && !modifiers.shift
                                                && !modifiers.command =>
                                        {
                                            let row = self.cursor.row;
                                            if row > 0 {
                                                self.buffer.checkpoint();
                                                let current = self.buffer.line(row);
                                                let above = self.buffer.line(row - 1);
                                                self.buffer.replace_line(row, &above);
                                                self.buffer.replace_line(row - 1, &current);
                                                self.cursor.row -= 1;
                                                self.is_modified = true;
                                                self.content_version =
                                                    self.content_version.wrapping_add(1);
                                            }
                                        }
                                        // Alt+Down — move current line down (VSCode: Alt+Down)
                                        egui::Key::ArrowDown
                                            if modifiers.alt
                                                && !modifiers.shift
                                                && !modifiers.command =>
                                        {
                                            let row = self.cursor.row;
                                            if row + 1 < self.buffer.num_lines() {
                                                self.buffer.checkpoint();
                                                let current = self.buffer.line(row);
                                                let below = self.buffer.line(row + 1);
                                                self.buffer.replace_line(row, &below);
                                                self.buffer.replace_line(row + 1, &current);
                                                self.cursor.row += 1;
                                                self.is_modified = true;
                                                self.content_version =
                                                    self.content_version.wrapping_add(1);
                                            }
                                        }
                                        // Shift+Alt+Up — duplicate line above (VSCode: Shift+Alt+Up)
                                        egui::Key::ArrowUp
                                            if modifiers.alt
                                                && modifiers.shift
                                                && !modifiers.command =>
                                        {
                                            let row = self.cursor.row;
                                            self.buffer.checkpoint();
                                            let line = self.buffer.line(row);
                                            self.buffer.insert_line(row, &line);
                                            // cursor stays on original (now row+1), but we want it on the duplicate above
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }
                                        // Shift+Alt+Down — duplicate line below (VSCode: Shift+Alt+Down)
                                        egui::Key::ArrowDown
                                            if modifiers.alt
                                                && modifiers.shift
                                                && !modifiers.command =>
                                        {
                                            self.duplicate_line();
                                        }
                                        // Ctrl+Alt+Up — add cursor above (VSCode: Ctrl+Alt+Up)
                                        egui::Key::ArrowUp
                                            if modifiers.alt && modifiers.command =>
                                        {
                                            let mut new_extras: Vec<Cursor> = vec![];
                                            let (pr, pc) = self.cursor.position();
                                            if pr > 0 {
                                                let mut c = Cursor::new();
                                                c.set_position(
                                                    pr - 1,
                                                    pc.min(self.buffer.line_len(pr - 1)),
                                                );
                                                new_extras.push(c);
                                            }
                                            for ec in &self.extra_cursors {
                                                let (er, ec_col) = ec.position();
                                                if er > 0 {
                                                    let mut c = Cursor::new();
                                                    c.set_position(
                                                        er - 1,
                                                        ec_col.min(self.buffer.line_len(er - 1)),
                                                    );
                                                    new_extras.push(c);
                                                }
                                            }
                                            self.extra_cursors.extend(new_extras);
                                            self.dedup_cursors();
                                        }
                                        // Ctrl+Alt+Down — add cursor below (VSCode: Ctrl+Alt+Down)
                                        egui::Key::ArrowDown
                                            if modifiers.alt && modifiers.command =>
                                        {
                                            let mut new_extras: Vec<Cursor> = vec![];
                                            let (pr, pc) = self.cursor.position();
                                            if pr + 1 < self.buffer.num_lines() {
                                                let mut c = Cursor::new();
                                                c.set_position(
                                                    pr + 1,
                                                    pc.min(self.buffer.line_len(pr + 1)),
                                                );
                                                new_extras.push(c);
                                            }
                                            for ec in &self.extra_cursors {
                                                let (er, ec_col) = ec.position();
                                                if er + 1 < self.buffer.num_lines() {
                                                    let mut c = Cursor::new();
                                                    c.set_position(
                                                        er + 1,
                                                        ec_col.min(self.buffer.line_len(er + 1)),
                                                    );
                                                    new_extras.push(c);
                                                }
                                            }
                                            self.extra_cursors.extend(new_extras);
                                            self.dedup_cursors();
                                        }

                                        // Autocomplete navigation
                                        egui::Key::ArrowUp if self.autocomplete.visible => {
                                            self.autocomplete.move_up();
                                            ac_nav = true;
                                        }
                                        egui::Key::ArrowDown if self.autocomplete.visible => {
                                            self.autocomplete.move_down();
                                            ac_nav = true;
                                        }

                                        // macOS: Cmd(+Shift)+Left/Right — line start/end.
                                        egui::Key::ArrowLeft | egui::Key::ArrowRight
                                            if line_edge_modifier(modifiers, MAC) =>
                                        {
                                            let to_end = *key == egui::Key::ArrowRight;
                                            let select = modifiers.shift;
                                            let buf = &self.buffer;
                                            let cursors = std::iter::once(&mut self.cursor)
                                                .chain(self.extra_cursors.iter_mut());
                                            for c in cursors {
                                                if select {
                                                    c.start_selection();
                                                } else {
                                                    c.clear_selection();
                                                }
                                                let col =
                                                    if to_end { buf.line_len(c.row) } else { 0 };
                                                c.set_position(c.row, col);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        // Ctrl(+Shift)+Left/Right (Option on macOS) — jump
                                        // (select) by word.
                                        egui::Key::ArrowLeft if word_modifier(modifiers, MAC) => {
                                            let select = modifiers.shift;
                                            self.cursor.move_word_left(&self.buffer, select);
                                            for ec in &mut self.extra_cursors {
                                                ec.move_word_left(&self.buffer, select);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::ArrowRight if word_modifier(modifiers, MAC) => {
                                            let select = modifiers.shift;
                                            self.cursor.move_word_right(&self.buffer, select);
                                            for ec in &mut self.extra_cursors {
                                                ec.move_word_right(&self.buffer, select);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::ArrowLeft if modifiers.shift => {
                                            self.cursor.move_left_select(&self.buffer);
                                            for ec in &mut self.extra_cursors {
                                                ec.move_left_select(&self.buffer);
                                            }
                                        }
                                        egui::Key::ArrowRight if modifiers.shift => {
                                            self.cursor.move_right_select(&self.buffer);
                                            for ec in &mut self.extra_cursors {
                                                ec.move_right_select(&self.buffer);
                                            }
                                        }
                                        egui::Key::ArrowUp if modifiers.shift => {
                                            if self.wrap.active() {
                                                // Soft wrap: move by visual row.
                                                let cols = self.wrap.cols;
                                                let b = &self.buffer;
                                                wrap::move_visual(
                                                    &mut self.cursor,
                                                    b,
                                                    cols,
                                                    false,
                                                    true,
                                                );
                                                for ec in &mut self.extra_cursors {
                                                    wrap::move_visual(ec, b, cols, false, true);
                                                }
                                            } else {
                                                self.cursor.move_up_select(&self.buffer);
                                                for ec in &mut self.extra_cursors {
                                                    ec.move_up_select(&self.buffer);
                                                }
                                            }
                                        }
                                        egui::Key::ArrowDown if modifiers.shift => {
                                            if self.wrap.active() {
                                                // Soft wrap: move by visual row.
                                                let cols = self.wrap.cols;
                                                let b = &self.buffer;
                                                wrap::move_visual(
                                                    &mut self.cursor,
                                                    b,
                                                    cols,
                                                    true,
                                                    true,
                                                );
                                                for ec in &mut self.extra_cursors {
                                                    wrap::move_visual(ec, b, cols, true, true);
                                                }
                                            } else {
                                                self.cursor.move_down_select(&self.buffer);
                                                for ec in &mut self.extra_cursors {
                                                    ec.move_down_select(&self.buffer);
                                                }
                                            }
                                        }

                                        egui::Key::ArrowLeft => {
                                            self.cursor.move_left(&self.buffer);
                                            for ec in &mut self.extra_cursors {
                                                ec.move_left(&self.buffer);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::ArrowRight => {
                                            self.cursor.move_right(&self.buffer);
                                            for ec in &mut self.extra_cursors {
                                                ec.move_right(&self.buffer);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::ArrowUp => {
                                            if self.wrap.active() {
                                                // Soft wrap: move by visual row.
                                                let cols = self.wrap.cols;
                                                let b = &self.buffer;
                                                wrap::move_visual(
                                                    &mut self.cursor,
                                                    b,
                                                    cols,
                                                    false,
                                                    false,
                                                );
                                                for ec in &mut self.extra_cursors {
                                                    wrap::move_visual(ec, b, cols, false, false);
                                                }
                                            } else {
                                                self.cursor.move_up(&self.buffer);
                                                for ec in &mut self.extra_cursors {
                                                    ec.move_up(&self.buffer);
                                                }
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::ArrowDown => {
                                            if self.wrap.active() {
                                                // Soft wrap: move by visual row.
                                                let cols = self.wrap.cols;
                                                let b = &self.buffer;
                                                wrap::move_visual(
                                                    &mut self.cursor,
                                                    b,
                                                    cols,
                                                    true,
                                                    false,
                                                );
                                                for ec in &mut self.extra_cursors {
                                                    wrap::move_visual(ec, b, cols, true, false);
                                                }
                                            } else {
                                                self.cursor.move_down(&self.buffer);
                                                for ec in &mut self.extra_cursors {
                                                    ec.move_down(&self.buffer);
                                                }
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }

                                        // PageUp / PageDown — move a page (Shift selects).
                                        egui::Key::PageUp | egui::Key::PageDown
                                            if !modifiers.command && !modifiers.alt =>
                                        {
                                            self.move_page(
                                                *key == egui::Key::PageDown,
                                                modifiers.shift,
                                                rect.height(),
                                            );
                                            ac_dismiss = true;
                                        }

                                        egui::Key::Home if modifiers.command && modifiers.shift => {
                                            self.cursor.start_selection();
                                            self.cursor.set_position(0, 0);
                                            self.scroll_offset = egui::Vec2::ZERO;
                                            for ec in &mut self.extra_cursors {
                                                ec.start_selection();
                                                ec.set_position(0, 0);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::End if modifiers.command && modifiers.shift => {
                                            self.cursor.start_selection();
                                            let last = self.buffer.num_lines().saturating_sub(1);
                                            self.cursor
                                                .set_position(last, self.buffer.line_len(last));
                                            for ec in &mut self.extra_cursors {
                                                ec.start_selection();
                                                ec.set_position(last, self.buffer.line_len(last));
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::Home if modifiers.command => {
                                            self.cursor.clear_selection();
                                            self.cursor.set_position(0, 0);
                                            self.scroll_offset = egui::Vec2::ZERO;
                                            for ec in &mut self.extra_cursors {
                                                ec.clear_selection();
                                                ec.set_position(0, 0);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::End if modifiers.command => {
                                            self.cursor.clear_selection();
                                            let last = self.buffer.num_lines().saturating_sub(1);
                                            self.cursor
                                                .set_position(last, self.buffer.line_len(last));
                                            for ec in &mut self.extra_cursors {
                                                ec.clear_selection();
                                                ec.set_position(last, self.buffer.line_len(last));
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::Home if modifiers.shift => {
                                            let (row, _) = self.cursor.position();
                                            self.cursor.start_selection();
                                            self.cursor.set_position(row, 0);
                                            for ec in &mut self.extra_cursors {
                                                let (er, _) = ec.position();
                                                ec.start_selection();
                                                ec.set_position(er, 0);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::End if modifiers.shift => {
                                            let (row, _) = self.cursor.position();
                                            self.cursor.start_selection();
                                            self.cursor
                                                .set_position(row, self.buffer.line_len(row));
                                            for ec in &mut self.extra_cursors {
                                                let (er, _) = ec.position();
                                                ec.start_selection();
                                                ec.set_position(er, self.buffer.line_len(er));
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::Home => {
                                            let (row, _) = self.cursor.position();
                                            self.cursor.clear_selection();
                                            self.cursor.set_position(row, 0);
                                            for ec in &mut self.extra_cursors {
                                                let (er, _) = ec.position();
                                                ec.clear_selection();
                                                ec.set_position(er, 0);
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::End => {
                                            let (row, _) = self.cursor.position();
                                            self.cursor.clear_selection();
                                            self.cursor
                                                .set_position(row, self.buffer.line_len(row));
                                            for ec in &mut self.extra_cursors {
                                                let (er, _) = ec.position();
                                                ec.clear_selection();
                                                ec.set_position(er, self.buffer.line_len(er));
                                            }
                                            self.dedup_cursors();
                                            ac_dismiss = true;
                                        }
                                        egui::Key::Tab => {
                                            // Shift+Tab, or Tab over a multi-line
                                            // selection, shifts whole lines.
                                            if modifiers.shift || self.has_multiline_selection() {
                                                self.indent_lines(modifiers.shift);
                                                ac_dismiss = true;
                                            } else if self.autocomplete.visible {
                                                ac_confirm = true;
                                                ac_nav = true;
                                            } else {
                                                if self.detected_indent_spaces {
                                                    for _ in 0..self.detected_indent_size {
                                                        self.insert_char(' ', false);
                                                    }
                                                } else {
                                                    self.insert_char('\t', false);
                                                }
                                                text_typed = true;
                                            }
                                        }

                                        // Save
                                        egui::Key::S if modifiers.command => {
                                            if self.current_path.is_none() {
                                                self.save_as_requested = true;
                                            } else {
                                                match self.save() {
                                                    Ok(()) => self.just_saved = true,
                                                    Err(e) => self.save_error = Some(e.to_string()),
                                                }
                                            }
                                        }

                                        // Undo
                                        egui::Key::Z if modifiers.command && !modifiers.shift => {
                                            self.buffer.undo();
                                            self.is_modified = !self.buffer.is_saved();
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }
                                        // Redo (Ctrl+Shift+Z or Ctrl+Y)
                                        egui::Key::Z if modifiers.command && modifiers.shift => {
                                            self.buffer.redo();
                                            self.is_modified = !self.buffer.is_saved();
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }
                                        egui::Key::Y if modifiers.command => {
                                            self.buffer.redo();
                                            self.is_modified = !self.buffer.is_saved();
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }

                                        // Select All
                                        egui::Key::A if modifiers.command => {
                                            let last_row =
                                                self.buffer.num_lines().saturating_sub(1);
                                            let last_col = self.buffer.line_len(last_row);
                                            self.cursor.sel_anchor = Some((0, 0));
                                            self.cursor.set_position(last_row, last_col);
                                            // Restore anchor (set_position clears desired_col but not anchor)
                                            self.cursor.sel_anchor = Some((0, 0));
                                        }

                                        // Ctrl+D — select word then find next occurrence (VSCode style)
                                        egui::Key::D if modifiers.command && !modifiers.shift => {
                                            if let Some(word) = self.current_word_full() {
                                                let word_len = word.chars().count();
                                                if !self.cursor.has_selection() {
                                                    // First press: select the word under cursor
                                                    let (row, col) = self.cursor.position();
                                                    let line = self.buffer.line(row);
                                                    let chars: Vec<char> = line.chars().collect();
                                                    let c = col.min(chars.len());
                                                    let mut start = c;
                                                    while start > 0
                                                        && (chars[start - 1].is_alphanumeric()
                                                            || chars[start - 1] == '_')
                                                    {
                                                        start -= 1;
                                                    }
                                                    self.cursor.set_position(row, start + word_len);
                                                    self.cursor.sel_anchor = Some((row, start));
                                                } else {
                                                    // Subsequent presses: keep main cursor at original
                                                    // occurrence, add extra cursor at next match.
                                                    // Search from the last extra cursor (or main if none).
                                                    let (search_row, search_col) =
                                                        if let Some(last) =
                                                            self.extra_cursors.last()
                                                        {
                                                            last.position()
                                                        } else {
                                                            self.cursor.position()
                                                        };
                                                    if let Some((match_row, match_col)) =
                                                        find_next_occurrence(
                                                            &self.buffer,
                                                            &word,
                                                            search_row,
                                                            search_col,
                                                        )
                                                    {
                                                        let mut extra = Cursor::new();
                                                        extra.row = match_row;
                                                        extra.col = match_col + word_len;
                                                        extra.desired_col = extra.col;
                                                        extra.sel_anchor =
                                                            Some((match_row, match_col));
                                                        self.extra_cursors.push(extra);
                                                        self.dedup_cursors();
                                                    }
                                                }
                                            }
                                        }

                                        // Ctrl+Shift+L — select ALL occurrences of current word/selection
                                        egui::Key::L if modifiers.command && modifiers.shift => {
                                            if let Some(word) = self.current_word_full() {
                                                let word_len = word.chars().count();
                                                self.extra_cursors.clear();
                                                // Select the word with the primary cursor first
                                                let (row, col) = self.cursor.position();
                                                let line = self.buffer.line(row);
                                                let chars: Vec<char> = line.chars().collect();
                                                let c = col.min(chars.len());
                                                let mut start = c;
                                                while start > 0
                                                    && (chars[start - 1].is_alphanumeric()
                                                        || chars[start - 1] == '_')
                                                {
                                                    start -= 1;
                                                }
                                                self.cursor.set_position(row, start + word_len);
                                                self.cursor.sel_anchor = Some((row, start));
                                                // Add extra cursors for every other occurrence
                                                let mut search_row = 0;
                                                let mut search_col = 0;
                                                while let Some((mr, mc)) = find_next_occurrence(
                                                    &self.buffer,
                                                    &word,
                                                    search_row,
                                                    search_col,
                                                ) {
                                                    // Stop once the search wraps around (the match
                                                    // lies before the search position).
                                                    if (mr, mc) < (search_row, search_col) {
                                                        break;
                                                    }
                                                    // Skip the primary cursor's occurrence
                                                    if !(mr == row && mc == start) {
                                                        let mut extra = Cursor::new();
                                                        extra.row = mr;
                                                        extra.col = mc + word_len;
                                                        extra.desired_col = extra.col;
                                                        extra.sel_anchor = Some((mr, mc));
                                                        self.extra_cursors.push(extra);
                                                    }
                                                    // Advance past this match
                                                    search_col = mc + word_len;
                                                    search_row = mr;
                                                    if search_col > self.buffer.line_len(search_row)
                                                    {
                                                        search_row += 1;
                                                        search_col = 0;
                                                        if search_row >= self.buffer.num_lines() {
                                                            break;
                                                        }
                                                    }
                                                }
                                                self.dedup_cursors();
                                            }
                                        }

                                        // Copy (Ctrl+C)
                                        egui::Key::C if modifiers.command => {
                                            // handled below via output_mut – skip here since we need ui
                                        }
                                        // Cut (Ctrl+X)
                                        egui::Key::X if modifiers.command => {
                                            // handled below
                                        }

                                        // Trigger LSP completions (Ctrl+Space)
                                        egui::Key::Space if modifiers.ctrl => {
                                            let (row, col) = self.cursor.position();
                                            self.completion_request_pending = true;
                                            self.completion_trigger_row = row;
                                            self.completion_trigger_col = col;
                                        }

                                        // F2 — rename symbol (handled by app)
                                        egui::Key::F2 => {
                                            // Signal to app; app handles the dialog
                                        }

                                        // Ctrl+Shift+F: workspace search, handled by the
                                        // app. Matched here so it doesn't fall through to
                                        // Ctrl+F (find bar).
                                        egui::Key::F if modifiers.command && modifiers.shift => {}

                                        // Format document (Shift+Alt+F → LSP), as in VSCode
                                        egui::Key::F if modifiers.shift && modifiers.alt => {
                                            self.format_request_pending = true;
                                        }

                                        // Find
                                        egui::Key::F if modifiers.command => {
                                            self.open_find(false);
                                        }

                                        // Find & Replace (Ctrl+H)
                                        egui::Key::H if modifiers.command => {
                                            self.open_find(true);
                                        }

                                        // Go to line (Ctrl+G)
                                        egui::Key::G if modifiers.command => {
                                            self.show_goto_line = true;
                                            self.goto_line_input.clear();
                                        }

                                        // Toggle line comment (Ctrl+/)
                                        egui::Key::Slash if modifiers.command => {
                                            self.buffer.checkpoint();
                                            let prefix = self.comment_prefix();
                                            let prefix_len = prefix.chars().count();
                                            let prefix_trim = prefix.trim_end();
                                            let rows = self.selected_line_rows();
                                            let all_commented = rows.iter().all(|&row| {
                                                let line = self.buffer.line(row);
                                                let leading = line
                                                    .chars()
                                                    .take_while(|c| c.is_whitespace())
                                                    .count();
                                                let byte_offset = line
                                                    .char_indices()
                                                    .nth(leading)
                                                    .map(|(i, _)| i)
                                                    .unwrap_or(line.len());
                                                line[byte_offset..].starts_with(prefix_trim)
                                            });
                                            for row in rows.iter().rev() {
                                                let line = self.buffer.line(*row);
                                                let leading = line
                                                    .chars()
                                                    .take_while(|c| c.is_whitespace())
                                                    .count();
                                                let byte_offset = line
                                                    .char_indices()
                                                    .nth(leading)
                                                    .map(|(i, _)| i)
                                                    .unwrap_or(line.len());
                                                if all_commented {
                                                    let n = if line[byte_offset..]
                                                        .starts_with(prefix)
                                                    {
                                                        prefix_len
                                                    } else {
                                                        prefix_trim.chars().count()
                                                    };
                                                    for _ in 0..n {
                                                        self.buffer.delete_char(*row, leading);
                                                    }
                                                } else {
                                                    let pfx_chars: Vec<char> =
                                                        prefix.chars().collect();
                                                    for (i, &ch) in pfx_chars.iter().enumerate() {
                                                        self.buffer.insert_char(*row, i, ch);
                                                    }
                                                }
                                            }
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }

                                        // Duplicate current line (Ctrl+Shift+D)
                                        egui::Key::D if modifiers.command && modifiers.shift => {
                                            self.duplicate_line();
                                        }

                                        // Delete current line(s) (Ctrl+Shift+K)
                                        egui::Key::K if modifiers.command && modifiers.shift => {
                                            self.buffer.checkpoint();
                                            let mut rows = self.all_cursor_rows();
                                            rows.sort_unstable();
                                            rows.dedup();
                                            for row in rows.iter().rev() {
                                                self.buffer.delete_line(*row);
                                            }
                                            let max_row = self.buffer.num_lines().saturating_sub(1);
                                            self.cursor.row = self.cursor.row.min(max_row);
                                            self.cursor.col = 0;
                                            self.extra_cursors.clear();
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }

                                        // Fold / unfold the bracket block around the
                                        // cursor (Ctrl+Shift+[ / Ctrl+Shift+]). With
                                        // Shift, some layouts report the curly bracket.
                                        egui::Key::OpenBracket | egui::Key::OpenCurlyBracket
                                            if modifiers.command && modifiers.shift =>
                                        {
                                            self.fold_at_cursor();
                                        }
                                        egui::Key::CloseBracket | egui::Key::CloseCurlyBracket
                                            if modifiers.command && modifiers.shift =>
                                        {
                                            self.unfold_at_cursor();
                                        }

                                        // Indent selected/current lines (Ctrl+])
                                        egui::Key::CloseBracket if modifiers.command => {
                                            self.buffer.checkpoint();
                                            let rows = self.selected_line_rows();
                                            for row in &rows {
                                                for i in 0..4 {
                                                    self.buffer.insert_char(*row, i, ' ');
                                                }
                                            }
                                            self.cursor.col = self.cursor.col.saturating_add(4);
                                            self.cursor.desired_col = self.cursor.col;
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }

                                        // Unindent selected/current lines (Ctrl+[)
                                        egui::Key::OpenBracket if modifiers.command => {
                                            self.buffer.checkpoint();
                                            let rows = self.selected_line_rows();
                                            for row in &rows {
                                                let line = self.buffer.line(*row);
                                                let spaces: usize = line
                                                    .chars()
                                                    .take(4)
                                                    .take_while(|&c| c == ' ')
                                                    .count();
                                                for _ in 0..spaces {
                                                    self.buffer.delete_char(*row, 0);
                                                }
                                                if *row == self.cursor.row {
                                                    self.cursor.col =
                                                        self.cursor.col.saturating_sub(spaces);
                                                    self.cursor.desired_col = self.cursor.col;
                                                }
                                            }
                                            self.is_modified = true;
                                            self.content_version =
                                                self.content_version.wrapping_add(1);
                                        }

                                        egui::Key::Escape => {
                                            if self.autocomplete.visible {
                                                ac_dismiss = true;
                                                ac_nav = true;
                                            } else {
                                                if self.show_find {
                                                    self.show_find = false;
                                                    self.find_query.clear();
                                                    self.find_matches.clear();
                                                }
                                                if self.show_goto_line {
                                                    self.show_goto_line = false;
                                                    self.goto_line_input.clear();
                                                }
                                                self.extra_cursors.clear();
                                                self.cursor.clear_selection();
                                            }
                                        }

                                        _ => {}
                                    }
                                }
                                _ => {}
                            }
                        }

                        // Apply autocomplete state changes.
                        if ac_confirm {
                            self.confirm_autocomplete();
                        } else if ac_dismiss {
                            self.autocomplete.visible = false;
                        } else if text_typed {
                            self.trigger_autocomplete_update();
                        }
                        // ac_nav without confirm/dismiss means navigation — keep visible.
                        let _ = ac_nav;

                        // Handle copy/cut here so we have access to the full event list
                        // (these need separate ui.output_mut calls)
                    });

                    // Copy / Cut (need ui for output_mut)
                    // egui-winit turns Ctrl+C / Ctrl+X (Cmd on macOS) into Event::Copy / Event::Cut
                    // and emits no Key event for them; the Key arms cover other backends.
                    let do_copy = ui.input(|i| {
                        i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Copy
                                    | egui::Event::Key {
                                        key: egui::Key::C,
                                        pressed: true,
                                        modifiers: egui::Modifiers { command: true, .. },
                                        ..
                                    }
                            )
                        })
                    });
                    let do_cut = ui.input(|i| {
                        i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Cut
                                    | egui::Event::Key {
                                        key: egui::Key::X,
                                        pressed: true,
                                        modifiers: egui::Modifiers { command: true, .. },
                                        ..
                                    }
                            )
                        })
                    });

                    if do_copy {
                        if !self.extra_cursors.is_empty() {
                            // One part per cursor, top to bottom (the order a
                            // multi-cursor paste distributes them in).
                            ui.ctx().copy_text(self.cursor_texts().join("\n"));
                        } else {
                            let text = self.selected_text().unwrap_or_else(|| {
                                let (row, _) = self.cursor.position();
                                self.buffer.line(row) + "\n"
                            });
                            ui.ctx().copy_text(text);
                        }
                    }
                    if do_cut {
                        if !self.extra_cursors.is_empty() {
                            if self.all_cursors_have_selection() {
                                ui.ctx().copy_text(self.cursor_texts().join("\n"));
                                self.cut_selections();
                            }
                        } else if let Some(text) = self.selected_text() {
                            ui.ctx().copy_text(text);
                            self.buffer.checkpoint();
                            self.delete_selection();
                        }
                    }
                }
                if self.cursor.position() != caret_before {
                    self.scroll_to_cursor = true;
                }

                // Keyboard edits above may have changed line lengths: refresh the
                // wrap layout before mapping pointer positions and painting.
                if wrap_cols > 0 {
                    self.wrap
                        .update(&self.buffer, wrap_cols, self.content_version);
                }
                let total_height = if self.wrap.active() {
                    self.wrap.total_rows() as f32 * line_height + line_height
                } else {
                    total_height
                };

                let mut double_click_handled = false;

                if response.double_clicked() {
                    self.extra_cursors.clear();
                    if let Some(pos) = response.interact_pointer_pos() {
                        let (row, col) = {
                            let local = pos - rect.min;
                            let (r, c) =
                                self.hit_test(local, gutter_width, line_height, char_width);
                            (r, c.min(self.buffer.line_len(r)))
                        };
                        let line_chars: Vec<char> = self.buffer.line(row).chars().collect();
                        let c = col.min(line_chars.len());
                        let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
                        if c < line_chars.len() && is_word(line_chars[c]) {
                            let mut start = c;
                            while start > 0 && is_word(line_chars[start - 1]) {
                                start -= 1;
                            }
                            let mut end = c;
                            while end < line_chars.len() && is_word(line_chars[end]) {
                                end += 1;
                            }
                            self.cursor.sel_anchor = Some((row, start));
                            self.cursor.set_position(row, end);
                        }
                    }
                    double_click_handled = true;
                }

                // Triple-click selects the whole line (incl. trailing newline when
                // there's a line below), like most editors.
                if response.triple_clicked() {
                    self.extra_cursors.clear();
                    if let Some(pos) = response.interact_pointer_pos() {
                        let local = pos - rect.min;
                        let (r, _) = self.hit_test(local, gutter_width, line_height, char_width);
                        self.cursor.sel_anchor = Some((r, 0));
                        if r + 1 < self.buffer.num_lines() {
                            self.cursor.set_position(r + 1, 0);
                        } else {
                            self.cursor.set_position(r, self.buffer.line_len(r));
                        }
                    }
                    double_click_handled = true;
                }

                if response.drag_started() && !double_click_handled {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let (row, col) = {
                            let local = pos - rect.min;
                            let (r, c) =
                                self.hit_test(local, gutter_width, line_height, char_width);
                            (r, c.min(self.buffer.line_len(r)))
                        };
                        if ui.input(|i| i.modifiers.command) {
                            let mut extra = Cursor::new();
                            extra.set_position(row, col);
                            self.extra_cursors.push(extra);
                        } else if ui.input(|i| i.modifiers.shift) {
                            if self.cursor.sel_anchor.is_none() {
                                self.cursor.sel_anchor = Some(self.cursor.position());
                            }
                            self.cursor.set_position(row, col);
                        } else {
                            self.extra_cursors.clear();
                            self.cursor.clear_selection();
                            self.cursor.set_position(row, col);
                            self.cursor.sel_anchor = Some((row, col));
                        }
                        self.autocomplete.visible = false;
                    }
                }

                if response.dragged() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let (row, col) = {
                            let local = pos - rect.min;
                            let (r, c) =
                                self.hit_test(local, gutter_width, line_height, char_width);
                            (r, c.min(self.buffer.line_len(r)))
                        };
                        self.cursor.set_position(row, col);
                        if self.cursor.sel_anchor.is_none() {
                            self.cursor.sel_anchor = Some((row, col));
                        }
                        // Auto-scroll when dragging near edges
                        let margin = line_height * 2.0;
                        let local_y = pos.y - rect.min.y;
                        if local_y < margin {
                            self.scroll_offset.y = (self.scroll_offset.y - line_height).max(0.0);
                        } else if local_y > rect.height() - margin {
                            self.scroll_offset.y = (self.scroll_offset.y + line_height)
                                .min((total_height - rect.height()).max(0.0));
                        }
                    }
                }

                if response.drag_stopped() && !double_click_handled {
                    if let Some(anchor) = self.cursor.sel_anchor {
                        if anchor == self.cursor.position() {
                            self.cursor.clear_selection();
                        }
                    }
                }

                if response.clicked() && !response.dragged() && !double_click_handled {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let (row, col) = {
                            let local = pos - rect.min;
                            let (r, c) =
                                self.hit_test(local, gutter_width, line_height, char_width);
                            (r, c.min(self.buffer.line_len(r)))
                        };
                        if ui.input(|i| i.modifiers.command) {
                            // Ctrl+click: navigate to definition of the word under the pointer.
                            // Move cursor to the clicked position first so LSP uses the right location.
                            // On a translation (or its key): its place in the catalogue.
                            if let Some(target) = self.inlay_target_at(row, col) {
                                self.go_to_location_request = Some(target);
                            } else if let Some(word) = get_word_at(&self.buffer, row, col) {
                                self.cursor.set_position(row, col);
                                self.go_to_definition_request = Some(word);
                            }
                        } else if ui.input(|i| i.modifiers.shift) {
                            if self.cursor.sel_anchor.is_none() {
                                self.cursor.sel_anchor = Some(self.cursor.position());
                            }
                            self.cursor.set_position(row, col);
                        } else {
                            self.extra_cursors.clear();
                            self.cursor.clear_selection();
                            self.cursor.set_position(row, col);
                        }
                        self.autocomplete.visible = false;
                    }
                }

                if response.hovered() {
                    // Horizontal scroll bound = longest line width minus the viewport.
                    let max_x = if self.wrap.active() {
                        0.0
                    } else {
                        let content_w = self.cached_max_line_chars() as f32 * char_width
                            + gutter_width
                            + 40.0
                            + minimap_w;
                        (content_w - rect.width()).max(0.0)
                    };
                    ui.input(|i| {
                        let mut dx = i.smooth_scroll_delta.x;
                        let mut dy = i.smooth_scroll_delta.y;
                        // Shift+wheel scrolls horizontally — on Windows the wheel
                        // delta arrives on the Y axis even with Shift held, so remap.
                        if i.modifiers.shift && dx == 0.0 {
                            dx = dy;
                            dy = 0.0;
                        }
                        self.scroll_offset.y -= dy;
                        self.scroll_offset.y = self
                            .scroll_offset
                            .y
                            .max(0.0)
                            .min((total_height - rect.height()).max(0.0));
                        self.scroll_offset.x = (self.scroll_offset.x - dx).clamp(0.0, max_x);
                    });
                }

                // ── Right-click context menu ──────────────────────────────────
                response.context_menu(|ui| {
                    let has_sel = self.cursor.has_selection();

                    if ui.add_enabled(has_sel, egui::Button::new("Cut")).clicked() {
                        if let Some(text) = self.selected_text() {
                            ui.ctx().copy_text(text);
                            self.buffer.checkpoint();
                            self.delete_selection();
                            self.is_modified = true;
                            self.content_version += 1;
                        }
                        ui.close();
                    }

                    let copy_label = if has_sel { "Copy" } else { "Copy Line" };
                    if ui.button(copy_label).clicked() {
                        let text = self.selected_text().unwrap_or_else(|| {
                            let (row, _) = self.cursor.position();
                            self.buffer.line(row) + "\n"
                        });
                        ui.ctx().copy_text(text);
                        ui.close();
                    }

                    ui.separator();

                    if ui.button("Select All").clicked() {
                        let last_row = self.buffer.num_lines().saturating_sub(1);
                        let last_col = self.buffer.line_len(last_row);
                        self.cursor.sel_anchor = Some((0, 0));
                        self.cursor.set_position(last_row, last_col);
                        self.cursor.sel_anchor = Some((0, 0));
                        ui.close();
                    }

                    ui.separator();

                    if ui
                        .button(crate::keybinds::platform_label(
                            "Go to Definition    Ctrl+Click",
                        ))
                        .clicked()
                    {
                        let (row, col) = self.cursor.position();
                        if let Some(word) = get_word_at(&self.buffer, row, col) {
                            self.go_to_definition_request = Some(word);
                        }
                        ui.close();
                    }

                    if ui
                        .button(crate::keybinds::platform_label("Find    Ctrl+F"))
                        .clicked()
                    {
                        self.open_find(false);
                        ui.close();
                    }
                });

                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 0.0, bg_color);

                // Scroll viewport to make the cursor visible when requested.
                if self.scroll_to_cursor {
                    let (cur_row, cur_col) = self.cursor.position();
                    let target_y = self.visual_pos(cur_row, cur_col).0 as f32 * line_height;
                    if target_y < self.scroll_offset.y {
                        self.scroll_offset.y = target_y;
                    } else if target_y + line_height > self.scroll_offset.y + rect.height() {
                        self.scroll_offset.y = (target_y + line_height - rect.height()).max(0.0);
                    }
                    // Horizontally too (wrapped text never overflows), keeping a
                    // couple of columns of context around the caret.
                    if !self.wrap.active() {
                        let line = self.buffer.line(cur_row);
                        let caret_x = prefix_width(ui, &line, cur_col, &font_id, char_width)
                            + inlay_shift(&self.line_inlays(cur_row), cur_col, false, char_width);
                        let margin = 2.0 * char_width;
                        if caret_x - margin < self.scroll_offset.x {
                            self.scroll_offset.x = (caret_x - margin).max(0.0);
                        } else if caret_x + margin > self.scroll_offset.x + text_view_w {
                            self.scroll_offset.x = caret_x + margin - text_view_w;
                        }
                    }
                    self.scroll_to_cursor = false;
                }

                // With wrap, scroll_offset.y counts visual rows: first_visible is the
                // logical line owning the top row (visible_count, in rows, then
                // over-estimates the visible lines, which is harmless).
                let first_visible = if self.wrap.active() {
                    self.wrap
                        .line_at_row((self.scroll_offset.y / line_height) as usize)
                        .0
                } else {
                    (self.scroll_offset.y / line_height) as usize
                };
                let visible_count = (rect.height() / line_height) as usize + 2;

                // Bracket match: recomputed when the cursor or the content moves.
                {
                    let (cur_row, cur_col) = self.cursor.position();
                    let key = Some((self.content_version, cur_row, cur_col));
                    if self.bracket_match_key != key {
                        self.bracket_match = find_matching_bracket(&self.buffer, cur_row, cur_col);
                        self.bracket_match_key = key;
                    }
                }
                let whole_file_scan = self.whole_file_scan_due(&response.ctx);

                // Rebuild the highlight cache when content changes.
                //
                // Very large files (> VIEWPORT_THRESHOLD lines): tokenizing the whole
                // document each edit/frame lags badly, so only tokenize the visible
                // window (± MARGIN lines) and re-tokenize when scrolling out of it.
                // Smaller files tokenize the whole document (accurate), debounced so
                // typing in a moderately large file stays smooth.
                let total_lines_hl = self.buffer.num_lines();
                let tokenizer = (self.cached_max_line_chars() <= MAX_TOKENIZED_LINE_CHARS)
                    .then_some(plugin_manager);
                if total_lines_hl > VIEWPORT_THRESHOLD {
                    let vis_start = first_visible;
                    let vis_end = (first_visible + visible_count).min(total_lines_hl);
                    if self
                        .highlighter
                        .viewport_stale(self.content_version, vis_start, vis_end)
                    {
                        const MARGIN: usize = 100;
                        let start = vis_start.saturating_sub(MARGIN);
                        let end = (vis_end + MARGIN).min(total_lines_hl);
                        let window: String = (start..end)
                            .map(|r| self.buffer.line(r))
                            .collect::<Vec<_>>()
                            .join("\n");
                        self.highlighter.highlight_viewport(
                            &window,
                            start,
                            total_lines_hl,
                            self.content_version,
                            (start, end),
                            tokenizer,
                        );
                    }
                } else if self.highlighter.needs_update(self.content_version) {
                    // Debounce full re-tokenization for moderately large files.
                    let ready = if total_lines_hl > 2000 {
                        if self.hl_pending_version != self.content_version {
                            self.hl_pending_version = self.content_version;
                            self.hl_pending_at = Some(std::time::Instant::now());
                        }
                        let elapsed_ok = self
                            .hl_pending_at
                            .map(|t| t.elapsed() >= std::time::Duration::from_millis(150))
                            .unwrap_or(true);
                        if !elapsed_ok {
                            response
                                .ctx
                                .request_repaint_after(std::time::Duration::from_millis(150));
                        }
                        elapsed_ok
                    } else {
                        true
                    };
                    if ready {
                        let source = self.buffer.to_string();
                        self.highlighter.highlight_document(
                            &source,
                            self.content_version,
                            tokenizer,
                        );
                    }
                }
                self.refresh_inline_hints(config.editor.inline_hints, plugin_manager);

                // Fold regions: recompute only when the content changed — NOT every
                // frame. (The old `is_empty()` check recomputed on every frame for
                // files with no foldable regions, an O(file) per-frame cost.)
                if self.fold_regions_version != self.content_version
                    && whole_file_scan
                    && !self.large_file
                {
                    self.fold_regions = compute_fold_regions(&self.buffer);
                    self.fold_regions_version = self.content_version;
                }

                // Build fold map: start_line → end_line for O(1) lookup
                let fold_map: std::collections::HashMap<usize, usize> = self
                    .folded_lines
                    .iter()
                    .filter_map(|&start| {
                        self.fold_regions
                            .iter()
                            .find(|(s, _)| *s == start)
                            .map(|&(s, e)| (s, e))
                    })
                    .collect();

                // Click in the gutter left of the fold markers: toggle a breakpoint.
                let gutter_bp_row = |ed: &Self, pos: egui::Pos2| {
                    ed.gutter_breakpoint_row(
                        pos - rect.min,
                        gutter_width,
                        blame_extra_width,
                        line_height,
                        char_width,
                    )
                };
                if response.clicked() {
                    if let Some(row) = response
                        .interact_pointer_pos()
                        .and_then(|pos| gutter_bp_row(self, pos))
                    {
                        self.breakpoint_toggle_request = Some(row);
                    }
                }
                let bp_hover_row = response
                    .hover_pos()
                    .and_then(|pos| gutter_bp_row(self, pos));
                if bp_hover_row.is_some() {
                    response.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                // A foldable row's marker is a button: show it as one.
                if let Some(pos) = response.hover_pos() {
                    let local = pos - rect.min;
                    if local.x < gutter_width && local.x >= gutter_width - FOLD_MARKER_W {
                        let row = if self.wrap.active() {
                            self.hit_test(local, gutter_width, line_height, char_width)
                                .0
                        } else {
                            ((local.y + self.scroll_offset.y) / line_height) as usize
                        };
                        if self.fold_regions.iter().any(|(s, _)| *s == row) {
                            response.ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                    }
                }

                // Handle gutter click to toggle fold
                if response.clicked() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let local = pos - rect.min;
                        if local.x < gutter_width && local.x >= gutter_width - FOLD_MARKER_W {
                            let row = if self.wrap.active() {
                                self.hit_test(local, gutter_width, line_height, char_width)
                                    .0
                            } else {
                                ((local.y + self.scroll_offset.y) / line_height) as usize
                            };
                            if self.folded_lines.contains(&row) {
                                self.folded_lines.remove(&row);
                            } else if self.fold_regions.iter().any(|(s, _)| *s == row) {
                                self.folded_lines.insert(row);
                            }
                        }
                    }
                }

                // Determine selection range for highlight
                let sel_range = self.cursor.selection_range();

                // Update word occurrence highlights
                let last_visible = first_visible + visible_count;
                self.update_word_occurrences(first_visible, last_visible);

                // Compute the active indent block (for guide highlighting)
                let active_block = {
                    let (cr, _) = self.cursor.position();
                    active_indent_block(
                        self.buffer.num_lines(),
                        cr,
                        self.detected_indent_size.max(1),
                        self.detected_indent_spaces,
                        |i| self.buffer.line(i),
                    )
                };

                // The carets of this frame: the primary one blinks (if enabled),
                // the extra ones don't.
                let (caret, extra_caret) = self.caret_strokes(ui, fg_color, &config.editor);

                // Iterate visible lines, skipping folded content
                let mut line_idx = first_visible;
                while line_idx < total_lines
                    && line_idx < first_visible + visible_count + fold_map.len()
                {
                    let y = if self.wrap.active() {
                        rect.min.y + self.wrap.line_top(line_idx) as f32 * line_height
                            - self.scroll_offset.y
                    } else {
                        rect.min.y + line_idx as f32 * line_height - self.scroll_offset.y
                    };
                    // Stop drawing if off-screen bottom
                    if y > rect.max.y + line_height {
                        break;
                    }

                    // Code folding: draw placeholder and skip folded lines
                    if let Some(&fold_end) = fold_map.get(&line_idx) {
                        let line = self.buffer.line(line_idx);
                        let x_start = rect.min.x + gutter_width;
                        // Draw fold marker in gutter
                        painter.text(
                            egui::pos2(
                                rect.min.x + fold_marker_x(gutter_width),
                                y + line_height * 0.5,
                            ),
                            egui::Align2::CENTER_CENTER,
                            "›",
                            font_id.clone(),
                            egui::Color32::from_rgb(100, 160, 255),
                        );
                        // Draw the first (header) line normally, then "⋯" placeholder
                        let preview: String = line.chars().take(60).collect();
                        let folded_count = fold_end - line_idx;
                        let tokens = self.highlighter.tokens_for_line(
                            line_idx,
                            &preview,
                            Some(plugin_manager),
                        );
                        let mut job = egui::text::LayoutJob::default();
                        for tok in &tokens {
                            job.append(
                                &tok.text,
                                0.0,
                                egui::TextFormat {
                                    font_id: font_id.clone(),
                                    color: syntax.get(tok.kind),
                                    ..Default::default()
                                },
                            );
                        }
                        job.append(
                            &format!("  ⋯  ({} lines)", folded_count),
                            0.0,
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color: egui::Color32::from_gray(100),
                                ..Default::default()
                            },
                        );
                        painter.add(egui::epaint::TextShape::new(
                            egui::pos2(x_start - self.scroll_offset.x, y),
                            ui.fonts_mut(|f| f.layout_job(job)),
                            egui::Color32::WHITE,
                        ));
                        if config.editor.line_numbers {
                            painter.text(
                                egui::pos2(
                                    rect.min.x + blame_extra_width + 50.0 - 8.0,
                                    y + line_height * 0.5,
                                ),
                                egui::Align2::RIGHT_CENTER,
                                (line_idx + 1).to_string(),
                                font_id.clone(),
                                if line_idx == cur_row_for_gutter {
                                    line_num_color_active
                                } else {
                                    line_num_color
                                },
                            );
                        }
                        line_idx = fold_end + 1;
                        continue;
                    }

                    // Current-line highlight (suppressed while a selection is active, to avoid noise).
                    let (hl_row, _) = self.cursor.position();
                    let selection_active = sel_range.is_some()
                        || self
                            .extra_cursors
                            .iter()
                            .any(|c| c.selection_range().is_some());
                    if config.editor.highlight_current_line
                        && line_idx == hl_row
                        && !selection_active
                    {
                        let rows = if self.wrap.active() {
                            self.wrap.rows(line_idx)
                        } else {
                            1
                        };
                        painter.rect_filled(
                            egui::Rect::from_min_max(
                                egui::pos2(rect.min.x, y),
                                egui::pos2(rect.max.x, y + rows as f32 * line_height),
                            ),
                            0.0,
                            palette.line_highlight,
                        );
                    }

                    if config.editor.line_numbers {
                        painter.text(
                            egui::pos2(
                                rect.min.x + blame_extra_width + 50.0 - 8.0,
                                y + line_height * 0.5,
                            ),
                            egui::Align2::RIGHT_CENTER,
                            (line_idx + 1).to_string(),
                            font_id.clone(),
                            if line_idx == cur_row_for_gutter {
                                line_num_color_active
                            } else {
                                line_num_color
                            },
                        );
                    }

                    // Git diff bar in gutter (left edge of line number area)
                    if config.editor.line_numbers && !self.line_diff.is_empty() {
                        let diff_status = self
                            .line_diff
                            .get(line_idx)
                            .copied()
                            .unwrap_or(DIFF_UNCHANGED);
                        let bar_color = match diff_status {
                            DIFF_ADDED => Some(palette.git_added),
                            DIFF_MODIFIED => Some(palette.git_modified),
                            _ => None,
                        };
                        let bar_x = rect.min.x + blame_extra_width;
                        if let Some(color) = bar_color {
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    egui::pos2(bar_x, y + 1.0),
                                    egui::vec2(3.0, line_height - 2.0),
                                ),
                                0.0,
                                color,
                            );
                        } else if diff_status == diff::DIFF_DELETED_ABOVE {
                            // Lines removed just above: a small wedge on the line's top edge.
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    egui::pos2(bar_x, y - 3.0),
                                    egui::pos2(bar_x + 5.0, y),
                                    egui::pos2(bar_x, y + 3.0),
                                ],
                                palette.git_removed,
                                egui::Stroke::NONE,
                            ));
                        }
                    }

                    // Git blame in gutter
                    if self.show_blame && self.blame_path == self.current_path {
                        if let Some(entry) = self.blame_data.get(line_idx) {
                            // By characters: a byte slice panics inside "Gérôme".
                            let blame_text = if entry.committed {
                                let author: String = entry.author.chars().take(8).collect();
                                format!("{} {author}", entry.commit_short)
                            } else {
                                "uncommitted".to_string()
                            };
                            painter.text(
                                egui::pos2(rect.min.x + 2.0, y + line_height * 0.5),
                                egui::Align2::LEFT_CENTER,
                                blame_text,
                                egui::FontId::monospace(config.font.size * 0.8),
                                egui::Color32::from_gray(100),
                            );
                        }
                    }

                    // Breakpoint dot in gutter (red circle, left side)
                    let bp_center =
                        egui::pos2(rect.min.x + blame_extra_width + 5.0, y + line_height * 0.5);
                    if breakpoint_lines.contains(&line_idx) {
                        painter.circle_filled(bp_center, 5.0, egui::Color32::from_rgb(220, 50, 50));
                    } else if bp_hover_row == Some(line_idx) {
                        // Preview of the breakpoint a click would add.
                        painter.circle_filled(
                            bp_center,
                            5.0,
                            egui::Color32::from_rgba_unmultiplied(220, 50, 50, 90),
                        );
                    }

                    // Lightbulb icon in gutter when cursor line has diagnostics (Code Actions)
                    let (cur_row, _) = self.cursor.position();
                    if line_idx == cur_row {
                        let has_diag = self.diagnostics.iter().any(|d| d.line as usize == line_idx);
                        if has_diag && config.editor.line_numbers {
                            // Pick the most severe diagnostic on the line (Error > Warning > Info/Hint).
                            let sev_color = self
                                .diagnostics
                                .iter()
                                .filter(|d| d.line as usize == line_idx)
                                .min_by_key(|d| match d.severity {
                                    crate::lsp::client::DiagSeverity::Error => 0,
                                    crate::lsp::client::DiagSeverity::Warning => 1,
                                    crate::lsp::client::DiagSeverity::Info => 2,
                                    _ => 3,
                                })
                                .map(|d| match d.severity {
                                    crate::lsp::client::DiagSeverity::Error => palette.error,
                                    crate::lsp::client::DiagSeverity::Warning => palette.warning,
                                    _ => palette.info,
                                })
                                .unwrap_or(palette.warning);
                            painter.text(
                                egui::pos2(
                                    rect.min.x + blame_extra_width + 2.0,
                                    y + line_height * 0.5,
                                ),
                                egui::Align2::LEFT_CENTER,
                                "💡",
                                egui::FontId::proportional(11.0),
                                sev_color,
                            );
                        }
                    }

                    let line = self.buffer.line(line_idx);
                    // Inlays of this line, and a column's x with them.
                    let inlays = self.line_inlays(line_idx);
                    let col_x = |col: usize, at_char: bool| {
                        prefix_width(ui, &line, col, &font_id, char_width)
                            + inlay_shift(&inlays, col, at_char, char_width)
                    };
                    let x_start = rect.min.x + gutter_width;
                    // Where column 0 is painted: the text scrolls horizontally, the
                    // gutter doesn't. What is drawn over the text uses this origin and
                    // `text_painter`, clipped to the text area.
                    let text_origin = x_start - self.scroll_offset.x;
                    let text_painter = painter.with_clip_rect(egui::Rect::from_min_max(
                        egui::pos2(x_start, rect.min.y),
                        rect.max,
                    ));

                    if self.wrap.active() {
                        let wp = wrap::WrapPaint {
                            painter: &painter,
                            plugin_manager,
                            font_id: font_id.clone(),
                            line_height,
                            char_width,
                            rect,
                            x_start,
                            fg_color,
                            caret,
                            extra_caret,
                            find_highlight,
                            find_highlight_active,
                            palette,
                            syntax,
                            sel_range,
                            active_block,
                            inline_blame: self.inline_blame_text(line_idx, config),
                        };
                        self.paint_wrapped_line(ui, &wp, line_idx, &line, y);
                        if self.fold_regions.iter().any(|(s, _)| *s == line_idx) {
                            painter.text(
                                egui::pos2(
                                    rect.min.x + fold_marker_x(gutter_width),
                                    y + line_height * 0.5,
                                ),
                                egui::Align2::CENTER_CENTER,
                                "⌄",
                                egui::FontId::monospace(10.0),
                                egui::Color32::from_gray(100),
                            );
                        }
                        line_idx += 1;
                        continue;
                    }

                    // Find bar match highlight — precise character-level boxes, from the
                    // char columns stored by `update_find_matches`.
                    // Matches are sorted by row, so this line's are one contiguous slice.
                    let first = self.find_matches.partition_point(|m| m.row < line_idx);
                    let line_matches = self.find_matches[first..]
                        .iter()
                        .take_while(|m| m.row == line_idx);
                    for (i, m) in line_matches.enumerate() {
                        let color = if first + i == self.find_current {
                            find_highlight_active
                        } else {
                            find_highlight
                        };
                        let pre_w = col_x(m.start, true);
                        let span_w = col_x(m.end, false) - pre_w;
                        let hx = x_start + pre_w - self.scroll_offset.x;
                        if hx < rect.max.x && hx + span_w > x_start {
                            painter.rect_filled(
                                egui::Rect::from_min_size(
                                    egui::pos2(hx, y + 1.0),
                                    egui::vec2(span_w.max(4.0), line_height - 2.0),
                                ),
                                2.0,
                                color,
                            );
                        }
                    }

                    // Word occurrence highlighting
                    for &(occ_row, occ_start, occ_end) in &self.word_occurrences {
                        if occ_row == line_idx {
                            let occ_sx = x_start + col_x(occ_start, true);
                            let occ_ex = x_start + col_x(occ_end, false);
                            if occ_ex > occ_sx {
                                paint_occurrence(
                                    &painter,
                                    egui::Rect::from_min_max(
                                        egui::pos2(occ_sx - self.scroll_offset.x, y),
                                        egui::pos2(occ_ex - self.scroll_offset.x, y + line_height),
                                    ),
                                    &palette,
                                );
                            }
                        }
                    }

                    // Selection highlight (per-line)
                    if let Some(((sr, sc), (er, ec))) = sel_range {
                        if line_idx >= sr && line_idx <= er {
                            let sel_start_col = if line_idx == sr { sc } else { 0 };
                            let sel_end_col = if line_idx == er {
                                ec
                            } else {
                                self.buffer.line_len(line_idx)
                            };
                            // Measure pixel positions using font layout for accuracy
                            let sx = text_origin + col_x(sel_start_col, true);
                            let ex = text_origin + col_x(sel_end_col, false);
                            if ex > sx {
                                text_painter.rect_filled(
                                    egui::Rect::from_min_max(
                                        egui::pos2(sx, y),
                                        egui::pos2(ex, y + line_height),
                                    ),
                                    0.0,
                                    palette.selection,
                                );
                            }
                        }
                    }

                    // Selection highlight for extra cursors (Ctrl+D multi-selection)
                    for extra_cur in &self.extra_cursors {
                        if let Some(((esr, esc), (eer, eec))) = extra_cur.selection_range() {
                            if line_idx >= esr && line_idx <= eer {
                                let sel_start_col = if line_idx == esr { esc } else { 0 };
                                let sel_end_col = if line_idx == eer {
                                    eec
                                } else {
                                    self.buffer.line_len(line_idx)
                                };
                                let sx = text_origin + col_x(sel_start_col, true);
                                let ex = text_origin + col_x(sel_end_col, false);
                                if ex > sx {
                                    text_painter.rect_filled(
                                        egui::Rect::from_min_max(
                                            egui::pos2(sx, y),
                                            egui::pos2(ex, y + line_height),
                                        ),
                                        0.0,
                                        palette.selection,
                                    );
                                }
                            }
                        }
                    }

                    // Carets: where they go now, painted after the text so no
                    // glyph covers them.
                    let (cur_row, cur_col) = self.cursor.position();
                    let mut carets: Vec<(f32, egui::Stroke)> = Vec::new();
                    if line_idx == cur_row {
                        // Cursor: measure actual pixel offset of char col in the line
                        let cx = text_origin + col_x(cur_col, false);
                        carets.extend(caret.map(|s| (cx, s)));
                        // Update autocomplete popup anchor for this frame.
                        self.autocomplete.cursor_screen_pos = egui::pos2(cx, y + line_height);
                    }
                    for extra_cur in &self.extra_cursors {
                        let (ecr, ecc) = extra_cur.position();
                        if line_idx == ecr {
                            carets.push((text_origin + col_x(ecc, false), extra_caret));
                        }
                    }

                    // Indent guides
                    {
                        let unit = indent_unit_chars(
                            self.detected_indent_spaces,
                            self.detected_indent_size,
                        );
                        let guides = indent_levels(&line, self.detected_indent_spaces, unit);
                        for g in 1..=guides {
                            // At the start of indent level `g`, measured like the text
                            // itself: under the first glyph of the enclosing line.
                            let gx = text_origin + col_x((g - 1) * unit, true) + 0.5;
                            // clamp to visible text area
                            if gx < x_start || gx > rect.max.x {
                                continue;
                            }
                            let guide_color = match active_block {
                                Some((lvl, s, e)) if g == lvl && line_idx >= s && line_idx <= e => {
                                    palette.accent_muted
                                }
                                _ => egui::Color32::from_rgba_unmultiplied(130, 130, 145, 50),
                            };
                            painter.line_segment(
                                [egui::pos2(gx, y), egui::pos2(gx, y + line_height)],
                                egui::Stroke::new(1.0_f32, guide_color),
                            );
                        }
                    }

                    // Bracket match highlight
                    if let Some((or, oc, cr, cc)) = self.bracket_match {
                        for (br, bc) in [(or, oc), (cr, cc)] {
                            if line_idx == br {
                                let bx = x_start + col_x(bc, true) - self.scroll_offset.x;
                                paint_bracket_match(
                                    &painter,
                                    egui::Rect::from_min_size(
                                        egui::pos2(bx, y),
                                        egui::vec2(char_width, line_height),
                                    ),
                                );
                            }
                        }
                    }

                    // Syntax-highlighted text
                    let tokens =
                        self.highlighter
                            .tokens_for_line(line_idx, &line, Some(plugin_manager));
                    // A long line: only its visible columns (and a margin).
                    let visible_cols = if line.len() > LONG_LINE_BYTES {
                        let first =
                            ((self.scroll_offset.x / char_width) as usize).saturating_sub(16);
                        Some(first..first + (rect.width() / char_width) as usize + 32)
                    } else {
                        None
                    };
                    let mut job = egui::text::LayoutJob::default();
                    let mut col = 0;
                    if !inlays.is_empty() {
                        append_with_inlays(
                            &mut job, &tokens, &inlays, &font_id, char_width, &palette, &syntax,
                        );
                    }
                    for tok in tokens.iter().filter(|_| inlays.is_empty()) {
                        let text: std::borrow::Cow<str> = match &visible_cols {
                            None => tok.text.as_str().into(),
                            Some(cols) => {
                                let len = tok.text.chars().count();
                                let (start, end) = (col, col + len);
                                col = end;
                                if end <= cols.start || start >= cols.end {
                                    continue;
                                }
                                tok.text
                                    .chars()
                                    .skip(cols.start.saturating_sub(start))
                                    .take(cols.end.min(end) - cols.start.max(start))
                                    .collect::<String>()
                                    .into()
                            }
                        };
                        job.append(
                            &text,
                            0.0,
                            egui::TextFormat {
                                font_id: font_id.clone(),
                                color: syntax.get(tok.kind),
                                ..Default::default()
                            },
                        );
                    }
                    let long_line = visible_cols.is_some();
                    let text_x = visible_cols.map_or(0.0, |c| c.start as f32 * char_width);
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    let text_width = galley.size().x;
                    // Clip to the content area (right of the gutter) so horizontally
                    // scrolled text doesn't draw over the line-number gutter.
                    let text_clip = egui::Rect::from_min_max(
                        egui::pos2(x_start, rect.min.y),
                        egui::pos2(rect.max.x, rect.max.y),
                    );
                    painter.with_clip_rect(text_clip).galley(
                        egui::pos2(
                            x_start - self.scroll_offset.x + text_x,
                            y + line_height * 0.15,
                        ),
                        galley,
                        fg_color,
                    );
                    for (cx, stroke) in carets {
                        paint_caret(
                            &text_painter,
                            egui::pos2(cx, y),
                            line_height,
                            stroke,
                            bg_color,
                        );
                    }

                    // Inline hint (a translation…), after the line's text. Not on a
                    // long line, drawn by its visible columns only.
                    let mut text_end = x_start - self.scroll_offset.x + text_width;
                    if let (Some(hint), false) = (self.inline_hints.get(&line_idx), long_line) {
                        text_end = painter
                            .with_clip_rect(text_clip)
                            .text(
                                egui::pos2(
                                    x_start - self.scroll_offset.x + text_width + 2.0 * char_width,
                                    y + line_height * 0.5,
                                ),
                                egui::Align2::LEFT_CENTER,
                                hint,
                                font_id.clone(),
                                egui::Color32::from_gray(120),
                            )
                            .max
                            .x;
                    }
                    // Blame of the caret's line, after it.
                    if !long_line {
                        if let Some(blame) = self.inline_blame_text(line_idx, config) {
                            paint_inline_blame(
                                &painter.with_clip_rect(text_clip),
                                egui::pos2(text_end, y + line_height * 0.5),
                                &blame,
                                &font_id,
                                char_width,
                                palette.text_muted,
                            );
                        }
                    }

                    // Ctrl+hover underline (VSCode-style go-to-definition hint)
                    if let Some((hover_row, hover_start, hover_end)) = self.ctrl_hover_word_bounds {
                        if line_idx == hover_row {
                            let line = self.buffer.line(line_idx);
                            let underline_x_start = text_origin
                                + inlay_shift(&inlays, hover_start, true, char_width)
                                + ui.fonts_mut(|f| {
                                    let text: String = line.chars().take(hover_start).collect();
                                    f.layout_no_wrap(text, font_id.clone(), egui::Color32::WHITE)
                                        .size()
                                        .x
                                });
                            let underline_x_end = text_origin
                                + inlay_shift(&inlays, hover_end, false, char_width)
                                + ui.fonts_mut(|f| {
                                    let text: String = line.chars().take(hover_end).collect();
                                    f.layout_no_wrap(text, font_id.clone(), egui::Color32::WHITE)
                                        .size()
                                        .x
                                });
                            let underline_y = y + line_height - 2.0;
                            text_painter.line_segment(
                                [
                                    egui::pos2(underline_x_start, underline_y),
                                    egui::pos2(underline_x_end, underline_y),
                                ],
                                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(100, 160, 255)),
                            );
                        }
                    }

                    // Diagnostic squiggly underlines
                    for diag in &self.diagnostics {
                        if diag.line as usize == line_idx {
                            let underline_y = y + line_height - 2.0;
                            let x_diag_start = text_origin
                                + diag.col as f32 * char_width
                                + inlay_shift(&inlays, diag.col as usize, true, char_width);
                            let diag_width = if diag.end_col > diag.col {
                                (diag.end_col - diag.col) as f32 * char_width
                                    + inlay_shift(&inlays, diag.end_col as usize, false, char_width)
                                    - inlay_shift(&inlays, diag.col as usize, true, char_width)
                            } else {
                                100.0
                            };
                            let x_diag_end = (x_diag_start + diag_width).min(rect.right());
                            let color = match diag.severity {
                                crate::lsp::client::DiagSeverity::Error => palette.error,
                                crate::lsp::client::DiagSeverity::Warning => palette.warning,
                                _ => palette.info,
                            };
                            let amp = 1.5_f32;
                            let period = 4.0_f32;
                            let mut x = x_diag_start;
                            while x < x_diag_end {
                                let x1 = x;
                                let y1 =
                                    underline_y + amp * ((x / period * std::f32::consts::PI).sin());
                                let x2 = (x + period / 2.0).min(x_diag_end);
                                let y2 = underline_y - amp;
                                text_painter.line_segment(
                                    [egui::pos2(x1, y1), egui::pos2(x2, y2)],
                                    egui::Stroke::new(1.0_f32, color),
                                );
                                x = x2;
                            }
                        }
                    }

                    // Fold marker in gutter for foldable (non-folded) lines
                    if self.fold_regions.iter().any(|(s, _)| *s == line_idx) {
                        painter.text(
                            egui::pos2(
                                rect.min.x + fold_marker_x(gutter_width),
                                y + line_height * 0.5,
                            ),
                            egui::Align2::CENTER_CENTER,
                            "⌄",
                            egui::FontId::monospace(10.0),
                            egui::Color32::from_gray(100),
                        );
                    }

                    line_idx += 1;
                } // end while

                // ── Horizontal scrollbar ─────────────────────────────────────────
                {
                    let scrollbar_h = 8.0_f32;
                    let max_line_chars = self.cached_max_line_chars();
                    let content_w =
                        max_line_chars as f32 * char_width + gutter_width + 40.0 + minimap_w;
                    let view_w = rect.width();
                    // Wrapped text never overflows horizontally.
                    if content_w > view_w && !self.wrap.active() {
                        let track_x = rect.min.x + gutter_width;
                        let track_w = view_w - gutter_width;
                        let track_y = rect.max.y - scrollbar_h;
                        // Thumb proportional size and position
                        let thumb_ratio = (view_w / content_w).min(1.0);
                        let thumb_w = (track_w * thumb_ratio).max(20.0);
                        let scroll_ratio = self.scroll_offset.x / (content_w - view_w);
                        let thumb_x = track_x + scroll_ratio * (track_w - thumb_w);
                        // Track background
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(track_x, track_y),
                                egui::vec2(track_w, scrollbar_h),
                            ),
                            0.0,
                            egui::Color32::from_rgba_premultiplied(0, 0, 0, 60),
                        );
                        // Thumb
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(thumb_x, track_y + 1.0),
                                egui::vec2(thumb_w, scrollbar_h - 2.0),
                            ),
                            3.0,
                            egui::Color32::from_rgba_premultiplied(150, 150, 150, 120),
                        );
                        // Drag scrollbar thumb
                        let thumb_rect = egui::Rect::from_min_size(
                            egui::pos2(thumb_x, track_y),
                            egui::vec2(thumb_w, scrollbar_h),
                        );
                        let sb_resp = ui.interact(
                            thumb_rect,
                            response.id.with("hscroll"),
                            egui::Sense::drag(),
                        );
                        if sb_resp.dragged() {
                            let delta = sb_resp.drag_delta().x;
                            let scroll_range = content_w - view_w;
                            self.scroll_offset.x = (self.scroll_offset.x
                                + delta * scroll_range / (track_w - thumb_w))
                                .clamp(0.0, scroll_range);
                        }
                    } else {
                        // Content fits: reset horizontal scroll
                        self.scroll_offset.x = 0.0;
                    }
                }

                // ── Vertical scrollbar ────────────────────────────────────────
                {
                    let scrollbar_w = 8.0_f32;
                    let num_lines = if self.wrap.active() {
                        self.wrap.total_rows() as f32
                    } else {
                        self.buffer.num_lines() as f32
                    };
                    let content_h = num_lines * line_height;
                    let view_h = rect.height();

                    if content_h > view_h {
                        let track_x = rect.max.x - scrollbar_w;
                        let track_h = view_h;

                        let thumb_ratio = (view_h / content_h).min(1.0);
                        let thumb_h = (track_h * thumb_ratio).max(20.0);
                        let scroll_range = content_h - view_h;
                        let scroll_ratio = if scroll_range > 0.0 {
                            self.scroll_offset.y / scroll_range
                        } else {
                            0.0
                        };
                        let thumb_y = rect.min.y + scroll_ratio * (track_h - thumb_h);

                        // Track background
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(track_x, rect.min.y),
                                egui::vec2(scrollbar_w, track_h),
                            ),
                            0.0,
                            egui::Color32::from_rgba_premultiplied(0, 0, 0, 60),
                        );
                        // Thumb
                        painter.rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(track_x + 1.0, thumb_y),
                                egui::vec2(scrollbar_w - 2.0, thumb_h),
                            ),
                            3.0,
                            egui::Color32::from_rgba_premultiplied(150, 150, 150, 120),
                        );
                        // Drag scrollbar thumb
                        let thumb_rect = egui::Rect::from_min_size(
                            egui::pos2(track_x, thumb_y),
                            egui::vec2(scrollbar_w, thumb_h),
                        );
                        let sb_resp = ui.interact(
                            thumb_rect,
                            response.id.with("vscroll"),
                            egui::Sense::drag(),
                        );
                        if sb_resp.dragged() {
                            let delta = sb_resp.drag_delta().y;
                            self.scroll_offset.y = (self.scroll_offset.y
                                + delta * scroll_range / (track_h - thumb_h))
                                .clamp(0.0, scroll_range);
                        }
                        // Click on track to jump
                        let track_rect = egui::Rect::from_min_size(
                            egui::pos2(track_x, rect.min.y),
                            egui::vec2(scrollbar_w, track_h),
                        );
                        let track_resp = ui.interact(
                            track_rect,
                            response.id.with("vscroll_track"),
                            egui::Sense::click(),
                        );
                        if track_resp.clicked() {
                            if let Some(pos) = track_resp.interact_pointer_pos() {
                                let click_ratio = (pos.y - rect.min.y) / track_h;
                                self.scroll_offset.y = (click_ratio * content_h - view_h / 2.0)
                                    .clamp(0.0, scroll_range);
                            }
                        }
                    } else {
                        self.scroll_offset.y = 0.0;
                    }
                }

                // ── Minimap ──────────────────────────────────────────────────────
                if config.editor.show_minimap && !self.large_file {
                    if self.minimap_lines_version != self.content_version && whole_file_scan {
                        self.minimap_lines = (0..total_lines)
                            .map(|i| {
                                let line = self.buffer.line(i);
                                let indent = line.chars().take_while(|c| c.is_whitespace()).count();
                                let trimmed_len = line.trim().len();
                                crate::ui::minimap::LineShape {
                                    indent,
                                    content_len: trimmed_len,
                                    blank: trimmed_len == 0,
                                }
                            })
                            .collect();
                        self.minimap_lines_version = self.content_version;
                    }
                    let minimap_data = crate::ui::minimap::MinimapData {
                        total_lines,
                        first_visible,
                        visible_count,
                        diagnostics: &self.diagnostics,
                        line_diff: &self.line_diff,
                        find_matches: &self.find_match_rows(),
                        cursor_row: self.cursor.row,
                        extra_cursor_rows: self.extra_cursors.iter().map(|c| c.row).collect(),
                        line_height,
                        bg_color,
                        accent_color: palette.accent,
                        lines: &self.minimap_lines,
                        fold_regions: &self.fold_regions,
                    };
                    if let Some(new_scroll_y) =
                        crate::ui::minimap::render(ui, &painter, rect, &minimap_data)
                    {
                        // The minimap works in logical lines: map its target line
                        // to that line's visual row when wrapping.
                        self.scroll_offset.y = if self.wrap.active() {
                            let line = (new_scroll_y / line_height).round() as usize;
                            let max = (total_height - rect.height()).max(0.0);
                            (self.wrap.line_top(line) as f32 * line_height).min(max)
                        } else {
                            new_scroll_y
                        };
                    }
                }

                // ── VSCode-style hover popup ──────────────────────────────────────
                let mut hover_card_shown = false;
                if let Some(sig) = self.hover_signature.clone() {
                    if !sig.is_empty() {
                        // Parse markdown into typed sections.
                        let sections = parse_hover_sections(&sig);

                        // Pre-compute per-section rendering data (before entering closures).
                        struct RenderedSection {
                            is_code: bool,
                            is_separator: bool,
                            jobs: Vec<egui::text::LayoutJob>,
                        }
                        // The code is drawn in its box on the card (the
                        // palette's field), not on the editor background.
                        let prose = ProseColors::of(&palette);
                        let code_syntax = highlight::SyntaxColors::on(prose.code_bg);
                        let rendered: Vec<RenderedSection> = sections
                            .iter()
                            .map(|sec| match sec {
                                HoverSection::CodeBlock { code, .. } => {
                                    let jobs = code
                                        .lines()
                                        .map(|line| {
                                            let tokens = self.highlighter.tokenize_line(line);
                                            let mut job = egui::text::LayoutJob {
                                                wrap: egui::text::TextWrapping {
                                                    max_width: 500.0,
                                                    ..Default::default()
                                                },
                                                ..Default::default()
                                            };
                                            for tok in &tokens {
                                                if !tok.text.is_empty() {
                                                    job.append(
                                                        &tok.text,
                                                        0.0,
                                                        egui::TextFormat {
                                                            font_id: egui::FontId::monospace(13.0),
                                                            color: code_syntax.get(tok.kind),
                                                            ..Default::default()
                                                        },
                                                    );
                                                }
                                            }
                                            if job.sections.is_empty() {
                                                job.append(
                                                    line,
                                                    0.0,
                                                    egui::TextFormat {
                                                        font_id: egui::FontId::monospace(13.0),
                                                        color: code_syntax
                                                            .get(highlight::TokenKind::Normal),
                                                        ..Default::default()
                                                    },
                                                );
                                            }
                                            job
                                        })
                                        .collect();
                                    RenderedSection {
                                        is_code: true,
                                        is_separator: false,
                                        jobs,
                                    }
                                }
                                HoverSection::Text(text) => {
                                    let jobs = text
                                        .lines()
                                        .map(|line| {
                                            if line.trim().is_empty() {
                                                egui::text::LayoutJob::default()
                                            } else {
                                                inline_markdown_job(line, 13.0, prose)
                                            }
                                        })
                                        .collect();
                                    RenderedSection {
                                        is_code: false,
                                        is_separator: false,
                                        jobs,
                                    }
                                }
                                HoverSection::Separator => RenderedSection {
                                    is_code: false,
                                    is_separator: true,
                                    jobs: vec![],
                                },
                            })
                            .collect();

                        // Determine anchor: below the hovered word, or above if near bottom.
                        let screen_rect = ui.ctx().content_rect();
                        let raw_anchor = self
                            .hover_tooltip_anchor
                            .unwrap_or(self.hover_pos + egui::vec2(0.0, line_height + 4.0));
                        // Estimate content height to decide above/below.
                        let est_lines: usize = rendered.iter().map(|s| s.jobs.len().max(1)).sum();
                        let est_height = est_lines as f32 * 18.0 + 60.0;
                        let anchor = if raw_anchor.y + est_height > screen_rect.bottom() - 8.0 {
                            // Not enough room below — go above the word.
                            let above_y = raw_anchor.y - line_height - est_height - 8.0;
                            egui::pos2(raw_anchor.x, above_y.max(screen_rect.top() + 4.0))
                        } else {
                            raw_anchor
                        };

                        let hover_word_for_goto = self.hover_word.clone();
                        let diag_in_card = self.diag_hover_msg.clone().filter(|m| !m.is_empty());
                        let diag_severity = self.diag_hover_severity.clone();
                        hover_card_shown = true;
                        let area_resp = egui::Area::new(egui::Id::unique("hover_sig_tooltip"))
                            .fixed_pos(anchor)
                            .order(egui::Order::Tooltip)
                            .constrain(true)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::new()
                                    .fill(palette.surface_raised)
                                    .stroke(egui::Stroke::new(1.0_f32, palette.border_strong))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_max_width(540.0);
                                        // The diagnostic under the pointer comes first:
                                        // a tooltip of its own would be under this card.
                                        if let Some(msg) = diag_in_card.as_deref() {
                                            diagnostic_label(ui, msg, &diag_severity, &palette);
                                            ui.add_space(4.0);
                                            ui.separator();
                                            ui.add_space(4.0);
                                        }
                                        egui::ScrollArea::vertical()
                                            .max_height(320.0)
                                            .id_salt("hover_scroll")
                                            .show(ui, |ui| {
                                                for sec in &rendered {
                                                    if sec.is_separator {
                                                        ui.add_space(4.0);
                                                        let sep_rect =
                                                            ui.available_rect_before_wrap();
                                                        let y = sep_rect.min.y + 1.0;
                                                        ui.painter().line_segment(
                                                            [
                                                                egui::pos2(sep_rect.min.x, y),
                                                                egui::pos2(
                                                                    sep_rect.min.x + 500.0,
                                                                    y,
                                                                ),
                                                            ],
                                                            egui::Stroke::new(
                                                                1.0_f32,
                                                                palette.border,
                                                            ),
                                                        );
                                                        ui.add_space(6.0);
                                                    } else if sec.is_code {
                                                        egui::Frame::new()
                                                            .fill(prose.code_bg)
                                                            .corner_radius(
                                                                egui::CornerRadius::same(3),
                                                            )
                                                            .inner_margin(egui::Margin::symmetric(
                                                                8, 4,
                                                            ))
                                                            .show(ui, |ui| {
                                                                ui.set_max_width(520.0);
                                                                for job in &sec.jobs {
                                                                    ui.label(
                                                                        egui::WidgetText::from(
                                                                            job.clone(),
                                                                        ),
                                                                    );
                                                                }
                                                            });
                                                    } else {
                                                        for job in &sec.jobs {
                                                            if job.sections.is_empty() {
                                                                ui.add_space(4.0);
                                                            } else {
                                                                ui.label(egui::WidgetText::from(
                                                                    job.clone(),
                                                                ));
                                                            }
                                                        }
                                                    }
                                                }
                                            });
                                        // Separator before actions row.
                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(2.0);
                                        ui.horizontal(|ui| {
                                            if hover_word_for_goto.is_some()
                                                && ui.small_button("Go to Definition").clicked()
                                            {
                                                ui.ctx().data_mut(|d| {
                                                    d.insert_temp(
                                                        egui::Id::unique("hover_goto_clicked"),
                                                        true,
                                                    );
                                                });
                                            }
                                        });
                                    });
                            });

                        // Store popup rect so mouse-enter keeps it open.
                        self.hover_popup_rect = Some(area_resp.response.rect);

                        // Handle "Go to Definition" click (re-read hover_word here since closures moved it).
                        // The button click was already stored via egui's response — we detect it indirectly
                        // by checking if the area was clicked on the button region.
                        // Simpler: render a second pass check is complex; use a shared flag via id-based memory.
                        let goto_clicked = ui.ctx().data(|d| {
                            d.get_temp::<bool>(egui::Id::unique("hover_goto_clicked"))
                                .unwrap_or(false)
                        });
                        if goto_clicked {
                            ui.ctx().data_mut(|d| {
                                d.remove::<bool>(egui::Id::unique("hover_goto_clicked"));
                            });
                            if let Some(ref word) = self.hover_word {
                                self.go_to_definition_request = Some(word.clone());
                            }
                        }
                    }
                }

                // ── Diagnostic hover tooltip (styled by severity) ─────────────────
                // Inside the hover card when there is one.
                if let Some(diag_msg) = self.diag_hover_msg.clone() {
                    if !diag_msg.is_empty() && !hover_card_shown {
                        let (_, border_color) = diagnostic_badge(&self.diag_hover_severity);
                        let diag_anchor = self.hover_pos + egui::vec2(0.0, line_height + 4.0);
                        egui::Area::new(egui::Id::unique("diag_hover_tooltip"))
                            .fixed_pos(diag_anchor)
                            .order(egui::Order::Tooltip)
                            .constrain(true)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::new()
                                    .fill(palette.surface_raised)
                                    .stroke(egui::Stroke::new(1.5_f32, border_color))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_max_width(400.0);
                                        diagnostic_label(
                                            ui,
                                            &diag_msg,
                                            &self.diag_hover_severity,
                                            &palette,
                                        );
                                    });
                            });
                    }
                }

                // ── Signature help tooltip (shows while typing function args) ─────
                if let Some(ref sig_text) = self.signature_help_text.clone() {
                    if !sig_text.is_empty() {
                        let (cur_row, cur_col) = self.cursor.position();
                        let (cur_row, cur_col) = self.visual_pos(cur_row, cur_col);
                        let cursor_x = rect.min.x + gutter_width + cur_col as f32 * char_width;
                        let cursor_y =
                            rect.min.y + (cur_row + 1) as f32 * line_height - self.scroll_offset.y;
                        let screen_rect = ui.ctx().content_rect();
                        // Prefer below cursor; go above if needed.
                        let mut tl = egui::pos2(cursor_x, cursor_y + 4.0);
                        let est_h = 36.0;
                        if tl.y + est_h > screen_rect.bottom() - 4.0 {
                            tl.y = cursor_y - line_height - est_h;
                        }
                        egui::Area::new(egui::Id::unique("sig_help_tooltip"))
                            .fixed_pos(tl)
                            .order(egui::Order::Tooltip)
                            .constrain(true)
                            .show(ui.ctx(), |ui| {
                                egui::Frame::new()
                                    .fill(palette.surface_raised)
                                    .stroke(egui::Stroke::new(
                                        1.0_f32,
                                        egui::Color32::from_rgb(80, 130, 200),
                                    ))
                                    .corner_radius(egui::CornerRadius::same(4))
                                    .inner_margin(egui::Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(sig_text.as_str())
                                                .font(egui::FontId::monospace(13.0))
                                                .color(palette.text),
                                        );
                                    });
                            });
                    }
                }

                // Render autocomplete popup on top of editor content.
                self.autocomplete.show(ui.ctx(), palette, spacing);
            });
    }
}

/// Returns `(level, start_row, end_row)` of the indentation block enclosing `cursor_row`,
/// where `level` is the 1-based indent depth of the cursor line. `None` when the cursor
/// line has no indentation (level 0).
pub(crate) fn active_indent_block(
    num_lines: usize,
    cursor_row: usize,
    indent_size: usize,
    spaces: bool,
    line_at: impl Fn(usize) -> String,
) -> Option<(usize, usize, usize)> {
    let ind = |s: &str| -> usize {
        let size = indent_size.max(1);
        if spaces {
            s.chars().take_while(|&c| c == ' ').count() / size
        } else {
            s.chars().take_while(|&c| c == '\t').count()
        }
    };
    if cursor_row >= num_lines {
        return None;
    }
    let level = ind(&line_at(cursor_row));
    if level == 0 {
        return None;
    }
    // Scan outward from the cursor row only as far as the block extends — cost is
    // proportional to block size, not file size (no full-buffer materialization).
    let mut start = cursor_row;
    while start > 0 && ind(&line_at(start - 1)) >= level {
        start -= 1;
    }
    let mut end = cursor_row;
    while end + 1 < num_lines && ind(&line_at(end + 1)) >= level {
        end += 1;
    }
    Some((level, start, end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_frame::{RunFrame, ShowCtx};
    use egui::epaint::text::ByteRangeExt as _;

    #[test]
    fn active_indent_block_spans_the_enclosing_block() {
        let lines = [
            "fn x() {".to_string(),
            "    a();".to_string(),
            "    b();".to_string(),
            "}".to_string(),
        ];
        let got = active_indent_block(lines.len(), 1, 4, true, |i| lines[i].clone());
        assert_eq!(got, Some((1, 1, 2)));
    }

    #[test]
    fn active_indent_block_none_for_unindented_or_out_of_range_rows() {
        let lines = ["a".to_string(), "  b".to_string()];
        assert_eq!(
            active_indent_block(lines.len(), 0, 2, true, |i| lines[i].clone()),
            None
        );
        assert_eq!(
            active_indent_block(lines.len(), 5, 2, true, |i| lines[i].clone()),
            None
        );
    }

    #[test]
    fn active_indent_block_counts_tabs_and_nested_levels() {
        let lines = [
            "fn x() {".to_string(),
            "\tif y {".to_string(),
            "\t\tz();".to_string(),
            "\t\tw();".to_string(),
            "\t}".to_string(),
            "}".to_string(),
        ];
        let at = |i: usize| lines[i].clone();
        assert_eq!(
            active_indent_block(lines.len(), 2, 4, false, at),
            Some((2, 2, 3))
        );
        assert_eq!(
            active_indent_block(lines.len(), 1, 4, false, at),
            Some((1, 1, 4))
        );
        // indent_size 0 is clamped to 1 rather than dividing by zero.
        let sp = ["  a".to_string()];
        assert_eq!(
            active_indent_block(1, 0, 0, true, |i| sp[i].clone()),
            Some((2, 0, 0))
        );
    }

    // ── Non-UI editor state ─────────────────────────────────────────────────

    fn editor_with(content: &str) -> Editor {
        let mut ed = Editor::new();
        ed.set_content(content.to_string(), None);
        ed
    }

    // ── Inlays ──────────────────────────────────────────────────────────────

    fn inlay(col: usize, from: usize, text: &str) -> Inlay {
        Inlay {
            col,
            from,
            text: text.to_string(),
            target: None,
        }
    }

    #[test]
    fn inlay_shift_puts_the_caret_before_and_the_character_after() {
        let inlays = vec![inlay(3, 3, "ab"), inlay(5, 5, "c")];
        let w = |t: &str| inlay_width(t, 10.0);
        assert_eq!(w("ab"), (2.0 + 2.0 + 2.0 * INLAY_MARGIN) * 10.0);
        assert_eq!(inlay_shift(&inlays, 3, false, 10.0), 0.0);
        assert_eq!(inlay_shift(&inlays, 3, true, 10.0), w("ab"));
        assert_eq!(inlay_shift(&inlays, 4, false, 10.0), w("ab"));
        assert_eq!(inlay_shift(&inlays, 6, false, 10.0), w("ab") + w("c"));
    }

    #[test]
    fn inlay_shift_takes_off_what_an_inlay_hides() {
        // Columns 2..6 hidden behind the pill.
        let inlays = vec![inlay(6, 2, "ab")];
        let w = inlay_width("ab", 10.0);
        assert_eq!(inlay_shift(&inlays, 2, true, 10.0), 0.0);
        // Inside what it hides: at its start.
        assert_eq!(inlay_shift(&inlays, 4, false, 10.0), -20.0);
        assert_eq!(inlay_shift(&inlays, 6, false, 10.0), -40.0);
        // After it: its width instead of the hidden characters.
        assert_eq!(inlay_shift(&inlays, 6, true, 10.0), w - 40.0);
        assert_eq!(inlay_shift(&inlays, 8, false, 10.0), w - 40.0);
    }

    #[test]
    fn inlays_are_laid_out_between_characters() {
        use highlight::{Token, TokenKind};
        let tokens = vec![
            Token {
                text: "{t.a".into(),
                kind: TokenKind::Property,
            },
            Token {
                text: "}x".into(),
                kind: TokenKind::Normal,
            },
        ];
        let inlays = vec![inlay(4, 4, "Bonjour"), inlay(6, 6, "fin")];
        let mut job = egui::text::LayoutJob::default();
        let palette = crate::ui::theme::Palette::from_theme(&crate::config::Theme::default());
        let syntax = highlight::SyntaxColors::on(palette.bg);
        let font = egui::FontId::monospace(14.0);
        append_with_inlays(&mut job, &tokens, &inlays, &font, 8.0, &palette, &syntax);
        assert_eq!(job.text, "{t.a Bonjour }x fin ");
        let section = |text: &str| {
            job.sections
                .iter()
                .find(|s| &job.text[s.byte_range.as_usize()] == text)
                .unwrap()
                .clone()
        };
        let pill = section(" Bonjour ");
        assert!(pill.format.italics);
        assert_eq!(pill.leading_space, INLAY_MARGIN * 8.0);
        // The text after a pill keeps its colour, after the margin.
        let after = section("}x");
        assert_eq!(after.leading_space, INLAY_MARGIN * 8.0);
        assert_eq!(after.format.color, TokenKind::Normal.color());

        // Hiding what they stand for, across tokens.
        let mut job = egui::text::LayoutJob::default();
        let inlays = vec![inlay(4, 1, "Bonjour"), inlay(6, 5, "fin")];
        append_with_inlays(&mut job, &tokens, &inlays, &font, 8.0, &palette, &syntax);
        assert_eq!(job.text, "{ Bonjour } fin ");
    }

    #[test]
    fn clicks_on_and_after_an_inlay() {
        let mut ed = editor_with("{t.a}xyz");
        ed.inlays.insert(0, vec![inlay(4, 4, "Bonjour")]);
        let (cw, lh) = (10.0, 20.0);
        assert_eq!(ed.hit_test(egui::vec2(25.0, 5.0), 0.0, lh, cw), (0, 3));
        // On the inlay: its column.
        assert_eq!(ed.hit_test(egui::vec2(60.0, 5.0), 0.0, lh, cw), (0, 4));
        // After it: shifted by its width.
        let after = 40.0 + inlay_width("Bonjour", cw) + 10.0;
        assert_eq!(ed.hit_test(egui::vec2(after, 5.0), 0.0, lh, cw), (0, 5));
        ed.inlays.clear();
        assert_eq!(ed.hit_test(egui::vec2(60.0, 5.0), 0.0, lh, cw), (0, 6));
    }

    #[test]
    fn an_inlay_hides_its_key_unless_its_line_is_edited() {
        let mut ed = editor_with("{t.a}xyz\nz");
        let mut translation = inlay(4, 1, "Bonjour");
        translation.target = Some(("fr.json".into(), 3));
        ed.inlays.insert(0, vec![translation]);
        ed.cursor.set_position(1, 0);
        let (cw, lh) = (10.0, 20.0);
        assert_eq!(ed.line_inlays(0)[0].from, 1);
        // The pill stands where `t` was; a click on it lands at its column.
        assert_eq!(ed.hit_test(egui::vec2(2.0, 5.0), 0.0, lh, cw), (0, 0));
        assert_eq!(ed.hit_test(egui::vec2(15.0, 5.0), 0.0, lh, cw), (0, 4));
        let after = 10.0 + inlay_width("Bonjour", cw) + 10.0;
        assert_eq!(ed.hit_test(egui::vec2(after, 5.0), 0.0, lh, cw), (0, 5));
        // Ctrl+click on the pill or on the key goes to the catalogue.
        assert_eq!(ed.inlay_target_at(0, 4), Some(("fr.json".into(), 3)));
        assert_eq!(ed.inlay_target_at(0, 1), Some(("fr.json".into(), 3)));
        assert_eq!(ed.inlay_target_at(0, 5), None);
        assert_eq!(ed.inlay_target_at(1, 0), None);

        // With the cursor on its line, the key is shown, the pill after it.
        ed.cursor.set_position(0, 0);
        assert_eq!(ed.line_inlays(0)[0].from, 4);
        assert_eq!(ed.hit_test(egui::vec2(15.0, 5.0), 0.0, lh, cw), (0, 2));
    }

    #[test]
    fn set_content_resets_state_and_detects_indent_and_language() {
        let mut ed = editor_with("old");
        ed.cursor.set_position(0, 2);
        ed.extra_cursors.push(Cursor::new());
        ed.is_modified = true;
        ed.content_version = 42;
        ed.show_find = true;
        ed.find_query = "x".into();
        ed.folded_lines.insert(3);
        ed.diagnostics.push(crate::lsp::client::Diagnostic {
            message: "m".into(),
            line: 0,
            col: 0,
            end_col: 1,
            severity: crate::lsp::client::DiagSeverity::Error,
        });
        ed.signature_help_text = Some("sig".into());

        ed.set_content(
            "def f():\n\tpass\n".to_string(),
            Some(PathBuf::from("script.py")),
        );

        assert_eq!(ed.buffer.to_string(), "def f():\n\tpass\n");
        assert_eq!(ed.cursor.position(), (0, 0));
        assert!(ed.extra_cursors.is_empty());
        assert!(!ed.is_modified);
        assert_eq!(ed.content_version, 0);
        assert!(!ed.show_find);
        assert!(ed.find_query.is_empty());
        assert!(ed.folded_lines.is_empty());
        assert!(ed.diagnostics.is_empty());
        assert!(ed.signature_help_text.is_none());
        assert_eq!(ed.current_path, Some(PathBuf::from("script.py")));
        assert!(!ed.detected_indent_spaces, "tab-indented file");
        assert_eq!(ed.highlighter.language, "py");

        ed.set_content("a\n  b\n  c\n".to_string(), None);
        assert!(ed.detected_indent_spaces);
        assert_eq!(ed.detected_indent_size, 2);
        assert_eq!(ed.current_path, None);
    }

    #[test]
    fn selection_pub_helpers() {
        let mut ed = editor_with("one\ntwo\nthree");
        assert_eq!(ed.selected_text_pub(), None);
        assert_eq!(ed.selection_line_range_pub(), None);
        ed.cursor.set_position(2, 2);
        ed.cursor.sel_anchor = Some((0, 1));
        assert_eq!(ed.selected_text_pub().as_deref(), Some("ne\ntwo\nth"));
        assert_eq!(ed.selection_line_range_pub(), Some((1, 3)));
    }

    #[test]
    fn duplicate_line_copies_current_line_below_and_moves_cursor() {
        let mut ed = editor_with("a\nb\nc");
        ed.cursor.set_position(1, 1);
        ed.duplicate_line();
        assert_eq!(ed.buffer.to_string(), "a\nb\nb\nc");
        assert_eq!(ed.cursor.position(), (2, 1));
        assert!(ed.is_modified);
        assert!(ed.buffer.undo());
        assert_eq!(ed.buffer.to_string(), "a\nb\nc");
    }

    #[test]
    fn cached_max_line_chars_recomputes_only_on_version_change() {
        let mut ed = editor_with("ab\nabcdef\nx");
        // line_char_len_fast includes the trailing newline.
        assert_eq!(ed.cached_max_line_chars(), 7);
        ed.buffer = Buffer::from_str("a very much longer line");
        assert_eq!(ed.cached_max_line_chars(), 7, "cached until version bumps");
        ed.content_version += 1;
        assert_eq!(ed.cached_max_line_chars(), 23);
    }

    #[test]
    fn park_and_unpark_keep_text_cursor_undo_and_format() {
        let mut ed = editor_with("");
        let a = PathBuf::from("/w/a.rs");
        ed.set_content("one\r\ntwo\r\n".to_string(), Some(a.clone()));
        ed.cursor.set_position(1, 3);
        ed.insert_char('!', false);
        assert!(ed.is_modified);
        let doc = ed.park();
        assert_eq!(doc.encoded(), b"one\r\ntwo!\r\n", "CRLF kept for saving");
        assert!(
            !ed.is_modified,
            "the emptied editor is never saved over a.rs"
        );

        // Another file is shown in between.
        ed.set_content("other".to_string(), Some(PathBuf::from("/w/b.rs")));
        ed.unpark(doc, a.clone());
        assert_eq!(ed.current_path.as_deref(), Some(a.as_path()));
        assert_eq!(ed.buffer.to_string(), "one\ntwo!\n");
        assert_eq!(ed.cursor.position(), (1, 4));
        assert!(ed.is_modified);
        assert!(ed.buffer.undo(), "undo history came back too");
        assert_eq!(ed.buffer.to_string(), "one\ntwo\n");
    }

    #[test]
    fn multi_line_text_edits_replace_exactly_their_range() {
        let mut ed = editor_with("fn foo(\n    a: i32,\n) {}\n");
        // rustfmt joining the parameter list: (0,7)-(1,4) and (1,11)-(2,0) -> "".
        ed.apply_text_edits(vec![
            (0, 7, 1, 4, String::new()),
            (1, 11, 2, 0, String::new()),
        ]);
        assert_eq!(ed.buffer.to_string(), "fn foo(a: i32,) {}\n");
        assert!(ed.is_modified);
        assert!(ed.buffer.undo(), "one undo step for the whole format");
        assert_eq!(ed.buffer.to_string(), "fn foo(\n    a: i32,\n) {}\n");
    }

    #[test]
    fn whole_document_text_edit_keeps_nothing_of_the_old_text() {
        let mut ed = editor_with("let  x=1;\nlet y =2;");
        ed.cursor.set_position(1, 9);
        // Range past the last line, as servers send for "whole document";
        // CRLF in the new text becomes LF (re-applied on save).
        let new = "let x = 1;\r\nlet y = 2;\n".to_string();
        ed.apply_text_edits(vec![(0, 0, 5, 0, new)]);
        assert_eq!(ed.buffer.to_string(), "let x = 1;\nlet y = 2;\n");
        let (row, col) = ed.cursor.position();
        assert!(
            col <= ed.buffer.line_len(row),
            "cursor stays inside the text"
        );
    }

    #[test]
    fn cursors_follow_the_text_around_edits() {
        let mut ed = editor_with("fn main() {\n    HashMap::new();\n}\n");
        ed.cursor.set_position(1, 11);
        // A `use` added at the top moves the cursor down, on the same text.
        ed.apply_text_edits(vec![(
            0,
            0,
            0,
            0,
            "use std::collections::HashMap;\n\n".into(),
        )]);
        assert_eq!(ed.cursor.position(), (3, 11));
        // An edit after the cursor leaves it; one before it on its line shifts it.
        ed.apply_text_edits(vec![
            (3, 13, 3, 16, "with_capacity(1)".into()),
            (3, 4, 3, 4, "let _m = ".into()),
        ]);
        assert_eq!(
            ed.buffer.line(3),
            "    let _m = HashMap::with_capacity(1)();"
        );
        assert_eq!(ed.cursor.position(), (3, 20));
        // Inside a replaced range: as far into the new text, at most its end.
        ed.cursor.set_position(3, 15);
        ed.apply_text_edits(vec![(3, 13, 3, 20, "Map".into())]);
        assert_eq!(ed.cursor.position(), (3, 15));
        ed.cursor.set_position(3, 15);
        ed.apply_text_edits(vec![(3, 13, 3, 16, "M".into())]);
        assert_eq!(ed.cursor.position(), (3, 14));
    }

    #[test]
    fn save_count_grows_with_each_save() {
        let dir = tempfile::tempdir().unwrap();
        let mut ed = editor_with("");
        ed.set_content("x".into(), Some(dir.path().join("a.rs")));
        assert_eq!(ed.save_count, 0);
        ed.save().unwrap();
        ed.save().unwrap();
        assert_eq!(ed.save_count, 2);
    }

    #[test]
    fn single_line_text_edits_apply_bottom_to_top() {
        let mut ed = editor_with("a=1\nb=2");
        ed.apply_text_edits(vec![(0, 1, 0, 2, " = ".into()), (1, 1, 1, 2, " = ".into())]);
        assert_eq!(ed.buffer.to_string(), "a = 1\nb = 2");
    }

    #[test]
    fn save_writes_buffer_and_clears_modified_flag() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.rs");
        let mut ed = editor_with("");
        ed.set_content("fn main() {}\n".to_string(), Some(path.clone()));
        ed.cursor.set_position(0, 0);
        ed.insert_char('x', false);
        ed.line_diff_path = Some(path.clone());
        assert!(ed.is_modified);
        ed.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "xfn main() {}\n");
        assert!(!ed.is_modified);
        assert!(ed.line_diff_path.is_none(), "line diff invalidated");
    }

    #[test]
    fn crlf_and_bom_are_stripped_on_load_and_restored_on_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("win.txt");
        let mut ed = editor_with("");
        ed.set_content("\u{FEFF}a\r\nb\r\n".to_string(), Some(path.clone()));
        assert_eq!(ed.buffer.to_string(), "a\nb\n");
        assert_eq!(ed.buffer.line(0), "a");
        assert_eq!(ed.text_format.line_ending, text_format::LineEnding::Crlf);
        assert!(ed.text_format.bom);
        ed.cursor.set_position(1, 1);
        ed.insert_newline();
        ed.insert_char('c', false);
        ed.save().unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"\xEF\xBB\xBFa\r\nb\r\nc\r\n"
        );

        // Loading another file resets the format; new/LF files save as LF.
        ed.set_content("x\ny".to_string(), Some(path.clone()));
        assert_eq!(ed.text_format, text_format::TextFormat::default());
        ed.save().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"x\ny");
    }

    #[test]
    fn set_content_clears_lossy_flag() {
        let mut ed = editor_with("");
        ed.decoded_lossy = true;
        ed.set_content("ok".to_string(), None);
        assert!(!ed.decoded_lossy);
    }

    #[test]
    fn save_without_path_is_an_error_not_a_silent_success() {
        let mut ed = editor_with("abc");
        ed.is_modified = true;
        assert!(ed.save().is_err());
        assert!(ed.is_modified);
    }

    #[test]
    fn set_path_names_an_untitled_buffer_and_keeps_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        let mut ed = editor_with("draft");
        ed.is_modified = true;
        ed.set_path(path.clone());
        assert_eq!(ed.buffer.to_string(), "draft");
        ed.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "draft");
        assert!(!ed.is_modified);
    }

    #[test]
    fn save_to_unwritable_path_errors_and_keeps_modified() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing_dir").join("f.txt");
        let mut ed = editor_with("");
        ed.set_content("abc".to_string(), Some(path));
        ed.is_modified = true;
        assert!(ed.save().is_err());
        assert!(ed.is_modified);
    }

    // ── Headless egui harness for `show` ────────────────────────────────────

    use egui::{Event, Key, Modifiers, PointerButton};

    /// The platform's command key as egui reports it: Cmd on macOS, Ctrl
    /// elsewhere (both also set `command`).
    const CTRL: Modifiers = Modifiers {
        ctrl: !MAC,
        mac_cmd: MAC,
        command: true,
        ..Modifiers::NONE
    };
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;
    const NONE: Modifiers = Modifiers::NONE;
    /// The platform's move/delete-by-word modifier: Option on macOS, Ctrl elsewhere.
    const WORD: Modifiers = if MAC { ALT } else { CTRL };

    fn mods(list: &[Modifiers]) -> Modifiers {
        list.iter().fold(NONE, |a, &b| a | b)
    }

    struct Harness {
        ctx: egui::Context,
        config: crate::config::Config,
        plugins: crate::plugin::manager::PluginManager,
        breakpoints: std::collections::HashSet<usize>,
        lsp_hover: Option<String>,
        time: f64,
        /// Drawn with this palette instead of the config theme's.
        palette: Option<crate::ui::theme::Palette>,
    }

    impl Harness {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                config: crate::config::Config::default(),
                plugins: crate::plugin::manager::PluginManager::new(),
                breakpoints: Default::default(),
                lsp_hover: None,
                time: 0.0,
                palette: None,
            }
        }

        fn frame(&mut self, ed: &mut Editor, events: Vec<Event>, m: Modifiers) -> egui::FullOutput {
            self.time += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(self.time),
                events,
                focused: true,
                ..Default::default()
            };
            let raw = crate::test_frame::with_modifiers(raw, m);
            let palette = self
                .palette
                .unwrap_or_else(|| crate::ui::theme::Palette::from_theme(&self.config.theme));
            let lsp = self.lsp_hover.take();
            let (config, plugins, bps) = (&self.config, &self.plugins, &self.breakpoints);
            self.ctx.run_test(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show_ctx(ctx, |ui| {
                        ed.show(
                            ui,
                            config,
                            plugins,
                            lsp.clone(),
                            bps,
                            palette,
                            crate::ui::theme::Spacing::default(),
                        );
                    });
            })
        }

        /// Two editors side by side, like the split view: `left` in the left
        /// half of the window, `right` in the right half.
        fn frame_split(
            &mut self,
            left: &mut Editor,
            right: &mut Editor,
            events: Vec<Event>,
        ) -> egui::FullOutput {
            self.time += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(self.time),
                events,
                focused: true,
                ..Default::default()
            };
            let palette = crate::ui::theme::Palette::from_theme(&self.config.theme);
            let (config, plugins, bps) = (&self.config, &self.plugins, &self.breakpoints);
            self.ctx.run_test(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show_ctx(ctx, |ui| {
                        for (ed, x) in [(&mut *left, 0.0), (&mut *right, 400.0)] {
                            let rect = egui::Rect::from_min_size(
                                egui::pos2(x, 0.0),
                                egui::vec2(400.0, 600.0),
                            );
                            let mut pane = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                            ed.show(
                                &mut pane,
                                config,
                                plugins,
                                None,
                                bps,
                                palette,
                                crate::ui::theme::Spacing::default(),
                            );
                        }
                    });
            })
        }

        fn idle(&mut self, ed: &mut Editor) -> egui::FullOutput {
            self.frame(ed, vec![], NONE)
        }

        fn press(&mut self, ed: &mut Editor, key: Key, m: Modifiers) -> egui::FullOutput {
            let ev = Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: m,
            };
            self.frame(ed, vec![ev], m)
        }

        fn type_text(&mut self, ed: &mut Editor, s: &str) {
            self.frame(ed, vec![Event::Text(s.to_string())], NONE);
        }

        fn pos(ed: &Editor, row: usize, col: usize) -> egui::Pos2 {
            // Gutter is 50px wide with line numbers on; editor rect starts at (0, 0).
            egui::pos2(
                50.0 + col as f32 * ed.char_width + ed.char_width * 0.2,
                row as f32 * ed.line_height + ed.line_height * 0.5,
            )
        }

        fn button(pos: egui::Pos2, pressed: bool, m: Modifiers) -> Event {
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: m,
            }
        }

        /// Move the pointer off the editor (outside the screen rect).
        fn leave(&mut self, ed: &mut Editor) {
            self.frame(
                ed,
                vec![Event::PointerMoved(egui::pos2(900.0, 900.0))],
                NONE,
            );
        }

        /// A single click, spaced in time so it is never merged into a double click.
        fn click_at(&mut self, ed: &mut Editor, pos: egui::Pos2, m: Modifiers) {
            self.time += 1.0;
            self.fast_click_at(ed, pos, m);
        }

        /// A click with no extra delay (consecutive calls form double/triple clicks).
        fn fast_click_at(&mut self, ed: &mut Editor, pos: egui::Pos2, m: Modifiers) {
            self.frame(
                ed,
                vec![Event::PointerMoved(pos), Self::button(pos, true, m)],
                m,
            );
            self.frame(ed, vec![Self::button(pos, false, m)], m);
        }

        fn click(&mut self, ed: &mut Editor, row: usize, col: usize, m: Modifiers) {
            let p = Self::pos(ed, row, col);
            self.click_at(ed, p, m);
        }

        fn hover(&mut self, ed: &mut Editor, pos: egui::Pos2, m: Modifiers) {
            self.frame(ed, vec![Event::PointerMoved(pos)], m);
        }

        fn hover_at(&mut self, ed: &mut Editor, row: usize, col: usize, m: Modifiers) {
            let p = Self::pos(ed, row, col);
            self.hover(ed, p, m);
        }

        /// The pointer over `row`, `col`: what that frame painted.
        fn hover_at_out(&mut self, ed: &mut Editor, row: usize, col: usize) -> egui::FullOutput {
            let p = Self::pos(ed, row, col);
            self.frame(ed, vec![Event::PointerMoved(p)], NONE)
        }
    }

    /// Editor loaded with `content`, already focused by warm-up frames.
    fn setup(content: &str) -> (Harness, Editor) {
        setup_path(content, None)
    }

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
            egui::Shape::Vec(v) => v
                .iter()
                .for_each(|s| fills_and_text_colors(s, fills, texts)),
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

    fn setup_path(content: &str, path: Option<PathBuf>) -> (Harness, Editor) {
        let mut h = Harness::new();
        let mut ed = Editor::new();
        ed.set_content(content.to_string(), path);
        // The first frame takes focus; egui only keeps the Tab/arrow lock filter
        // of a widget that already had focus the frame before, so a second one
        // is needed or the first Tab would move focus out of the editor.
        h.idle(&mut ed);
        h.idle(&mut ed);
        (h, ed)
    }

    fn text(ed: &Editor) -> String {
        ed.buffer.to_string()
    }

    fn copied(out: &egui::FullOutput) -> Option<String> {
        out.platform_output.commands.iter().find_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
    }

    fn extra(row: usize, col: usize) -> Cursor {
        let mut c = Cursor::new();
        c.set_position(row, col);
        c
    }

    // ── Typing & text events ────────────────────────────────────────────────

    #[test]
    fn typing_inserts_text_with_auto_close() {
        let (mut h, mut ed) = setup("");
        h.type_text(&mut ed, "f(");
        assert_eq!(text(&ed), "f()");
        assert_eq!(ed.cursor.position(), (0, 2));
        assert!(ed.is_modified);
        assert!(ed.signature_help_request_pending);
        assert_eq!((ed.signature_help_row, ed.signature_help_col), (0, 2));
    }

    #[test]
    fn typing_respects_auto_close_config() {
        let (mut h, mut ed) = setup("");
        h.config.editor.auto_close_brackets = false;
        h.type_text(&mut ed, "[");
        assert_eq!(text(&ed), "[");
    }

    #[test]
    fn typing_close_paren_clears_signature_help_and_dot_requests_completion() {
        let (mut h, mut ed) = setup("");
        ed.signature_help_text = Some("fn f(a)".into());
        h.type_text(&mut ed, "a)");
        assert!(ed.signature_help_text.is_none());
        h.type_text(&mut ed, ".");
        assert!(ed.completion_request_pending);
        assert_eq!(
            (ed.completion_trigger_row, ed.completion_trigger_col),
            (0, 3)
        );
    }

    #[test]
    fn text_events_are_ignored_while_ctrl_is_held() {
        let (mut h, mut ed) = setup("");
        h.frame(&mut ed, vec![Event::Text("s".into())], CTRL);
        assert_eq!(text(&ed), "");
    }

    #[test]
    fn typing_a_word_prefix_opens_local_autocomplete() {
        let (mut h, mut ed) = setup("hello_world\n");
        ed.cursor.set_position(1, 0);
        h.type_text(&mut ed, "hel");
        assert!(ed.autocomplete.visible);
        assert_eq!(ed.autocomplete.confirm(), Some("hello_world"));
    }

    #[test]
    fn events_are_ignored_without_focus_while_find_is_open() {
        let mut h = Harness::new();
        let mut ed = Editor::new();
        ed.set_content("abc".into(), None);
        ed.show_find = true;
        h.idle(&mut ed);
        h.type_text(&mut ed, "zzz");
        assert_eq!(text(&ed), "abc");
    }

    // ── Undo / redo ─────────────────────────────────────────────────────────

    #[test]
    fn ctrl_z_undoes_and_ctrl_y_or_ctrl_shift_z_redoes() {
        let (mut h, mut ed) = setup("");
        h.type_text(&mut ed, "a");
        assert_eq!(text(&ed), "a");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "");
        h.press(&mut ed, Key::Y, CTRL);
        assert_eq!(text(&ed), "a");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "");
        h.press(&mut ed, Key::Z, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "a");
        assert!(ed.is_modified);
    }

    #[test]
    fn ctrl_z_undoes_a_whole_typing_run() {
        let (mut h, mut ed) = setup("x");
        ed.cursor.set_position(0, 1);
        h.type_text(&mut ed, "abc");
        assert_eq!(text(&ed), "xabc");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "x");
    }

    #[test]
    fn ctrl_z_undoes_a_typing_run_sent_as_keys_and_text() {
        // egui-winit sends a Key press along with the Text of each typed char:
        // the key must not end the run, or Ctrl+Z only takes back one char.
        let (mut h, mut ed) = setup("x");
        ed.cursor.set_position(0, 1);
        for (key, ch, m) in [
            (Key::A, "a", NONE),
            (Key::B, "B", SHIFT),
            (Key::Space, " ", NONE),
            (Key::C, "c", NONE),
        ] {
            let press = Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: m,
            };
            h.frame(&mut ed, vec![press, Event::Text(ch.to_string())], m);
        }
        assert_eq!(text(&ed), "xaB c");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "xaB", "one word per step");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "x");
        assert!(!ed.is_modified, "back to the text on disk");
        h.press(&mut ed, Key::Y, CTRL);
        assert!(ed.is_modified);
    }

    #[test]
    fn each_backspace_is_one_undo_step() {
        let (mut h, mut ed) = setup("ab");
        ed.cursor.set_position(0, 2);
        h.press(&mut ed, Key::Backspace, NONE);
        h.press(&mut ed, Key::Backspace, NONE);
        assert_eq!(text(&ed), "");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "a");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "ab");
    }

    #[test]
    fn each_delete_is_one_undo_step() {
        let (mut h, mut ed) = setup("ab");
        ed.cursor.set_position(0, 0);
        h.press(&mut ed, Key::Delete, NONE);
        h.press(&mut ed, Key::Delete, NONE);
        assert_eq!(text(&ed), "");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "b");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "ab");
    }

    #[test]
    fn ctrl_z_undoes_typing_word_by_word_as_vs_code_does() {
        // A run splits where words and spaces meet; a single space starts the
        // next word's step, several spaces make a step of their own.
        let (mut h, mut ed) = setup("");
        h.type_text(&mut ed, "hello there  foo");
        for after in ["hello there  ", "hello there", "hello", ""] {
            h.press(&mut ed, Key::Z, CTRL);
            assert_eq!(text(&ed), after);
        }
        h.press(&mut ed, Key::Y, CTRL);
        assert_eq!(text(&ed), "hello");
    }

    #[test]
    fn typing_bursts_split_on_cursor_moves_and_other_edits() {
        let (mut h, mut ed) = setup("");
        h.type_text(&mut ed, "ab");
        h.type_text(&mut ed, "cd");
        // Moving the cursor (even without a key event, e.g. a click) ends the burst.
        ed.cursor.set_position(0, 1);
        h.type_text(&mut ed, "X");
        assert_eq!(text(&ed), "aXbcd");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "abcd");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "");

        // A non-typing edit (Backspace) between runs ends the burst too.
        h.type_text(&mut ed, "xy");
        h.press(&mut ed, Key::Backspace, NONE);
        h.type_text(&mut ed, "z");
        assert_eq!(text(&ed), "xz");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "x");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "xy");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "");
    }

    // ── Editing keys ────────────────────────────────────────────────────────

    #[test]
    fn enter_backspace_and_delete_keys_edit_text() {
        let (mut h, mut ed) = setup("abcd");
        ed.cursor.set_position(0, 2);
        h.press(&mut ed, Key::Enter, NONE);
        assert_eq!(text(&ed), "ab\ncd");
        assert_eq!(ed.cursor.position(), (1, 0));
        h.press(&mut ed, Key::Backspace, NONE);
        assert_eq!(text(&ed), "abcd");
        assert_eq!(ed.cursor.position(), (0, 2));
        h.press(&mut ed, Key::Delete, NONE);
        assert_eq!(text(&ed), "abd");
    }

    #[test]
    fn ctrl_enter_inserts_line_below_and_ctrl_shift_enter_above() {
        let (mut h, mut ed) = setup("abc\ndef");
        ed.cursor.set_position(0, 1);
        ed.extra_cursors.push(extra(1, 1));
        h.press(&mut ed, Key::Enter, CTRL);
        assert_eq!(text(&ed), "abc\n\ndef");
        assert_eq!(ed.cursor.position(), (1, 0));
        assert!(ed.extra_cursors.is_empty());

        ed.cursor.set_position(2, 2);
        h.press(&mut ed, Key::Enter, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "abc\n\n\ndef");
        assert_eq!(ed.cursor.position(), (2, 0));
    }

    #[test]
    fn tab_inserts_detected_indent_and_shift_tab_outdents_the_line() {
        let (mut h, mut ed) = setup("x");
        h.press(&mut ed, Key::Tab, NONE);
        assert_eq!(text(&ed), "    x");
        assert_eq!(ed.cursor.position(), (0, 4));
        h.press(&mut ed, Key::Tab, SHIFT);
        assert_eq!(text(&ed), "x");
        assert_eq!(ed.cursor.position(), (0, 0));
        h.press(&mut ed, Key::Tab, SHIFT);
        assert_eq!(text(&ed), "x");

        let (mut h, mut ed) = setup("\tfoo\n");
        ed.cursor.set_position(1, 0);
        h.press(&mut ed, Key::Tab, NONE);
        assert_eq!(text(&ed), "\tfoo\n\t");
    }

    #[test]
    fn tab_on_multiline_selection_indents_lines_instead_of_replacing() {
        let (mut h, mut ed) = setup("a\n\nbc\nd");
        ed.cursor.set_position(0, 1);
        ed.cursor.start_selection();
        ed.cursor.set_position(2, 1);
        h.press(&mut ed, Key::Tab, NONE);
        // Blank line untouched, line 3 (outside the selection) untouched.
        assert_eq!(text(&ed), "    a\n\n    bc\nd");
        assert_eq!(ed.cursor.sel_anchor, Some((0, 5)));
        assert_eq!(ed.cursor.position(), (2, 5));

        h.press(&mut ed, Key::Tab, SHIFT);
        assert_eq!(text(&ed), "a\n\nbc\nd");
        assert_eq!(ed.cursor.sel_anchor, Some((0, 1)));
        assert_eq!(ed.cursor.position(), (2, 1));

        // Undo restores the indented block in one step.
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "    a\n\n    bc\nd");
    }

    #[test]
    fn tab_on_full_line_selection_keeps_it_whole_and_skips_line_after() {
        let (mut h, mut ed) = setup("\ta\n\tb\nc");
        ed.cursor.set_position(0, 0);
        ed.cursor.start_selection();
        ed.cursor.set_position(2, 0);
        h.press(&mut ed, Key::Tab, NONE);
        assert_eq!(text(&ed), "\t\ta\n\t\tb\nc");
        assert_eq!(ed.cursor.sel_anchor, Some((0, 0)));
        assert_eq!(ed.cursor.position(), (2, 0));
    }

    #[test]
    fn paste_inserts_text_including_newlines() {
        let (mut h, mut ed) = setup("[]");
        ed.cursor.set_position(0, 1);
        h.frame(&mut ed, vec![Event::Paste("a\nb(".into())], NONE);
        // Paste never auto-closes brackets.
        assert_eq!(text(&ed), "[a\nb(]");
        assert_eq!(ed.cursor.position(), (1, 2));
    }

    #[test]
    fn enter_auto_indents_and_closer_dedents() {
        let (mut h, mut ed) = setup("fn a() {\n    x;\n}");
        ed.cursor.set_position(0, 8);
        h.press(&mut ed, Key::Enter, NONE);
        assert_eq!(ed.buffer.line(1), "    ");
        h.type_text(&mut ed, "if y {");
        h.press(&mut ed, Key::Enter, NONE);
        // Auto-close made `{}`, so Enter splits the pair over three lines.
        assert_eq!(ed.buffer.line(2), "        ");
        assert_eq!(ed.buffer.line(3), "    }");
        assert_eq!(ed.cursor.position(), (2, 8));
        h.press(&mut ed, Key::ArrowDown, NONE);
        h.press(&mut ed, Key::End, NONE);
        h.press(&mut ed, Key::Enter, NONE);
        h.type_text(&mut ed, "}");
        assert_eq!(ed.buffer.line(4), "}");
    }

    #[test]
    fn paste_keeps_its_indentation_and_drops_carriage_returns() {
        let (mut h, mut ed) = setup("");
        h.frame(
            &mut ed,
            vec![Event::Paste("if x {\r\n    y\r\n}".into())],
            NONE,
        );
        assert_eq!(text(&ed), "if x {\n    y\n}");
    }

    #[test]
    fn paste_distributes_lines_across_matching_cursor_count() {
        let (mut h, mut ed) = setup("x\ny\nz");
        ed.cursor.set_position(1, 1);
        ed.extra_cursors.push(extra(0, 1));
        ed.extra_cursors.push(extra(2, 1));
        h.frame(&mut ed, vec![Event::Paste("1\n2\n3".into())], NONE);
        assert_eq!(text(&ed), "x1\ny2\nz3");
        assert_eq!(ed.cursor.position(), (1, 2));
        assert_eq!(ed.extra_cursors[0].position(), (0, 2));
        assert_eq!(ed.extra_cursors[1].position(), (2, 2));
    }

    #[test]
    fn paste_with_mismatched_line_count_pastes_everything_at_each_cursor() {
        let (mut h, mut ed) = setup("a\nb");
        ed.cursor.set_position(0, 1);
        ed.extra_cursors.push(extra(1, 1));
        h.frame(&mut ed, vec![Event::Paste("XY".into())], NONE);
        assert_eq!(text(&ed), "aXY\nbXY");
    }

    // ── Line operations ─────────────────────────────────────────────────────

    #[test]
    fn move_line_up_and_down_with_ctrl_shift_and_alt() {
        let (mut h, mut ed) = setup("a\nb\nc");
        ed.cursor.set_position(1, 0);
        h.press(&mut ed, Key::ArrowUp, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "b\na\nc");
        assert_eq!(ed.cursor.row, 0);
        // At the top: no-op.
        h.press(&mut ed, Key::ArrowUp, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "b\na\nc");
        h.press(&mut ed, Key::ArrowDown, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "a\nb\nc");
        assert_eq!(ed.cursor.row, 1);

        h.press(&mut ed, Key::ArrowDown, ALT);
        assert_eq!(text(&ed), "a\nc\nb");
        assert_eq!(ed.cursor.row, 2);
        // At the bottom: no-op for both bindings.
        h.press(&mut ed, Key::ArrowDown, ALT);
        h.press(&mut ed, Key::ArrowDown, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "a\nc\nb");
        h.press(&mut ed, Key::ArrowUp, ALT);
        assert_eq!(text(&ed), "a\nb\nc");
        assert_eq!(ed.cursor.row, 1);
        ed.cursor.set_position(0, 0);
        h.press(&mut ed, Key::ArrowUp, ALT);
        assert_eq!(text(&ed), "a\nb\nc");
    }

    #[test]
    fn duplicate_line_with_shift_alt_and_ctrl_shift_d() {
        let (mut h, mut ed) = setup("a\nb");
        ed.cursor.set_position(0, 0);
        h.press(&mut ed, Key::ArrowDown, mods(&[SHIFT, ALT]));
        assert_eq!(text(&ed), "a\na\nb");
        assert_eq!(ed.cursor.row, 1);
        h.press(&mut ed, Key::ArrowUp, mods(&[SHIFT, ALT]));
        assert_eq!(text(&ed), "a\na\na\nb");
        assert_eq!(ed.cursor.row, 1);
        ed.cursor.set_position(2, 0);
        h.press(&mut ed, Key::D, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "a\na\na\na\nb");
        assert_eq!(ed.cursor.row, 3);
    }

    #[test]
    fn duplicate_last_line_without_trailing_newline() {
        let (mut h, mut ed) = setup("a\nb");
        ed.cursor.set_position(1, 0);
        h.press(&mut ed, Key::D, mods(&[CTRL, SHIFT]));
        // Currently produces "a\nbb\n".
        assert_eq!(text(&ed), "a\nb\nb");
        assert_eq!(ed.cursor.row, 2);
    }

    #[test]
    fn ctrl_shift_k_deletes_lines_of_all_cursors() {
        let (mut h, mut ed) = setup("a\nb\nc\nd");
        ed.cursor.set_position(1, 1);
        h.press(&mut ed, Key::K, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "a\nc\nd");
        assert_eq!(ed.cursor.position(), (1, 0));

        ed.cursor.set_position(2, 0);
        ed.extra_cursors.push(extra(0, 0));
        h.press(&mut ed, Key::K, mods(&[CTRL, SHIFT]));
        assert_eq!(text(&ed), "c\n");
        assert!(ed.extra_cursors.is_empty());
        assert_eq!(ed.cursor.position(), (1, 0));
    }

    #[test]
    fn ctrl_brackets_indent_and_unindent_lines() {
        let (mut h, mut ed) = setup("ab\ncd");
        ed.cursor.set_position(0, 1);
        h.press(&mut ed, Key::CloseBracket, CTRL);
        assert_eq!(text(&ed), "    ab\ncd");
        assert_eq!(ed.cursor.col, 5);
        h.press(&mut ed, Key::OpenBracket, CTRL);
        assert_eq!(text(&ed), "ab\ncd");
        assert_eq!(ed.cursor.col, 1);

        // Selection covering both lines indents both.
        ed.cursor.set_position(1, 1);
        ed.cursor.sel_anchor = Some((0, 0));
        h.press(&mut ed, Key::CloseBracket, CTRL);
        assert_eq!(text(&ed), "    ab\n    cd");
        // Unindent only strips up to 4 leading spaces.
        ed.buffer = Buffer::from_str("      x\n y");
        ed.cursor.set_position(1, 1);
        ed.cursor.sel_anchor = Some((0, 0));
        h.press(&mut ed, Key::OpenBracket, CTRL);
        assert_eq!(text(&ed), "  x\ny");
        assert_eq!(ed.cursor.col, 0);
    }

    #[test]
    fn ctrl_shift_brackets_fold_and_unfold_the_block_around_the_cursor() {
        let src = "fn a() {
    g(
        1,
    );
    x;
}";
        let (mut h, mut ed) = setup(src);
        h.idle(&mut ed);
        let ctrl_shift = Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Default::default()
        };
        // Inside g( ... ): the parentheses fold, the cursor goes to their line.
        ed.cursor.set_position(2, 8);
        h.press(&mut ed, Key::OpenBracket, ctrl_shift);
        assert_eq!(ed.folded_lines, [1].into());
        assert_eq!(ed.cursor.position(), (1, 6));
        assert_eq!(text(&ed), src, "folding doesn't touch the text");
        // On `x;`: the braces, whatever the bracket kind.
        ed.cursor.set_position(4, 4);
        h.press(&mut ed, Key::OpenBracket, ctrl_shift);
        assert!(ed.folded_lines.contains(&0));
        // Unfold: the block of the cursor's line first.
        ed.cursor.set_position(0, 0);
        h.press(&mut ed, Key::CloseBracket, ctrl_shift);
        assert_eq!(ed.folded_lines, [1].into());
        ed.cursor.set_position(1, 0);
        h.press(&mut ed, Key::CloseBracket, ctrl_shift);
        assert!(ed.folded_lines.is_empty());
        // Some layouts report Shift+[ as `{`.
        ed.cursor.set_position(2, 8);
        h.press(&mut ed, Key::OpenCurlyBracket, ctrl_shift);
        assert_eq!(ed.folded_lines, [1].into());
    }

    #[test]
    fn ctrl_slash_toggles_line_comment() {
        let (mut h, mut ed) = setup("fn a() {\n    let x = 1;\n}");
        ed.cursor.set_position(1, 4);
        h.press(&mut ed, Key::Slash, CTRL);
        assert_eq!(ed.buffer.line(1), "//     let x = 1;");
        h.press(&mut ed, Key::Slash, CTRL);
        assert_eq!(ed.buffer.line(1), "    let x = 1;");

        // Mixed selection: everything gets commented.
        ed.buffer = Buffer::from_str("// a\nb");
        ed.cursor.set_position(1, 1);
        ed.cursor.sel_anchor = Some((0, 0));
        h.press(&mut ed, Key::Slash, CTRL);
        assert_eq!(text(&ed), "// // a\n// b");

        // All commented, one without the trailing space: both get uncommented.
        ed.buffer = Buffer::from_str("  //a\n// b");
        h.press(&mut ed, Key::Slash, CTRL);
        assert_eq!(text(&ed), "  a\nb");
    }

    /// Two editors side by side keep their widget ids apart: egui draws no
    /// ID-clash warning over either pane, pointer over the minimap included.
    #[test]
    fn split_panes_draw_no_id_clash_warning() {
        fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut h = Harness::new();
        h.ctx.options_mut(|o| o.warn_on_id_clash = true);
        let body: String = (0..80).map(|i| format!("line {i}\n")).collect();
        let (mut left, mut right) = (Editor::new(), Editor::new());
        left.set_content(body.clone(), Some(PathBuf::from("a.rs")));
        right.set_content(body, Some(PathBuf::from("b.rs")));
        h.frame_split(&mut left, &mut right, vec![]);
        for x in [390.0, 790.0] {
            let out = h.frame_split(
                &mut left,
                &mut right,
                vec![Event::PointerMoved(egui::pos2(x, 50.0))],
            );
            let mut found = Vec::new();
            for c in &out.shapes {
                texts(&c.shape, &mut found);
            }
            let clashes: Vec<_> = found.iter().filter(|t| t.contains(" use of ")).collect();
            assert!(clashes.is_empty(), "pointer at x={x}: {clashes:?}");
        }
    }

    /// The split view's active pane is the editor holding the keyboard focus:
    /// a click moves it there, and only that editor receives the typing.
    #[test]
    fn split_panes_take_focus_and_typing_on_click() {
        let mut h = Harness::new();
        let mut left = Editor::new();
        let mut right = Editor::new();
        left.set_content(
            "left
"
            .into(),
            None,
        );
        right.set_content(
            "right
"
            .into(),
            None,
        );
        h.frame_split(&mut left, &mut right, vec![]);
        h.frame_split(&mut left, &mut right, vec![]);

        let click = |x: f32| {
            let pos = egui::pos2(x, 100.0);
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: NONE,
                },
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: NONE,
                },
            ]
        };
        for (x, expect_right) in [(600.0, true), (200.0, false), (600.0, true)] {
            h.frame_split(&mut left, &mut right, click(x));
            h.frame_split(&mut left, &mut right, vec![]);
            assert_eq!(right.has_focus, expect_right, "click at x={x}");
            assert_eq!(left.has_focus, !expect_right, "click at x={x}");
        }
        h.frame_split(&mut left, &mut right, vec![Event::Text("Z".into())]);
        assert!(
            right.buffer.to_string().contains('Z'),
            "{:?}",
            right.buffer.to_string()
        );
        assert!(!left.buffer.to_string().contains('Z'));
    }

    #[test]
    fn comment_prefix_depends_on_file_extension() {
        let (mut h, mut ed) = setup_path("x = 1", Some(PathBuf::from("a.py")));
        h.press(&mut ed, Key::Slash, CTRL);
        assert_eq!(text(&ed), "# x = 1");
        ed.current_path = Some(PathBuf::from("q.sql"));
        assert_eq!(ed.comment_prefix(), "-- ");
        ed.current_path = Some(PathBuf::from("Makefile"));
        assert_eq!(ed.comment_prefix(), "// ");
    }

    // ── Cursor movement & selection ─────────────────────────────────────────

    #[test]
    fn arrow_keys_move_all_cursors_and_dismiss_autocomplete() {
        let (mut h, mut ed) = setup("abc\ndefgh\nij");
        ed.cursor.set_position(0, 1);
        ed.extra_cursors.push(extra(1, 3));
        ed.autocomplete.visible = true;
        ed.autocomplete.suggestions.clear();
        h.press(&mut ed, Key::ArrowRight, NONE);
        assert_eq!(ed.cursor.position(), (0, 2));
        assert_eq!(ed.extra_cursors[0].position(), (1, 4));
        assert!(!ed.autocomplete.visible);
        h.press(&mut ed, Key::ArrowDown, NONE);
        assert_eq!(ed.cursor.position(), (1, 2));
        assert_eq!(ed.extra_cursors[0].position(), (2, 2));
        h.press(&mut ed, Key::ArrowLeft, NONE);
        assert_eq!(ed.cursor.position(), (1, 1));
        h.press(&mut ed, Key::ArrowUp, NONE);
        assert_eq!(ed.cursor.position(), (0, 1));
        assert_eq!(ed.extra_cursors[0].position(), (1, 1));
        // Moving cursors onto the same spot merges them.
        ed.extra_cursors = vec![extra(0, 0)];
        ed.cursor.set_position(0, 1);
        h.press(&mut ed, Key::ArrowLeft, NONE);
        // primary (0,0), extra stays (0,0) -> deduped.
        assert!(ed.extra_cursors.is_empty());
    }

    #[test]
    fn shift_arrows_extend_selection() {
        let (mut h, mut ed) = setup("abc\ndef");
        ed.cursor.set_position(0, 1);
        ed.extra_cursors.push(extra(1, 1));
        h.press(&mut ed, Key::ArrowRight, SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 1), (0, 2))));
        assert_eq!(
            ed.extra_cursors[0].selection_range(),
            Some(((1, 1), (1, 2)))
        );
        h.press(&mut ed, Key::ArrowDown, SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 1), (1, 2))));
        h.press(&mut ed, Key::ArrowUp, SHIFT);
        h.press(&mut ed, Key::ArrowLeft, SHIFT);
        h.press(&mut ed, Key::ArrowLeft, SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (0, 1))));
        assert_eq!(ed.selected_text().as_deref(), Some("a"));
    }

    #[test]
    fn word_and_line_edge_modifiers_follow_the_platform() {
        let opt = Modifiers::ALT;
        let cmd = Modifiers::MAC_CMD | Modifiers::COMMAND;
        // Ctrl as egui reports it: with `command` off macOS, alone on macOS.
        let (win_ctrl, mac_ctrl) = (Modifiers::CTRL | Modifiers::COMMAND, Modifiers::CTRL);
        // macOS: Option moves by word, Cmd jumps to the line edges.
        assert!(word_modifier(&opt, true));
        assert!(word_modifier(&(opt | SHIFT), true), "Option+Shift selects");
        assert!(!word_modifier(&mac_ctrl, true));
        assert!(line_edge_modifier(&cmd, true));
        assert!(!line_edge_modifier(&opt, true));
        // Elsewhere: Ctrl moves by word, Alt stays free for back/forward.
        assert!(word_modifier(&win_ctrl, false));
        assert!(word_modifier(&(win_ctrl | SHIFT), false));
        assert!(!word_modifier(&opt, false));
        assert!(!word_modifier(&(win_ctrl | ALT), false));
        assert!(!line_edge_modifier(&cmd, false));
    }

    #[test]
    fn word_arrows_jump_and_select_by_word() {
        let (mut h, mut ed) = setup("let foo_bar = 1;\nnext");
        ed.cursor.set_position(0, 4);
        h.press(&mut ed, Key::ArrowRight, WORD);
        assert_eq!(ed.cursor.position(), (0, 11), "crosses the whole word");
        h.press(&mut ed, Key::ArrowLeft, WORD);
        assert_eq!(ed.cursor.position(), (0, 4));
        h.press(&mut ed, Key::ArrowRight, mods(&[WORD, SHIFT]));
        assert_eq!(ed.selected_text().as_deref(), Some("foo_bar"));
        ed.cursor.clear_selection();
        ed.cursor.set_position(0, 16);
        h.press(&mut ed, Key::ArrowRight, WORD);
        assert_eq!(ed.cursor.position(), (1, 0), "line end wraps to next line");
    }

    #[test]
    fn word_backspace_and_delete_remove_a_word() {
        let (mut h, mut ed) = setup("foo bar baz");
        ed.cursor.set_position(0, 7);
        h.press(&mut ed, Key::Backspace, WORD);
        assert_eq!(ed.buffer.to_string(), "foo  baz");
        assert_eq!(ed.cursor.position(), (0, 4));
        h.press(&mut ed, Key::Delete, WORD);
        assert_eq!(ed.buffer.to_string(), "foo ");
        // One undo step per word deletion.
        assert!(ed.buffer.undo());
        assert_eq!(ed.buffer.to_string(), "foo  baz");
    }

    #[test]
    fn word_backspace_deletes_at_every_cursor() {
        let (mut h, mut ed) = setup("one two\nthree four");
        ed.cursor.set_position(0, 7);
        ed.extra_cursors.push(extra(1, 10));
        h.press(&mut ed, Key::Backspace, WORD);
        assert_eq!(ed.buffer.to_string(), "one \nthree ");
        assert_eq!(ed.cursor.position(), (0, 4));
        assert_eq!(ed.extra_cursors[0].position(), (1, 6));
    }

    #[test]
    fn typing_under_an_open_modal_does_not_reach_the_editor() {
        let (mut h, mut ed) = setup("abc");
        let palette = crate::ui::theme::Palette::from_theme(&h.config.theme);
        let run = |h: &mut Harness, ed: &mut Editor, events: Vec<Event>, modal: bool| {
            h.time += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(h.time),
                events,
                focused: true,
                ..Default::default()
            };
            let (config, plugins, bps) = (&h.config, &h.plugins, &h.breakpoints);
            let _ = h.ctx.run_test(raw, |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    ed.show(
                        ui,
                        config,
                        plugins,
                        None,
                        bps,
                        palette,
                        crate::ui::theme::Spacing::default(),
                    );
                });
                if modal {
                    // A dialog whose button was just clicked: nothing in it
                    // holds the focus.
                    egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
                        ui.label("Bug / Idea");
                    });
                }
            });
        };
        run(&mut h, &mut ed, vec![], false);
        run(&mut h, &mut ed, vec![], false);
        assert!(ed.has_focus, "no dialog: the editor takes the free focus");
        // The dialog opens, then a click on one of its buttons frees the focus.
        run(&mut h, &mut ed, vec![], true);
        h.ctx.memory_mut(|m| m.stop_text_input());
        for _ in 0..3 {
            run(&mut h, &mut ed, vec![], true);
        }
        assert!(!ed.has_focus, "the dialog is over the editor");
        run(&mut h, &mut ed, vec![Event::Text("x".into())], true);
        assert_eq!(
            ed.buffer.to_string(),
            "abc",
            "typing stayed out of the file"
        );
        // Once the dialog closes, the editor takes the focus back.
        run(&mut h, &mut ed, vec![], false);
        run(&mut h, &mut ed, vec![], false);
        assert!(ed.has_focus);
    }

    #[test]
    fn enter_in_another_text_field_does_not_reach_the_editor() {
        let (mut h, mut ed) = setup("abc");
        let mut field = String::new();
        let field_id = egui::Id::unique("other_field");
        let palette = crate::ui::theme::Palette::from_theme(&h.config.theme);
        let mut run = |h: &mut Harness, ed: &mut Editor, events: Vec<Event>, focus_field: bool| {
            h.time += 1.0 / 60.0;
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                time: Some(h.time),
                events,
                focused: true,
                ..Default::default()
            };
            let (config, plugins, bps) = (&h.config, &h.plugins, &h.breakpoints);
            let _ = h.ctx.run_test(raw, |ctx| {
                egui::Panel::left("side").show_ctx(ctx, |ui| {
                    let resp = ui.add(egui::TextEdit::singleline(&mut field).id(field_id));
                    if focus_field {
                        resp.request_focus();
                    }
                });
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    ed.show(
                        ui,
                        config,
                        plugins,
                        None,
                        bps,
                        palette,
                        crate::ui::theme::Spacing::default(),
                    );
                });
            });
        };
        run(&mut h, &mut ed, vec![], true);
        run(&mut h, &mut ed, vec![], false);
        assert!(!ed.has_focus, "the field holds the focus");
        let enter = Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: NONE,
        };
        run(&mut h, &mut ed, vec![enter], false);
        assert_eq!(ed.buffer.to_string(), "abc", "Enter stayed in the field");
        // Once the field let go, the editor takes the free focus back.
        run(&mut h, &mut ed, vec![], false);
        run(&mut h, &mut ed, vec![], false);
        assert!(ed.has_focus);
    }

    #[test]
    fn home_end_variants() {
        let (mut h, mut ed) = setup("  abc\nxy\nlast line");
        ed.cursor.set_position(0, 3);
        ed.extra_cursors.push(extra(1, 1));
        h.press(&mut ed, Key::End, NONE);
        assert_eq!(ed.cursor.position(), (0, 5));
        assert_eq!(ed.extra_cursors[0].position(), (1, 2));
        h.press(&mut ed, Key::Home, NONE);
        assert_eq!(ed.cursor.position(), (0, 0));
        assert_eq!(ed.extra_cursors[0].position(), (1, 0));

        h.press(&mut ed, Key::End, SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (0, 5))));
        assert_eq!(
            ed.extra_cursors[0].selection_range(),
            Some(((1, 0), (1, 2)))
        );
        ed.cursor.clear_selection();
        ed.cursor.set_position(0, 4);
        ed.extra_cursors.clear();
        h.press(&mut ed, Key::Home, SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (0, 4))));

        ed.extra_cursors.push(extra(1, 1));
        ed.scroll_offset = egui::vec2(0.0, 30.0);
        h.press(&mut ed, Key::End, CTRL);
        assert_eq!(ed.cursor.position(), (2, 9));
        assert!(!ed.cursor.has_selection());
        // The extra cursor lands on the same spot and is merged.
        assert!(ed.extra_cursors.is_empty());
        h.press(&mut ed, Key::Home, CTRL);
        assert_eq!(ed.cursor.position(), (0, 0));
        assert_eq!(ed.scroll_offset, egui::Vec2::ZERO);

        ed.extra_cursors.push(extra(1, 1));
        h.press(&mut ed, Key::End, mods(&[CTRL, SHIFT]));
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (2, 9))));
        ed.cursor.clear_selection();
        ed.cursor.set_position(1, 1);
        ed.extra_cursors.push(extra(2, 2));
        h.press(&mut ed, Key::Home, mods(&[CTRL, SHIFT]));
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (1, 1))));
        assert!(ed.extra_cursors.is_empty());
    }

    #[test]
    fn ctrl_a_selects_everything() {
        let (mut h, mut ed) = setup("ab\ncde");
        h.press(&mut ed, Key::A, CTRL);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (1, 3))));
        assert_eq!(ed.selected_text().as_deref(), Some("ab\ncde"));
    }

    #[test]
    fn ctrl_alt_arrows_add_cursors_above_and_below() {
        let (mut h, mut ed) = setup("long line\nab\nlong line");
        ed.cursor.set_position(1, 2);
        h.press(&mut ed, Key::ArrowDown, mods(&[CTRL, ALT]));
        assert_eq!(ed.extra_cursors.len(), 1);
        assert_eq!(ed.extra_cursors[0].position(), (2, 2));
        h.press(&mut ed, Key::ArrowUp, mods(&[CTRL, ALT]));
        let mut rows: Vec<_> = ed.extra_cursors.iter().map(|c| c.position()).collect();
        rows.sort();
        // Above the primary and above the extra (which is the primary row -> deduped).
        assert_eq!(rows, vec![(0, 2), (2, 2)]);
        // At document edges nothing more is added.
        h.press(&mut ed, Key::ArrowUp, mods(&[CTRL, ALT]));
        h.press(&mut ed, Key::ArrowDown, mods(&[CTRL, ALT]));
        let mut rows: Vec<_> = ed.extra_cursors.iter().map(|c| c.position()).collect();
        rows.sort();
        assert_eq!(rows, vec![(0, 2), (2, 2)]);
    }

    #[test]
    fn ctrl_d_selects_word_then_adds_next_occurrences() {
        let (mut h, mut ed) = setup("foo bar foo baz foo");
        ed.cursor.set_position(0, 1);
        h.press(&mut ed, Key::D, CTRL);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (0, 3))));
        assert!(ed.extra_cursors.is_empty());
        h.press(&mut ed, Key::D, CTRL);
        assert_eq!(ed.extra_cursors.len(), 1);
        assert_eq!(
            ed.extra_cursors[0].selection_range(),
            Some(((0, 8), (0, 11)))
        );
        h.press(&mut ed, Key::D, CTRL);
        assert_eq!(
            ed.extra_cursors[1].selection_range(),
            Some(((0, 16), (0, 19)))
        );
        // Wrapping back onto the primary occurrence adds nothing new.
        h.press(&mut ed, Key::D, CTRL);
        assert_eq!(ed.extra_cursors.len(), 2);

        // Typing now replaces every selected occurrence.
        h.type_text(&mut ed, "X");
        assert_eq!(text(&ed), "X bar X baz X");
    }

    #[test]
    fn ctrl_d_on_non_word_does_nothing() {
        let (mut h, mut ed) = setup("  ");
        ed.cursor.set_position(0, 1);
        h.press(&mut ed, Key::D, CTRL);
        assert!(!ed.cursor.has_selection());
    }

    #[test]
    fn ctrl_shift_l_selects_all_occurrences() {
        let (mut h, mut ed) = setup("foo x foo\nfoo");
        ed.cursor.set_position(0, 0);
        h.press(&mut ed, Key::L, mods(&[CTRL, SHIFT]));
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (0, 3))));
        let sels: Vec<_> = ed
            .extra_cursors
            .iter()
            .map(|c| c.selection_range().unwrap())
            .collect();
        assert_eq!(sels, vec![((0, 6), (0, 9)), ((1, 0), (1, 3))]);

        // Multi-cursor copy joins each cursor's selection with newlines.
        let out = h.press(&mut ed, Key::C, CTRL);
        assert_eq!(copied(&out).as_deref(), Some("foo\nfoo\nfoo"));
    }

    #[test]
    fn ctrl_shift_l_on_single_line_selects_each_occurrence_once() {
        // find_next_occurrence wraps within the start row; the loop must still stop.
        let (mut h, mut ed) = setup("foo foo foo");
        ed.cursor.set_position(0, 5);
        h.press(&mut ed, Key::L, mods(&[CTRL, SHIFT]));
        assert_eq!(ed.cursor.selection_range(), Some(((0, 4), (0, 7))));
        let sels: Vec<_> = ed
            .extra_cursors
            .iter()
            .map(|c| c.selection_range().unwrap())
            .collect();
        assert_eq!(sels, vec![((0, 0), (0, 3)), ((0, 8), (0, 11))]);
    }

    // ── Clipboard ───────────────────────────────────────────────────────────

    #[test]
    fn ctrl_c_copies_selection_or_current_line() {
        let (mut h, mut ed) = setup("hello\nworld");
        ed.cursor.set_position(0, 4);
        ed.cursor.sel_anchor = Some((0, 1));
        let out = h.press(&mut ed, Key::C, CTRL);
        assert_eq!(copied(&out).as_deref(), Some("ell"));
        assert_eq!(text(&ed), "hello\nworld", "copy must not modify");

        ed.cursor.clear_selection();
        ed.cursor.set_position(1, 2);
        let out = h.press(&mut ed, Key::C, CTRL);
        assert_eq!(copied(&out).as_deref(), Some("world\n"));
    }

    #[test]
    fn ctrl_c_with_extra_cursors_copies_each_cursor() {
        let (mut h, mut ed) = setup("abc\ndef\nghi\njkl");
        // Primary: multi-line selection; extras: one without selection, one multi-line.
        ed.cursor.set_position(2, 1);
        ed.cursor.sel_anchor = Some((0, 1));
        ed.extra_cursors.push(extra(3, 0));
        let mut multi = extra(3, 2);
        multi.sel_anchor = Some((2, 0));
        ed.extra_cursors.push(multi);
        let out = h.press(&mut ed, Key::C, CTRL);
        // Top to bottom (the order paste distributes in), each selection exact.
        assert_eq!(copied(&out).as_deref(), Some("bc\ndef\ng\nghi\njk\njkl"));

        // A cursor without selection copies its whole line.
        ed.cursor.clear_selection();
        ed.cursor.set_position(1, 0);
        ed.extra_cursors = vec![extra(0, 0)];
        let out = h.press(&mut ed, Key::C, CTRL);
        assert_eq!(copied(&out).as_deref(), Some("abc\ndef"));
    }

    #[test]
    fn copy_and_cut_events_from_winit_hit_the_clipboard() {
        // egui-winit sends Event::Copy / Event::Cut (no Key event) for Ctrl+C / Ctrl+X.
        let (mut h, mut ed) = setup("hello world");
        ed.cursor.set_position(0, 5);
        ed.cursor.sel_anchor = Some((0, 0));
        let out = h.frame(&mut ed, vec![Event::Copy], NONE);
        assert_eq!(copied(&out).as_deref(), Some("hello"));
        assert_eq!(text(&ed), "hello world");

        let out = h.frame(&mut ed, vec![Event::Cut], NONE);
        assert_eq!(copied(&out).as_deref(), Some("hello"));
        assert_eq!(text(&ed), " world");
    }

    #[test]
    fn ctrl_x_cuts_selection_and_is_undoable() {
        let (mut h, mut ed) = setup("hello world");
        ed.cursor.set_position(0, 5);
        ed.cursor.sel_anchor = Some((0, 0));
        let out = h.press(&mut ed, Key::X, CTRL);
        assert_eq!(copied(&out).as_deref(), Some("hello"));
        assert_eq!(text(&ed), " world");
        h.press(&mut ed, Key::Z, CTRL);
        assert_eq!(text(&ed), "hello world");
    }

    #[test]
    fn ctrl_x_without_selection_does_nothing() {
        let (mut h, mut ed) = setup("hello");
        let out = h.press(&mut ed, Key::X, CTRL);
        assert_eq!(copied(&out), None);
        assert_eq!(text(&ed), "hello");
    }

    // ── Save & request flags ────────────────────────────────────────────────

    #[test]
    fn ctrl_s_saves_to_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("main.rs");
        std::fs::write(&path, "").unwrap();
        let (mut h, mut ed) = setup_path("", Some(path.clone()));
        h.type_text(&mut ed, "x");
        assert!(ed.is_modified);
        h.press(&mut ed, Key::S, CTRL);
        assert!(ed.just_saved);
        assert!(!ed.is_modified);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x");
    }

    #[test]
    fn ctrl_s_on_untitled_asks_where_to_save_instead_of_claiming_success() {
        let (mut h, mut ed) = setup_path("", None);
        h.type_text(&mut ed, "x");
        h.press(&mut ed, Key::S, CTRL);
        assert!(!ed.just_saved, "no \"Saved\" toast");
        assert!(ed.save_as_requested);
        assert!(ed.is_modified);
    }

    #[test]
    fn ctrl_s_reports_a_failed_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing_dir").join("f.rs");
        let (mut h, mut ed) = setup_path("", Some(path));
        h.type_text(&mut ed, "x");
        h.press(&mut ed, Key::S, CTRL);
        assert!(!ed.just_saved);
        assert!(ed.save_error.is_some());
        assert!(ed.is_modified);
    }

    #[test]
    fn shortcut_keys_set_request_flags() {
        let (mut h, mut ed) = setup("abc");
        ed.cursor.set_position(0, 2);
        // Ctrl+Space stays on Ctrl on macOS too (Cmd+Space is Spotlight).
        let ctrl = Modifiers {
            command: !MAC,
            ..Modifiers::CTRL
        };
        h.press(&mut ed, Key::Space, ctrl);
        assert!(ed.completion_request_pending);
        assert_eq!(
            (ed.completion_trigger_row, ed.completion_trigger_col),
            (0, 2)
        );
        h.press(&mut ed, Key::F, mods(&[SHIFT, ALT]));
        assert!(ed.format_request_pending);
        assert!(!ed.show_find);
        h.press(&mut ed, Key::F2, NONE);
        assert_eq!(text(&ed), "abc");
        h.press(&mut ed, Key::F, CTRL);
        assert!(ed.show_find);
        assert!(!ed.show_replace);
    }

    #[test]
    fn ctrl_h_opens_find_and_replace() {
        let (mut h, mut ed) = setup("abc");
        h.press(&mut ed, Key::H, CTRL);
        assert!(ed.show_find && ed.show_replace);
        // Render the find bar with the replace row.
        h.idle(&mut ed);
        h.idle(&mut ed);
        assert!(ed.show_find);
    }

    #[test]
    fn escape_clears_extra_cursors_and_selection() {
        let (mut h, mut ed) = setup("abc\ndef");
        ed.cursor.set_position(0, 2);
        ed.cursor.sel_anchor = Some((0, 0));
        ed.extra_cursors.push(extra(1, 1));
        h.press(&mut ed, Key::Escape, NONE);
        assert!(ed.extra_cursors.is_empty());
        assert!(!ed.cursor.has_selection());
    }

    // ── Autocomplete interaction ────────────────────────────────────────────

    fn with_suggestions(ed: &mut Editor, labels: &[&str]) {
        ed.autocomplete.set_lsp_suggestions(
            labels
                .iter()
                .map(|l| autocomplete::Suggestion {
                    label: l.to_string(),
                    ..Default::default()
                })
                .collect(),
        );
    }

    #[test]
    fn enter_confirms_visible_autocomplete() {
        let (mut h, mut ed) = setup("x wo");
        ed.cursor.set_position(0, 4);
        with_suggestions(&mut ed, &["world", "wombat"]);
        h.press(&mut ed, Key::ArrowDown, NONE);
        assert_eq!(ed.autocomplete.selected, 1);
        assert_eq!(ed.cursor.position(), (0, 4), "arrows navigate the popup");
        h.press(&mut ed, Key::ArrowUp, NONE);
        assert_eq!(ed.autocomplete.selected, 0);
        h.press(&mut ed, Key::Enter, NONE);
        assert_eq!(text(&ed), "x world");
        assert_eq!(ed.cursor.position(), (0, 7));
        assert!(!ed.autocomplete.visible);
    }

    #[test]
    fn a_language_server_item_inserts_its_text_and_hands_over_its_import() {
        let (mut h, mut ed) = setup("let m = Has");
        ed.cursor.set_position(0, 11);
        let item =
            |label: &str, insert: Option<&str>, resolve: bool| crate::lsp::client::CompletionItem {
                label: label.into(),
                detail: None,
                kind: "Struct".into(),
                insert_text: insert.map(str::to_string),
                additional_edits: vec![],
                resolve: resolve.then(|| serde_json::json!({"label": label, "data": {}})),
            };
        ed.autocomplete
            .set_lsp_suggestions(vec![autocomplete::Suggestion {
                label: "HashMap".into(),
                lsp: Some(Box::new(item("HashMap", None, true))),
                ..Default::default()
            }]);
        h.press(&mut ed, Key::Enter, NONE);
        assert_eq!(text(&ed), "let m = HashMap");
        let accepted = ed
            .accepted_completion
            .take()
            .expect("its `use` is to be resolved");
        assert_eq!(accepted.label, "HashMap");

        // `push(…)` inserts `push`, and has nothing more to bring.
        let (mut h, mut ed) = setup("v.pu");
        ed.cursor.set_position(0, 4);
        ed.autocomplete
            .set_lsp_suggestions(vec![autocomplete::Suggestion {
                label: "push(…)".into(),
                lsp: Some(Box::new(item("push(…)", Some("push"), false))),
                ..Default::default()
            }]);
        h.press(&mut ed, Key::Enter, NONE);
        assert_eq!(text(&ed), "v.push");
        assert!(ed.accepted_completion.is_none());
    }

    #[test]
    fn tab_confirms_visible_autocomplete() {
        let (mut h, mut ed) = setup("wo");
        ed.cursor.set_position(0, 2);
        with_suggestions(&mut ed, &["wombat"]);
        h.press(&mut ed, Key::Tab, NONE);
        assert_eq!(text(&ed), "wombat");
    }

    #[test]
    fn escape_dismisses_autocomplete_but_keeps_cursors() {
        let (mut h, mut ed) = setup("wo\nwo");
        ed.cursor.set_position(0, 2);
        ed.extra_cursors.push(extra(1, 2));
        with_suggestions(&mut ed, &["wombat"]);
        h.press(&mut ed, Key::Escape, NONE);
        assert!(!ed.autocomplete.visible);
        assert_eq!(ed.extra_cursors.len(), 1);
        assert_eq!(text(&ed), "wo\nwo");
    }

    // ── Find / replace & goto-line dialogs ──────────────────────────────────

    #[test]
    fn find_highlight_survives_case_folding_that_changes_byte_length() {
        // 'İ' (2 bytes) lowercases to "i̇" (3 bytes); the old highlighter sliced the
        // original line with offsets from the lowercased copy and panicked.
        let (mut h, mut ed) = setup("İİİ foo\né foo é foo");
        ed.show_find = true;
        ed.find_query = "FOO".into();
        ed.update_find_matches();
        assert_eq!(ed.find_match_rows(), vec![0, 1]);
        h.idle(&mut ed);
        ed.find_use_regex = true;
        ed.find_query = "f.o|^".into(); // empty matches must be skipped, not loop
        ed.update_find_matches();
        h.idle(&mut ed);
    }

    #[test]
    fn ctrl_f_focuses_find_field_and_enter_repeats_find_next() {
        let (mut h, mut ed) = setup(
            "foo
foo
foo
bar",
        );
        h.idle(&mut ed); // editor takes focus
        h.press(&mut ed, Key::F, CTRL);
        assert!(ed.show_find);
        h.idle(&mut ed); // find bar drawn, field focus requested
        h.idle(&mut ed);

        // Typing goes to the find field, not the buffer.
        h.type_text(&mut ed, "foo");
        assert_eq!(ed.find_query, "foo");
        assert_eq!(
            text(&ed),
            "foo
foo
foo
bar"
        );
        assert_eq!(ed.find_current, 0);

        // Enter steps forward and keeps the field focused, so it can repeat.
        h.press(&mut ed, Key::Enter, NONE);
        h.idle(&mut ed);
        assert_eq!(ed.find_current, 1);
        h.press(&mut ed, Key::Enter, NONE);
        h.idle(&mut ed);
        assert_eq!(ed.find_current, 2);
        h.press(&mut ed, Key::Enter, SHIFT);
        h.idle(&mut ed);
        assert_eq!(ed.find_current, 1, "Shift+Enter goes back");
        assert_eq!(
            text(&ed),
            "foo
foo
foo
bar",
            "Enter never reaches the buffer"
        );
    }

    #[test]
    fn selecting_in_the_editor_with_find_open_lets_ctrl_c_copy_it() {
        let (mut h, mut ed) = setup(&format!("{}hello foo world\nlast", "x\n".repeat(15)));
        h.idle(&mut ed);
        h.press(&mut ed, Key::F, CTRL);
        h.idle(&mut ed);
        h.idle(&mut ed);
        h.type_text(&mut ed, "foo");
        assert_eq!(ed.find_query, "foo");

        // Drag-select "hello" (well below the find bar) while it stays open.
        let p1 = Harness::pos(&ed, 15, 0);
        let p2 = Harness::pos(&ed, 15, 5);
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1), Harness::button(p1, true, NONE)],
            NONE,
        );
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1 + egui::vec2(0.0, 8.0))],
            NONE,
        );
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], NONE);
        h.frame(&mut ed, vec![Harness::button(p2, false, NONE)], NONE);
        assert_eq!(ed.selected_text().as_deref(), Some("hello"));
        assert!(ed.show_find, "the find bar stays open");
        assert!(ed.has_focus, "the editor took the focus");

        let out = h.frame(&mut ed, vec![Event::Copy], NONE);
        assert_eq!(copied(&out).as_deref(), Some("hello"));
        assert_eq!(ed.find_query, "foo");

        // Typing now edits the buffer, not the find field.
        h.type_text(&mut ed, "X");
        assert_eq!(ed.find_query, "foo");
    }

    #[test]
    fn find_bar_renders_matches_and_escape_closes_it() {
        let (mut h, mut ed) = setup("Foo bar\nfoo foo\nnone");
        ed.show_find = true;
        ed.find_query = "foo".into();
        ed.update_find_matches();
        assert_eq!(ed.find_match_rows(), vec![0, 1]);
        h.idle(&mut ed);
        ed.find_use_regex = true;
        ed.find_query = "f.o".into();
        ed.update_find_matches();
        h.idle(&mut ed);
        ed.find_case_sensitive = true;
        ed.update_find_matches();
        assert_eq!(ed.find_match_rows(), vec![1]);
        h.idle(&mut ed);
        ed.find_query = "zzz".into();
        ed.update_find_matches();
        h.idle(&mut ed);

        h.press(&mut ed, Key::Escape, NONE);
        assert!(!ed.show_find);
        assert!(ed.find_query.is_empty());
        assert!(ed.find_matches.is_empty());
    }

    #[test]
    fn goto_line_dialog_captures_typed_input() {
        let content = (0..50)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        ed.extra_cursors.push(extra(5, 0));
        h.press(&mut ed, Key::G, CTRL);
        assert!(ed.show_goto_line);
        h.idle(&mut ed);
        h.idle(&mut ed);
        h.type_text(&mut ed, "40");
        assert_eq!(ed.goto_line_input, "40");
        assert_eq!(
            text(&ed),
            content,
            "typing goes to the dialog, not the buffer"
        );
        assert!(ed.show_goto_line);
    }

    #[test]
    fn goto_line_enter_moves_cursor() {
        let content = (0..50)
            .map(|i| format!("line {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        ed.extra_cursors.push(extra(5, 0));
        h.press(&mut ed, Key::G, CTRL);
        h.idle(&mut ed);
        h.idle(&mut ed);
        h.type_text(&mut ed, "40");
        h.press(&mut ed, Key::Enter, NONE);
        assert!(!ed.show_goto_line);
        assert_eq!(ed.cursor.position(), (39, 0));
        assert!(ed.extra_cursors.is_empty());
        assert_eq!(ed.scroll_offset.y, 39.0 * ed.line_height);
    }

    #[test]
    fn goto_line_escape_closes_without_moving() {
        let (mut h, mut ed) = setup("a\nb\nc");
        ed.cursor.set_position(1, 0);
        ed.show_goto_line = true;
        h.idle(&mut ed);
        h.press(&mut ed, Key::Escape, NONE);
        assert!(!ed.show_goto_line);
        assert_eq!(ed.cursor.position(), (1, 0));
    }

    // ── Mouse interaction ───────────────────────────────────────────────────

    #[test]
    fn click_places_cursor_and_clears_extras() {
        let (mut h, mut ed) = setup("hello world\nsecond line");
        ed.extra_cursors.push(extra(0, 0));
        ed.autocomplete.visible = true;
        h.click(&mut ed, 1, 3, NONE);
        assert_eq!(ed.cursor.position(), (1, 3));
        assert!(ed.extra_cursors.is_empty());
        assert!(!ed.autocomplete.visible);
        // Clicking past the end of a line clamps to the line length.
        h.click(&mut ed, 0, 40, NONE);
        assert_eq!(ed.cursor.position(), (0, 11));
    }

    #[test]
    fn shift_click_extends_selection() {
        let (mut h, mut ed) = setup("hello world");
        ed.cursor.set_position(0, 2);
        h.click(&mut ed, 0, 8, SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 2), (0, 8))));
    }

    #[test]
    fn ctrl_click_requests_go_to_definition() {
        let (mut h, mut ed) = setup("let value = other;");
        h.click(&mut ed, 0, 14, CTRL);
        assert_eq!(ed.go_to_definition_request.as_deref(), Some("other"));
        assert_eq!(ed.cursor.position(), (0, 14));
    }

    #[test]
    fn double_click_selects_word_and_triple_click_selects_line() {
        let (mut h, mut ed) = setup("alpha beta_gamma delta\nnext");
        let p = Harness::pos(&ed, 0, 8);
        h.click_at(&mut ed, p, NONE);
        h.fast_click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 6), (0, 16))));
        assert_eq!(ed.selected_text().as_deref(), Some("beta_gamma"));
        h.fast_click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 0), (1, 0))));

        // Triple click on the last line selects to its end.
        let p = Harness::pos(&ed, 1, 1);
        h.click_at(&mut ed, p, NONE);
        h.fast_click_at(&mut ed, p, NONE);
        h.fast_click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.selection_range(), Some(((1, 0), (1, 4))));
    }

    #[test]
    fn drag_selects_text() {
        let (mut h, mut ed) = setup("hello world\nsecond line");
        let p1 = Harness::pos(&ed, 0, 2);
        // A small vertical wiggle within the same cell starts the drag.
        let mid = p1 + egui::vec2(0.0, 8.0);
        let p2 = Harness::pos(&ed, 1, 4);
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1), Harness::button(p1, true, NONE)],
            NONE,
        );
        h.frame(&mut ed, vec![Event::PointerMoved(mid)], NONE);
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], NONE);
        h.frame(&mut ed, vec![Harness::button(p2, false, NONE)], NONE);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 2), (1, 4))));
        assert_eq!(ed.selected_text().as_deref(), Some("llo world\nseco"));
    }

    #[test]
    fn ctrl_drag_adds_cursor_and_shift_drag_extends() {
        let (mut h, mut ed) = setup("hello world\nsecond line");
        let p1 = Harness::pos(&ed, 1, 2);
        let p2 = Harness::pos(&ed, 1, 6);
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1), Harness::button(p1, true, CTRL)],
            CTRL,
        );
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1 + egui::vec2(0.0, 8.0))],
            CTRL,
        );
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], CTRL);
        h.frame(&mut ed, vec![Harness::button(p2, false, CTRL)], CTRL);
        assert_eq!(ed.extra_cursors.len(), 1);
        assert_eq!(ed.extra_cursors[0].position(), (1, 2));

        let (mut h, mut ed) = setup("hello world\nsecond line");
        ed.cursor.set_position(0, 1);
        let p1 = Harness::pos(&ed, 0, 5);
        let p2 = Harness::pos(&ed, 0, 9);
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1), Harness::button(p1, true, SHIFT)],
            SHIFT,
        );
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], SHIFT);
        h.frame(&mut ed, vec![Harness::button(p2, false, SHIFT)], SHIFT);
        assert_eq!(ed.cursor.selection_range(), Some(((0, 1), (0, 9))));
    }

    #[test]
    fn drag_near_bottom_edge_auto_scrolls() {
        let content = (0..200)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        let p1 = Harness::pos(&ed, 2, 0);
        let p2 = egui::pos2(60.0, 595.0);
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1), Harness::button(p1, true, NONE)],
            NONE,
        );
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], NONE);
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], NONE);
        assert!(ed.scroll_offset.y > 0.0);
        let p3 = egui::pos2(60.0, 2.0);
        for _ in 0..5 {
            h.frame(&mut ed, vec![Event::PointerMoved(p3)], NONE);
        }
        h.frame(&mut ed, vec![Harness::button(p3, false, NONE)], NONE);
        assert_eq!(ed.scroll_offset.y, 0.0);
    }

    #[test]
    fn gutter_click_left_of_fold_markers_requests_a_breakpoint() {
        let (mut h, mut ed) = setup("a\nb\nc\nd");
        h.idle(&mut ed);
        h.click_at(&mut ed, egui::pos2(10.0, 10.0), NONE);
        assert_eq!(ed.breakpoint_toggle_request.take(), Some(0));
        let lh = ed.line_height;
        h.click_at(&mut ed, egui::pos2(10.0, 10.0 + 2.0 * lh), NONE);
        assert_eq!(ed.breakpoint_toggle_request.take(), Some(2));
        // Fold markers, text and the empty space below the last line don't.
        h.click_at(&mut ed, egui::pos2(43.0, 10.0), NONE);
        h.click_at(&mut ed, egui::pos2(120.0, 10.0), NONE);
        h.click_at(&mut ed, egui::pos2(10.0, 10.0 + 20.0 * lh), NONE);
        assert_eq!(ed.breakpoint_toggle_request, None);
    }

    #[test]
    fn clicking_on_the_painted_fold_marker_folds_without_a_breakpoint() {
        let (mut h, mut ed) = setup(
            "fn a() {
    x;
    y;
}
end",
        );
        h.idle(&mut ed);
        // Line numbers on, no blame: the gutter is 50 px wide.
        let marker = egui::pos2(fold_marker_x(50.0), 10.0);
        h.click_at(&mut ed, marker, NONE);
        assert!(ed.folded_lines.contains(&0));
        assert_eq!(ed.breakpoint_toggle_request, None);
        h.idle(&mut ed);
        h.click_at(&mut ed, marker, NONE);
        assert!(ed.folded_lines.is_empty());
    }

    #[test]
    fn gutter_click_toggles_fold() {
        let (mut h, mut ed) = setup("fn a() {\n    x;\n    y;\n}\nend");
        h.idle(&mut ed);
        assert_eq!(ed.fold_regions, vec![(0, 2)]);
        let gutter = egui::pos2(43.0, 10.0);
        h.click_at(&mut ed, gutter, NONE);
        assert!(ed.folded_lines.contains(&0));
        // Rendering with a folded region still works.
        h.idle(&mut ed);
        h.click_at(&mut ed, gutter, NONE);
        assert!(!ed.folded_lines.contains(&0));
        // Non-foldable rows can't be folded.
        h.click_at(&mut ed, egui::pos2(43.0, 70.0), NONE);
        assert!(ed.folded_lines.is_empty());
    }

    #[test]
    fn mouse_wheel_scrolls_vertically_and_shift_wheel_horizontally() {
        let long_line = "x".repeat(400);
        let mut content = vec![long_line];
        content.extend((0..200).map(|i| format!("l{i}")));
        let (mut h, mut ed) = setup(&content.join("\n"));
        let p = egui::pos2(300.0, 300.0);
        h.hover(&mut ed, p, NONE);
        let wheel = |m: Modifiers| Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            delta: egui::vec2(0.0, -200.0),
            modifiers: m,
        };
        h.frame(&mut ed, vec![Event::PointerMoved(p), wheel(NONE)], NONE);
        for _ in 0..30 {
            h.frame(&mut ed, vec![Event::PointerMoved(p)], NONE);
        }
        assert!(ed.scroll_offset.y > 0.0);
        h.frame(&mut ed, vec![Event::PointerMoved(p), wheel(SHIFT)], SHIFT);
        for _ in 0..30 {
            h.frame(&mut ed, vec![Event::PointerMoved(p)], SHIFT);
        }
        assert!(ed.scroll_offset.x > 0.0);
    }

    #[test]
    fn a_click_far_along_a_line_lands_under_the_pointer() {
        let line = "a".repeat(120);
        let (mut h, mut ed) = setup(&line);
        // Column 80 in view: the minimap would cover it (a frame without it
        // first: the click hits the widgets of the last frame).
        h.config.editor.show_minimap = false;
        h.idle(&mut ed);
        let font = egui::FontId::monospace(h.config.font.size);
        // Where column 80 is painted: the width of the 80 chars before it, as
        // laid out (not a multiple of a measured char width).
        let painted = h.ctx.fonts_mut(|f| {
            f.layout_no_wrap(line[..80].into(), font, egui::Color32::WHITE)
                .size()
                .x
        });
        let y = ed.line_height * 0.5;
        h.click_at(&mut ed, egui::pos2(50.0 + painted + 1.0, y), NONE);
        assert_eq!(ed.cursor.position(), (0, 80));
    }

    #[test]
    fn end_and_home_scroll_a_long_line_to_the_caret() {
        let (mut h, mut ed) = setup(&"abcdefghij".repeat(100));
        h.press(&mut ed, Key::End, NONE);
        h.idle(&mut ed);
        assert_eq!(ed.cursor.position(), (0, 1000));
        // The caret is painted inside the text area, left of the minimap.
        let caret_x = 1000.0 * ed.char_width - ed.scroll_offset.x;
        assert!(caret_x > 0.0 && caret_x < 800.0 - 50.0 - 80.0 - 12.0);
        h.press(&mut ed, Key::Home, NONE);
        h.idle(&mut ed);
        assert_eq!(ed.scroll_offset.x, 0.0);
    }

    #[test]
    fn arrow_down_past_the_bottom_scrolls_the_view() {
        let content = (0..200)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        for _ in 0..60 {
            h.press(&mut ed, Key::ArrowDown, NONE);
        }
        h.idle(&mut ed);
        assert_eq!(ed.cursor.position().0, 60);
        assert_eq!(ed.scroll_offset.y, 61.0 * ed.line_height - 600.0);
    }

    #[test]
    fn caret_and_selection_follow_the_text_when_scrolled_horizontally() {
        let (mut h, mut ed) = setup(&"abcdefghij".repeat(30));
        let selection = crate::ui::theme::Palette::from_theme(&h.config.theme).selection;
        ed.scroll_offset.x = 80.0;
        ed.cursor.sel_anchor = Some((0, 20));
        ed.cursor.set_position(0, 30);
        ed.cursor_blink_epoch = std::time::Instant::now();
        let out = h.idle(&mut ed);
        // (caret x, selection left x, text left x) as painted.
        let mut found = (None, None, None);
        fn walk(
            s: &egui::Shape,
            sel: egui::Color32,
            f: &mut (Option<f32>, Option<f32>, Option<f32>),
        ) {
            match s {
                egui::Shape::LineSegment { points, stroke }
                    if stroke.width == 2.0 && points[0].x == points[1].x =>
                {
                    f.0.get_or_insert(points[0].x);
                }
                egui::Shape::Rect(r) if r.fill == sel => {
                    f.1.get_or_insert(r.rect.min.x);
                }
                egui::Shape::Text(t) if t.galley.text().starts_with("abcdefghij") => {
                    f.2.get_or_insert(t.pos.x);
                }
                egui::Shape::Vec(v) => v.iter().for_each(|x| walk(x, sel, f)),
                _ => {}
            }
        }
        for cs in &out.shapes {
            walk(&cs.shape, selection, &mut found);
        }
        let (Some(caret), Some(sel_left), Some(text_left)) = found else {
            panic!("caret, selection and text should be painted: {found:?}");
        };
        let cw = ed.char_width;
        assert!(
            (caret - (text_left + 30.0 * cw)).abs() < 0.5,
            "caret {caret}, text {text_left}"
        );
        assert!(
            (sel_left - (text_left + 20.0 * cw)).abs() < 0.5,
            "selection {sel_left}, text {text_left}"
        );
    }

    // ── Hover, diagnostics & rendering state ────────────────────────────────

    #[test]
    fn ctrl_hover_computes_word_bounds() {
        let (mut h, mut ed) = setup("let some_name = 1;");
        let p = Harness::pos(&ed, 0, 6);
        h.hover(&mut ed, p, CTRL);
        assert_eq!(ed.ctrl_hover_word_bounds, Some((0, 4, 13)));
        h.hover_at(&mut ed, 0, 3, CTRL);
        assert_eq!(ed.ctrl_hover_word_bounds, None);
        h.hover(&mut ed, p, NONE);
        assert_eq!(ed.ctrl_hover_word_bounds, None);
    }

    /// Ctrl+Shift+F belongs to the workspace search (handled by the app): the
    /// editor neither formats nor opens its find bar. Shift+Alt+F formats.
    #[test]
    fn ctrl_shift_f_is_search_and_shift_alt_f_formats() {
        let (mut h, mut ed) = setup("x");
        h.idle(&mut ed);
        h.press(&mut ed, Key::F, mods(&[CTRL, SHIFT]));
        assert!(!ed.format_request_pending, "no format on Ctrl+Shift+F");
        assert!(!ed.show_find, "no find bar on Ctrl+Shift+F");
        h.press(&mut ed, Key::F, mods(&[SHIFT, ALT]));
        assert!(ed.format_request_pending);
    }

    /// An unresolved word (no LSP answer, nothing in the buffer) is looked up
    /// once per hover, not again on every frame while the mouse rests on it.
    #[test]
    fn unresolved_hover_is_attempted_once() {
        let (mut h, mut ed) = setup("let x = String::new();");
        let p = Harness::pos(&ed, 0, 10);
        h.hover(&mut ed, p, NONE);
        ed.hover_start = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        h.hover(&mut ed, p, NONE);
        assert!(ed.hover_lsp_request_pending, "first attempt fires");
        assert!(ed.hover_signature.is_none());
        // No LSP: the app clears the flag on the next frame.
        ed.hover_lsp_request_pending = false;
        h.hover(&mut ed, p, NONE);
        assert!(
            !ed.hover_lsp_request_pending,
            "no second attempt for the same hover"
        );
    }

    #[test]
    fn hovering_a_word_resolves_signature_from_buffer() {
        let (mut h, mut ed) = setup("fn foo(a: i32) -> i32 {}\nfoo(1);");
        let p = Harness::pos(&ed, 1, 1);
        h.hover(&mut ed, p, NONE);
        assert_eq!(ed.hovered_word(), Some("foo"));
        assert!(!ed.hover_lsp_request_pending, "timer has not fired yet");
        // Pretend the hover timer elapsed.
        ed.hover_start = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        h.hover(&mut ed, p, NONE);
        assert!(ed.hover_lsp_request_pending);
        assert_eq!((ed.hover_row, ed.hover_col), (1, 1));
        let sig = ed
            .hover_signature
            .clone()
            .expect("regex fallback signature");
        assert!(sig.contains("fn foo(a: i32)"), "{sig}");
        // Render the popup.
        h.hover(&mut ed, p, NONE);

        // LSP response overrides the regex result.
        h.lsp_hover = Some("lsp signature".into());
        h.hover(&mut ed, p, NONE);
        assert_eq!(ed.hover_signature.as_deref(), Some("lsp signature"));
        assert!(!ed.hover_lsp_request_pending);
    }

    #[test]
    fn hover_moves_to_empty_space_and_leaves_editor() {
        let (mut h, mut ed) = setup("word   \nx");
        h.hover_at(&mut ed, 0, 1, NONE);
        assert_eq!(ed.hovered_word(), Some("word"));
        // Empty space without a resolved signature clears the hover immediately.
        h.hover_at(&mut ed, 0, 6, NONE);
        assert_eq!(ed.hovered_word(), None);

        // With a signature shown, leaving starts a grace period instead.
        h.hover_at(&mut ed, 0, 1, NONE);
        ed.hover_signature = Some("sig".into());
        h.hover_at(&mut ed, 0, 6, NONE);
        assert!(ed.hover_leave_instant.is_some());
        assert_eq!(ed.hovered_word(), Some("word"));
        // Back on the same word cancels the dismissal.
        h.hover_at(&mut ed, 0, 1, NONE);
        assert!(ed.hover_leave_instant.is_none());

        // Leaving the editor entirely with no signature clears it.
        ed.hover_signature = None;
        h.leave(&mut ed);
        assert_eq!(ed.hovered_word(), None);
        // ... and with a signature starts the grace period.
        h.hover_at(&mut ed, 0, 1, NONE);
        ed.hover_signature = Some("sig".into());
        h.leave(&mut ed);
        assert!(ed.hover_leave_instant.is_some());
    }

    #[test]
    fn hover_grace_period_expiry_clears_popup() {
        let (mut h, mut ed) = setup("word");
        ed.hover_word = Some("word".into());
        ed.hover_signature = Some("sig".into());
        ed.hover_leave_instant =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        h.idle(&mut ed);
        assert!(ed.hover_word.is_none());
        assert!(ed.hover_signature.is_none());
        assert!(ed.hover_leave_instant.is_none());
    }

    #[test]
    fn hovering_a_diagnostic_sets_its_message() {
        let (mut h, mut ed) = setup("let bad = 1;\nok");
        ed.diagnostics = vec![
            crate::lsp::client::Diagnostic {
                message: "unused variable".into(),
                line: 0,
                col: 4,
                end_col: 7,
                severity: crate::lsp::client::DiagSeverity::Warning,
            },
            crate::lsp::client::Diagnostic {
                message: "point".into(),
                line: 1,
                col: 0,
                end_col: 0,
                severity: crate::lsp::client::DiagSeverity::Error,
            },
        ];
        h.hover_at(&mut ed, 0, 5, NONE);
        assert_eq!(ed.diag_hover_msg.as_deref(), Some("unused variable"));
        assert!(matches!(
            ed.diag_hover_severity,
            crate::lsp::client::DiagSeverity::Warning
        ));
        // Render the tooltip.
        h.hover_at(&mut ed, 0, 5, NONE);
        h.hover_at(&mut ed, 0, 10, NONE);
        assert_eq!(ed.diag_hover_msg, None);
        h.hover_at(&mut ed, 0, 5, NONE);
        h.leave(&mut ed);
        assert_eq!(ed.diag_hover_msg, None);
    }

    #[test]
    fn scroll_to_cursor_brings_cursor_into_view() {
        let content = (0..200)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        ed.cursor.set_position(150, 0);
        ed.scroll_to_cursor = true;
        h.idle(&mut ed);
        assert!(!ed.scroll_to_cursor);
        assert_eq!(ed.scroll_offset.y, 151.0 * ed.line_height - 600.0);
        ed.cursor.set_position(10, 0);
        ed.scroll_to_cursor = true;
        h.idle(&mut ed);
        assert_eq!(ed.scroll_offset.y, 10.0 * ed.line_height);
    }

    #[test]
    fn page_down_and_up_move_the_caret_and_the_view_by_a_page() {
        let content = (0..200)
            .map(|i| format!("line{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        ed.cursor.set_position(0, 2);
        // 600px view: the rows that fit, minus one kept for context.
        let page = (600.0 / ed.line_height) as usize - 1;

        h.press(&mut ed, Key::PageDown, NONE);
        assert_eq!(ed.cursor.position(), (page, 2));
        assert_eq!(ed.scroll_offset.y, page as f32 * ed.line_height);
        assert!(!ed.cursor.has_selection());

        h.press(&mut ed, Key::PageDown, SHIFT);
        assert_eq!(ed.cursor.position(), (2 * page, 2));
        assert_eq!(ed.cursor.sel_anchor, Some((page, 2)));

        h.press(&mut ed, Key::PageUp, NONE);
        assert_eq!(ed.cursor.position(), (page, 2));
        assert!(!ed.cursor.has_selection());
        assert_eq!(ed.scroll_offset.y, page as f32 * ed.line_height);

        // Less than a page left: the caret lands on the first char.
        h.press(&mut ed, Key::PageUp, NONE);
        h.press(&mut ed, Key::PageUp, NONE);
        assert_eq!(ed.cursor.position(), (0, 0));
        assert_eq!(ed.scroll_offset.y, 0.0);

        // ...or on the last one, and the view stops at the end of the file.
        for _ in 0..20 {
            h.press(&mut ed, Key::PageDown, NONE);
        }
        assert_eq!(ed.cursor.position(), (199, 7));
        assert_eq!(ed.scroll_offset.y, 201.0 * ed.line_height - 600.0);
    }

    // ── Word wrap ───────────────────────────────────────────────────────────

    fn setup_wrapped(content: &str) -> (Harness, Editor) {
        let mut h = Harness::new();
        h.config.editor.word_wrap = true;
        let mut ed = Editor::new();
        ed.set_content(content.to_string(), None);
        h.idle(&mut ed);
        (h, ed)
    }

    /// Screen position of visual row `vrow`, column `vcol` within that row.
    fn wrap_pos(ed: &Editor, vrow: usize, vcol: usize) -> egui::Pos2 {
        egui::pos2(
            50.0 + vcol as f32 * ed.char_width + ed.char_width * 0.2,
            vrow as f32 * ed.line_height + ed.line_height * 0.5,
        )
    }

    fn wrap_starts_of(ed: &Editor, row: usize) -> Vec<usize> {
        let chars: Vec<char> = ed.buffer.line(row).chars().collect();
        wrap::wrap_starts(&chars, ed.wrap.cols)
    }

    fn painted_texts(out: &egui::FullOutput) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut texts);
        }
        texts
    }

    #[test]
    fn word_wrap_splits_long_lines_into_visual_rows() {
        let long = "word ".repeat(60);
        let (mut h, mut ed) = setup_wrapped(&format!("{long}\nnext"));
        assert!(ed.wrap.active());
        let cols = ed.wrap.cols;
        assert!(cols > 10 && cols < 300, "{cols}");
        let starts = wrap_starts_of(&ed, 0);
        assert!(starts.len() > 2, "{starts:?}");
        assert_eq!(ed.wrap.rows(0), starts.len());
        assert_eq!(ed.wrap.line_top(1), starts.len());
        assert_eq!(ed.visual_pos(0, starts[1] + 2), (1, 2));
        assert_eq!(ed.visual_pos(1, 3), (starts.len(), 3));

        // Typing re-wraps; turning wrap off restores one row per line.
        ed.cursor.set_position(1, 4);
        h.type_text(&mut ed, &" more".repeat(40));
        assert!(ed.wrap.rows(1) > 1);
        h.config.editor.word_wrap = false;
        h.idle(&mut ed);
        assert!(!ed.wrap.active());
        assert_eq!(ed.visual_pos(1, 2), (1, 2));
    }

    #[test]
    fn word_wrap_paints_each_row_and_one_line_number_per_line() {
        let long = "word ".repeat(60);
        let (mut h, mut ed) = setup_wrapped(&format!("{long}\nnext"));
        let out = h.idle(&mut ed);
        let texts = painted_texts(&out);
        let rows = ed.wrap.rows(0);
        // One galley per visual row of line 0, each holding that row's text.
        let starts = wrap_starts_of(&ed, 0);
        let chars: Vec<char> = long.chars().collect();
        for (i, &s) in starts.iter().enumerate() {
            let e = starts.get(i + 1).copied().unwrap_or(chars.len());
            let row: String = chars[s..e].iter().collect();
            assert!(texts.contains(&row), "row {i} {row:?} missing");
        }
        assert!(rows > 1);
        assert_eq!(texts.iter().filter(|t| *t == "1").count(), 1, "{texts:?}");
        assert_eq!(texts.iter().filter(|t| *t == "2").count(), 1, "{texts:?}");
        assert!(texts.contains(&"next".to_string()));
    }

    #[test]
    fn word_wrap_click_and_drag_map_visual_rows_to_buffer_positions() {
        let long = "word ".repeat(60);
        let (mut h, mut ed) = setup_wrapped(&format!("{long}\nnext line"));
        let starts = wrap_starts_of(&ed, 0);

        let p = wrap_pos(&ed, 1, 3);
        h.click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.position(), (0, starts[1] + 3));

        // Past the end of a wrapped row the caret stays on that row.
        let p = wrap_pos(&ed, 1, ed.wrap.cols + 1);
        h.click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.position(), (0, starts[2] - 1));

        // The row after the wrapped line belongs to the next logical line.
        let p = wrap_pos(&ed, starts.len(), 2);
        h.click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.position(), (1, 2));

        // Below the document: last line.
        let p = wrap_pos(&ed, starts.len() + 10, 1);
        h.click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.position(), (1, 1));

        // Dragging across visual rows selects the text between them.
        let p1 = wrap_pos(&ed, 0, 2);
        let mid = p1 + egui::vec2(0.0, 8.0);
        let p2 = wrap_pos(&ed, 2, 1);
        h.time += 1.0;
        h.frame(
            &mut ed,
            vec![Event::PointerMoved(p1), Harness::button(p1, true, NONE)],
            NONE,
        );
        h.frame(&mut ed, vec![Event::PointerMoved(mid)], NONE);
        h.frame(&mut ed, vec![Event::PointerMoved(p2)], NONE);
        h.frame(&mut ed, vec![Harness::button(p2, false, NONE)], NONE);
        assert_eq!(
            ed.cursor.selection_range(),
            Some(((0, 2), (0, starts[2] + 1)))
        );
    }

    #[test]
    fn word_wrap_arrow_up_down_move_by_visual_row() {
        let long = "word ".repeat(60);
        let (mut h, mut ed) = setup_wrapped(&format!("{long}\nnext line"));
        let starts = wrap_starts_of(&ed, 0);
        ed.cursor.set_position(0, 3);
        ed.extra_cursors.push(extra(1, 1));
        h.press(&mut ed, Key::ArrowDown, NONE);
        assert_eq!(ed.cursor.position(), (0, starts[1] + 3));
        assert_eq!(ed.extra_cursors[0].position(), (1, 1), "no row below");
        h.press(&mut ed, Key::ArrowDown, SHIFT);
        assert_eq!(ed.cursor.position(), (0, starts[2] + 3));
        assert_eq!(ed.cursor.sel_anchor, Some((0, starts[1] + 3)));
        h.press(&mut ed, Key::ArrowUp, SHIFT);
        h.press(&mut ed, Key::ArrowUp, NONE);
        assert_eq!(ed.cursor.position(), (0, 3));
        assert!(!ed.cursor.has_selection());

        // Without wrap, Up/Down still move by logical line.
        h.config.editor.word_wrap = false;
        h.idle(&mut ed);
        ed.extra_cursors.clear();
        h.press(&mut ed, Key::ArrowDown, NONE);
        assert_eq!(ed.cursor.position(), (1, 3));
    }

    #[test]
    fn word_wrap_scrolls_by_visual_rows_and_never_horizontally() {
        let long = "word ".repeat(60);
        let content = vec![long.as_str(); 100].join("\n");
        let (mut h, mut ed) = setup_wrapped(&content);
        let rows = ed.wrap.rows(0);
        assert!(rows > 1);
        assert_eq!(ed.wrap.total_rows(), rows * 100);

        ed.cursor.set_position(50, 0);
        ed.scroll_to_cursor = true;
        h.idle(&mut ed);
        let lh = ed.line_height;
        assert_eq!(ed.scroll_offset.y, (50 * rows + 1) as f32 * lh - 600.0);

        // A cursor on a later visual row of the line scrolls further.
        let starts = wrap_starts_of(&ed, 60);
        ed.cursor.set_position(60, starts[rows - 1]);
        ed.scroll_to_cursor = true;
        h.idle(&mut ed);
        assert_eq!(ed.scroll_offset.y, (61 * rows) as f32 * lh - 600.0);

        // Shift+wheel is a no-op horizontally.
        let p = egui::pos2(300.0, 300.0);
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            delta: egui::vec2(0.0, -200.0),
            modifiers: SHIFT,
        };
        h.frame(&mut ed, vec![Event::PointerMoved(p), wheel], SHIFT);
        for _ in 0..30 {
            h.frame(&mut ed, vec![Event::PointerMoved(p)], SHIFT);
        }
        assert_eq!(ed.scroll_offset.x, 0.0);

        // Scrolling to the bottom reaches the last visual row (rows > lines).
        ed.scroll_offset.y = 1.0e9;
        h.hover(&mut ed, p, NONE);
        h.frame(
            &mut ed,
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                delta: egui::vec2(0.0, -1.0),
                modifiers: NONE,
            }],
            NONE,
        );
        assert!(ed.scroll_offset.y > 100.0 * lh, "{}", ed.scroll_offset.y);
    }

    #[test]
    fn word_wrap_renders_decorations_folds_and_minimap_without_panicking() {
        let long = "let value = call(alpha, beta) + other_function(gamma); ".repeat(6);
        let content = format!("fn main() {{\n    {long}\n    x\n}}\n{long}");
        let (mut h, mut ed) = setup_path(&content, Some(PathBuf::from("main.rs")));
        h.config.editor.word_wrap = true;
        ed.cursor.set_position(1, 120);
        ed.cursor.sel_anchor = Some((1, 30));
        ed.extra_cursors.push(extra(4, 200));
        ed.diagnostics.push(crate::lsp::client::Diagnostic {
            message: "m".into(),
            line: 1,
            col: 50,
            end_col: 150,
            severity: crate::lsp::client::DiagSeverity::Error,
        });
        ed.ctrl_hover_word_bounds = Some((1, 60, 70));
        ed.signature_help_text = Some("fn call(a, b)".into());
        h.idle(&mut ed);
        ed.find_query = "beta".into();
        ed.update_find_matches();
        ed.cursor.clear_selection();
        ed.cursor.set_position(1, 21); // inside `call(`
        h.idle(&mut ed);
        assert!(!ed.find_matches.is_empty());
        assert!(ed.bracket_match.is_some());
        // Folding the block keeps the layout and painting consistent.
        ed.folded_lines.insert(0);
        h.idle(&mut ed);
        let p = wrap_pos(&ed, ed.wrap.line_top(4) + 1, 0);
        h.click_at(&mut ed, p, NONE);
        assert_eq!(ed.cursor.row, 4);
        // Without minimap / line numbers the rows widen and still lay out.
        let cols = ed.wrap.cols;
        h.config.editor.show_minimap = false;
        h.config.editor.line_numbers = false;
        h.idle(&mut ed);
        assert!(ed.wrap.cols > cols);
    }

    #[test]
    fn frame_updates_bracket_match_folds_word_occurrences_and_minimap() {
        let (mut h, mut ed) = setup_path(
            "fn main() {\n    let foo = 1;\n    foo + foo;\n}\n",
            Some(PathBuf::from("main.rs")),
        );
        ed.cursor.set_position(0, 7); // just after '('
        h.idle(&mut ed);
        assert!(ed.bracket_match.is_some());
        assert_eq!(ed.fold_regions, vec![(0, 2)]);
        assert_eq!(ed.minimap_lines_version, ed.content_version);
        assert!(!ed.minimap_lines.is_empty());

        // Selecting a word highlights all its occurrences.
        ed.cursor.set_position(1, 11);
        ed.cursor.sel_anchor = Some((1, 8));
        h.idle(&mut ed);
        let foo = vec![(1, 8, 11), (2, 4, 7), (2, 10, 13)];
        assert_eq!(ed.word_occurrences, foo);
    }

    #[test]
    fn clicking_a_variable_highlights_its_uses() {
        let (mut h, mut ed) = setup("let foo = 1;\nfoo + food;\nx = foo");
        let foo = vec![(0, 4, 7), (1, 0, 3), (2, 4, 7)];

        // Caret inside the word, or right after it.
        h.click(&mut ed, 1, 1, NONE);
        assert_eq!(ed.cursor.position(), (1, 1));
        assert_eq!(ed.word_occurrences, foo, "`food` is another word");
        ed.cursor.set_position(2, 7);
        h.idle(&mut ed);
        assert_eq!(ed.word_occurrences, foo);

        // Single-letter names count; numbers, spaces and punctuation do not.
        ed.cursor.set_position(2, 0);
        h.idle(&mut ed);
        assert_eq!(ed.word_occurrences, vec![(2, 0, 1)]);
        ed.cursor.set_position(0, 10);
        h.idle(&mut ed);
        assert!(ed.word_occurrences.is_empty(), "on `1`");
        ed.cursor.set_position(1, 4);
        h.idle(&mut ed);
        assert!(ed.word_occurrences.is_empty(), "between `+` and a space");

        // Editing keeps the highlights in step with the text.
        ed.cursor.set_position(0, 4);
        h.type_text(&mut ed, "a");
        assert_eq!(ed.word_occurrences, vec![(0, 4, 8)]);
    }

    #[test]
    fn word_highlights_follow_scrolling() {
        let content = (0..200)
            .map(|i| {
                if i % 50 == 0 {
                    "foo".to_string()
                } else {
                    format!("x{i}")
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&content);
        h.idle(&mut ed);
        assert_eq!(ed.word_occurrences, vec![(0, 0, 3)]);
        // Same word, same text: lines scrolled into view get highlighted too.
        ed.scroll_offset.y = 140.0 * ed.line_height;
        h.idle(&mut ed);
        assert_eq!(ed.word_occurrences, vec![(150, 0, 3)]);
    }

    #[test]
    fn inline_blame_shows_on_the_caret_line_once_it_matches_the_text() {
        let (_h, mut ed) = setup_path("a\nb\n", Some(PathBuf::from("main.rs")));
        let config = crate::config::Config::default();
        ed.blame_data = vec![
            crate::git::BlameEntry {
                author: "Alice".into(),
                summary: "Add a".into(),
                committed: true,
                line: 0,
                ..Default::default()
            },
            crate::git::BlameEntry {
                line: 1,
                ..Default::default()
            },
        ];
        assert_eq!(
            ed.inline_blame_text(0, &config),
            None,
            "not this file's yet"
        );
        ed.blame_path = ed.current_path.clone();
        ed.blame_version = ed.content_version;
        let text = ed.inline_blame_text(0, &config).unwrap();
        assert!(
            text.starts_with("Alice, ") && text.ends_with(" • Add a"),
            "{text}"
        );
        assert_eq!(
            ed.inline_blame_text(1, &config),
            None,
            "not the caret's line"
        );
        ed.cursor.set_position(1, 0);
        assert_eq!(
            ed.inline_blame_text(1, &config).as_deref(),
            Some("You • Uncommitted changes")
        );
        // Edited since: the lines may have moved.
        ed.blame_version -= 1;
        assert_eq!(ed.inline_blame_text(1, &config), None);
        ed.blame_version += 1;
        let mut off = config.clone();
        off.editor.inline_blame = false;
        assert_eq!(ed.inline_blame_text(1, &off), None);
    }

    #[test]
    fn renders_gutter_decorations_and_tooltips() {
        let (mut h, mut ed) = setup_path(
            "fn main() {\n    call(a, b);\n\tx\n}\n",
            Some(PathBuf::from("main.rs")),
        );
        ed.show_blame = true;
        ed.blame_data = vec![
            crate::git::BlameEntry {
                commit_short: "abc1234".into(),
                // Cut after 8 characters, inside a multi-byte one.
                author: "Jérémie Lévêque".into(),
                line: 0,
                committed: true,
                ..Default::default()
            },
            crate::git::BlameEntry {
                commit_short: "def5678".into(),
                author: "Bo".into(),
                line: 1,
                committed: true,
                ..Default::default()
            },
            crate::git::BlameEntry {
                line: 2,
                ..Default::default()
            },
        ];
        ed.blame_path = ed.current_path.clone();
        ed.blame_version = ed.content_version;
        ed.line_diff = vec![diff::DIFF_ADDED, diff::DIFF_MODIFIED, DIFF_UNCHANGED];
        h.breakpoints.insert(1);
        let sevs = [
            crate::lsp::client::DiagSeverity::Error,
            crate::lsp::client::DiagSeverity::Warning,
            crate::lsp::client::DiagSeverity::Info,
            crate::lsp::client::DiagSeverity::Hint,
        ];
        ed.diagnostics = sevs
            .iter()
            .map(|s| crate::lsp::client::Diagnostic {
                message: "msg".into(),
                line: 1,
                col: 4,
                end_col: 8,
                severity: s.clone(),
            })
            .collect();
        ed.cursor.set_position(1, 5);
        ed.extra_cursors.push(extra(2, 1));
        let mut sel = extra(3, 1);
        sel.sel_anchor = Some((2, 0));
        ed.extra_cursors.push(sel);
        ed.signature_help_text = Some("fn call(a: i32, b: i32)".into());
        ed.diag_hover_msg = Some("an error".into());
        ed.hover_signature =
            Some("```rust\nfn call(a: i32)\n```\n---\nSome **docs** with `code`.\n\nMore.".into());
        ed.hover_word = Some("call".into());
        ed.hover_tooltip_anchor = Some(egui::pos2(100.0, 590.0));
        ed.ctrl_hover_word_bounds = Some((1, 4, 8));
        h.idle(&mut ed);
        h.idle(&mut ed);
        // Line numbers off + highlight off + no minimap also render.
        h.config.editor.line_numbers = false;
        h.config.editor.highlight_current_line = false;
        h.config.editor.show_minimap = false;
        ed.folded_lines.insert(0);
        h.idle(&mut ed);
        assert_eq!(
            ed.signature_help_text.as_deref(),
            Some("fn call(a: i32, b: i32)")
        );
        assert_eq!(ed.diag_hover_msg, None, "cleared while the pointer is away");
    }

    #[test]
    fn large_files_use_debounced_or_viewport_highlighting() {
        let mid = (0..2500)
            .map(|i| format!("let v{i} = {i};"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&mid);
        // First frame records the pending version and defers tokenization.
        assert_eq!(ed.hl_pending_version, ed.content_version);
        assert!(ed.hl_pending_at.is_some());
        ed.hl_pending_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        h.idle(&mut ed);
        assert!(!ed.highlighter.needs_update(ed.content_version));

        let big = (0..4100)
            .map(|i| format!("x{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (mut h, mut ed) = setup(&big);
        assert!(!ed.highlighter.viewport_stale(ed.content_version, 0, 30));
        ed.cursor.set_position(4000, 0);
        ed.scroll_to_cursor = true;
        h.idle(&mut ed);
        h.idle(&mut ed);
        assert!(!ed
            .highlighter
            .viewport_stale(ed.content_version, 3980, 4001));
    }

    #[test]
    fn secondary_click_opens_context_menu_without_editing() {
        let (mut h, mut ed) = setup("hello");
        let p = Harness::pos(&ed, 0, 2);
        let btn = |pressed| Event::PointerButton {
            pos: p,
            button: PointerButton::Secondary,
            pressed,
            modifiers: NONE,
        };
        h.frame(&mut ed, vec![Event::PointerMoved(p), btn(true)], NONE);
        h.frame(&mut ed, vec![btn(false)], NONE);
        h.idle(&mut ed);
        assert_eq!(text(&ed), "hello");
    }

    #[test]
    fn large_documents_switch_the_heavy_features_off() {
        let mut ed = Editor::new();
        ed.set_content(
            "a
"
            .repeat(10),
            Some(PathBuf::from("small.txt")),
        );
        assert!(!ed.large_file);
        ed.set_content(
            "x
"
            .repeat(LARGE_FILE_LINES + 1),
            Some(PathBuf::from("big.txt")),
        );
        assert!(ed.large_file);
        ed.refresh_line_diff();
        assert!(ed.line_diff.is_empty(), "no git diff for a large file");
        let mut h = Harness::new();
        h.frame(&mut ed, vec![], Modifiers::NONE);
        assert!(ed.fold_regions.is_empty() && ed.minimap_lines.is_empty());
        ed.set_content(
            "y
"
            .repeat(10),
            None,
        );
        assert!(!ed.large_file, "reset by the next document");
    }

    #[test]
    fn long_lines_are_measured_as_monospace_and_not_tokenized() {
        let long = "a".repeat(LONG_LINE_BYTES + 1);
        let h = Harness::new();
        let font = egui::FontId::monospace(14.0);
        let mut width = 0.0;
        let _ = h.ctx.run_test(Default::default(), |ctx| {
            egui::CentralPanel::default().show_ctx(ctx, |ui| {
                width = prefix_width(ui, &long, 10, &font, 7.0);
            });
        });
        assert_eq!(width, 70.0);

        // A huge minified line: rendered, cursor at its end, without hanging.
        let mut ed = Editor::new();
        let line = format!("{{{}}}", "\"k\":1,".repeat(MAX_TOKENIZED_LINE_CHARS));
        ed.set_content(line.clone(), Some(PathBuf::from("min.json")));
        ed.cursor.set_position(0, line.chars().count());
        let mut h = Harness::new();
        h.frame(&mut ed, vec![], Modifiers::NONE);
        h.frame(&mut ed, vec![Event::Text("x".into())], Modifiers::NONE);
        assert!(ed.buffer.line(0).ends_with("}x"));
    }

    // ── Syntax colors on the light palette ─────────────────────────────────

    /// Tokenizes `.fk` lines word by word, cycling through every token kind.
    struct EveryKind;

    impl crate::plugin::Plugin for EveryKind {
        fn name(&self) -> &str {
            "every-kind"
        }
        fn tokenize_line(&self, lang: &str, line: &str) -> Option<Vec<highlight::Token>> {
            (lang == "fk").then(|| {
                line.split_inclusive(' ')
                    .zip(highlight::TokenKind::ALL.iter().cycle())
                    .map(|(text, &kind)| highlight::Token {
                        text: text.to_string(),
                        kind,
                    })
                    .collect()
            })
        }
    }

    /// The colors of the painted texts that `keep` accepts.
    fn text_colors(out: &egui::FullOutput, keep: impl Fn(&str) -> bool) -> Vec<egui::Color32> {
        fn walk(shape: &egui::Shape, keep: &dyn Fn(&str) -> bool, out: &mut Vec<egui::Color32>) {
            match shape {
                egui::Shape::Text(t) if keep(t.galley.text()) => {
                    out.extend(t.galley.job.sections.iter().map(|s| s.format.color))
                }
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, keep, out)),
                _ => {}
            }
        }
        let mut colors = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &keep, &mut colors);
        }
        colors
    }

    /// The colors of the text painted for (parts of) `line`.
    fn line_colors(out: &egui::FullOutput, line: &str) -> Vec<egui::Color32> {
        text_colors(out, |t| !t.is_empty() && line.contains(t))
    }

    /// Paints `line` with the light Unicorns palette (wrapped or not) and
    /// checks every token of it reads (4.5:1) on the editor background.
    fn assert_line_reads_on_light(line: &str, wrap: bool) {
        let palette =
            crate::ui::theme::Palette::from_ui(unicorns_ui::Palette::family(egui::Theme::Light));
        let mut h = Harness::new();
        h.palette = Some(palette);
        h.config.editor.word_wrap = wrap;
        h.plugins.register(Box::new(EveryKind));
        let mut ed = Editor::new();
        ed.set_content(line.to_string(), Some(PathBuf::from("x.fk")));
        h.idle(&mut ed);
        let out = h.idle(&mut ed);
        assert_eq!(ed.wrap.active(), wrap);
        let colors = line_colors(&out, line);
        // Every word painted (egui merges neighbouring sections of one
        // format: there can be fewer sections than kinds).
        let painted = painted_texts(&out).concat();
        assert_eq!(
            painted.matches("word").count(),
            line.matches("word").count(),
            "every kind is painted: {painted:?}"
        );
        for c in colors {
            let ratio = unicorns_ui::color::contrast(c, palette.bg);
            assert!(ratio >= 4.5, "{c:?} on {:?}: {ratio:.2}", palette.bg);
        }
    }

    #[test]
    fn a_line_reads_on_the_light_palette() {
        assert_line_reads_on_light(&"word ".repeat(highlight::TokenKind::ALL.len()), false);
    }

    #[test]
    fn a_wrapped_line_reads_on_the_light_palette() {
        assert_line_reads_on_light(&"word ".repeat(80), true);
    }

    /// For each painted text `keep` accepts: the fill of the last opaque
    /// rectangle painted under it before it, and its colors.
    fn texts_on_backdrops(
        out: &egui::FullOutput,
        keep: impl Fn(&str) -> bool,
    ) -> Vec<(egui::Color32, Vec<egui::Color32>)> {
        fn flatten<'a>(shape: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
                s => out.push(s),
            }
        }
        let mut shapes = Vec::new();
        for c in &out.shapes {
            flatten(&c.shape, &mut shapes);
        }
        let mut found = Vec::new();
        for (i, shape) in shapes.iter().enumerate() {
            let egui::Shape::Text(t) = shape else {
                continue;
            };
            if !keep(t.galley.text()) {
                continue;
            }
            let area = egui::Rect::from_min_size(t.pos, t.galley.size());
            let backdrop = shapes[..i].iter().rev().find_map(|s| match s {
                egui::Shape::Rect(r) if r.fill.a() == 255 && r.rect.contains_rect(area) => {
                    Some(r.fill)
                }
                _ => None,
            });
            let colors = t
                .galley
                .job
                .sections
                .iter()
                .map(|s| s.format.color)
                .collect();
            found.push((backdrop.expect("an opaque fill under the text"), colors));
        }
        found
    }

    #[test]
    fn hover_code_reads_on_what_is_drawn_behind_it_on_the_light_palette() {
        let palette =
            crate::ui::theme::Palette::from_ui(unicorns_ui::Palette::family(egui::Theme::Light));
        let (mut h, mut ed) = setup("word");
        h.palette = Some(palette);
        h.hover_at(&mut ed, 0, 1, NONE);
        assert_eq!(ed.hovered_word(), Some("word"));
        ed.hover_signature = Some("```\nfn word_sig()\n```".into());
        // An area is sized, unseen, the first frame it shows, then fades in.
        for _ in 0..30 {
            h.hover_at(&mut ed, 0, 1, NONE);
        }
        let out = h.hover_at_out(&mut ed, 0, 1);
        let shown = texts_on_backdrops(&out, |t| t == "fn word_sig()");
        assert!(!shown.is_empty(), "the hover card shows the code");
        for (bg, colors) in shown {
            for c in colors {
                let ratio = unicorns_ui::color::contrast(c, bg);
                assert!(ratio >= 4.5, "{c:?} on {bg:?}: {ratio:.2}");
            }
        }
    }

    /// For each section of the painted texts `keep` accepts: its text, its
    /// color and what is drawn behind it (its own background, else the last
    /// opaque rectangle under the text).
    fn sections_on_backdrops(
        out: &egui::FullOutput,
        keep: impl Fn(&str) -> bool,
    ) -> Vec<(String, egui::Color32, egui::Color32)> {
        fn flatten<'a>(shape: &'a egui::Shape, out: &mut Vec<&'a egui::Shape>) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
                s => out.push(s),
            }
        }
        let mut shapes = Vec::new();
        for c in &out.shapes {
            flatten(&c.shape, &mut shapes);
        }
        let mut found = Vec::new();
        for (i, shape) in shapes.iter().enumerate() {
            let egui::Shape::Text(t) = shape else {
                continue;
            };
            if !keep(t.galley.text()) {
                continue;
            }
            let area = egui::Rect::from_min_size(t.pos, t.galley.size());
            let backdrop = shapes[..i]
                .iter()
                .rev()
                .find_map(|s| match s {
                    egui::Shape::Rect(r) if r.fill.a() == 255 && r.rect.contains_rect(area) => {
                        Some(r.fill)
                    }
                    _ => None,
                })
                .expect("an opaque fill under the text");
            for s in &t.galley.job.sections {
                let text = t.galley.job.text[s.byte_range.as_usize()].to_string();
                let behind = if s.format.background.a() == 255 {
                    s.format.background
                } else {
                    backdrop
                };
                found.push((text, s.format.color, behind));
            }
        }
        found
    }

    fn assert_sections_read(shown: &[(String, egui::Color32, egui::Color32)]) {
        for (text, c, bg) in shown {
            if text.trim().is_empty() {
                continue;
            }
            let ratio = unicorns_ui::color::contrast(*c, *bg);
            assert!(ratio >= 4.5, "{text:?}: {c:?} on {bg:?}: {ratio:.2}");
        }
    }

    fn light_palette() -> crate::ui::theme::Palette {
        crate::ui::theme::Palette::from_ui(unicorns_ui::Palette::family(egui::Theme::Light))
    }

    #[test]
    fn the_hover_card_follows_the_light_palette() {
        let palette = light_palette();
        let (mut h, mut ed) = setup("word");
        h.palette = Some(palette);
        h.hover_at(&mut ed, 0, 1, NONE);
        ed.hover_signature =
            Some("```\nfn word_sig()\n```\nSome **docs** with `code` and *more*.".into());
        for _ in 0..30 {
            h.hover_at(&mut ed, 0, 1, NONE);
        }
        let out = h.hover_at_out(&mut ed, 0, 1);
        // The code box is the palette's field, not a near-black box.
        let code = texts_on_backdrops(&out, |t| t == "fn word_sig()");
        assert_eq!(code.first().map(|c| c.0), Some(palette.ui.field));
        let prose = sections_on_backdrops(&out, |t| t.starts_with("Some "));
        let texts: Vec<_> = prose.iter().map(|p| p.0.trim()).collect();
        for part in ["Some", "docs", "code", "more"] {
            assert!(texts.contains(&part), "{part} painted: {texts:?}");
        }
        assert_sections_read(&prose);
    }

    #[test]
    fn diagnostic_and_signature_tooltips_read_on_the_light_palette() {
        let palette = light_palette();
        let (mut h, mut ed) = setup("word and more");
        h.palette = Some(palette);
        ed.diagnostics.push(crate::lsp::client::Diagnostic {
            message: "an error".into(),
            line: 0,
            col: 0,
            end_col: 4,
            severity: crate::lsp::client::DiagSeverity::Error,
        });
        for _ in 0..30 {
            h.hover_at(&mut ed, 0, 1, NONE);
        }
        let out = h.hover_at_out(&mut ed, 0, 1);
        let diag = sections_on_backdrops(&out, |t| t == "an error" || t.ends_with("Error"));
        assert_eq!(diag.len(), 2, "the badge and the message: {diag:?}");
        assert_sections_read(&diag);

        let (mut h, mut ed) = setup("call(");
        h.palette = Some(palette);
        ed.signature_help_text = Some("fn call(a: i32)".into());
        h.idle(&mut ed);
        let out = h.idle(&mut ed);
        let sig = sections_on_backdrops(&out, |t| t == "fn call(a: i32)");
        assert!(!sig.is_empty(), "the signature is painted");
        assert_sections_read(&sig);
    }
}
