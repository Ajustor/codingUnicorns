use super::colors::{ansi_color, color_256};
use egui::Color32;
use std::collections::VecDeque;

pub(super) const DEFAULT_FG: Color32 = Color32::from_rgb(212, 212, 212);

#[derive(Clone)]
pub(super) struct Cell {
    pub(super) ch: char,
    pub(super) fg: Color32,
    /// Background colour; `None` means the terminal's default background.
    pub(super) bg: Option<Color32>,
    pub(super) bold: bool,
}

impl Cell {
    /// True when the cell would render differently from a blank default cell.
    pub(super) fn is_styled_or_printed(&self) -> bool {
        self.ch != ' ' || self.fg != DEFAULT_FG || self.bg.is_some() || self.bold
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: DEFAULT_FG,
            bg: None,
            bold: false,
        }
    }
}

pub(super) struct ScreenBuffer {
    /// Visible rows — fixed to terminal dimensions.
    pub(super) rows: Vec<Vec<Cell>>,
    /// Lines that have scrolled off the top, oldest first. A deque: once full,
    /// every new line drops the oldest, which a `Vec` pays for by shifting all
    /// 10 000 lines.
    pub(super) scrollback: VecDeque<Vec<Cell>>,
    pub(super) cursor_row: usize,
    pub(super) cursor_col: usize,
    pub(super) cols: usize,
    term_rows: usize,
    pub(super) current_fg: Color32,
    pub(super) current_bg: Option<Color32>,
    pub(super) current_bold: bool,
    max_scrollback: usize,
}

impl ScreenBuffer {
    pub(super) fn new(cols: usize, rows: usize) -> Self {
        Self {
            rows: (0..rows).map(|_| vec![Cell::default(); cols]).collect(),
            scrollback: VecDeque::new(),
            cursor_row: 0,
            cursor_col: 0,
            cols,
            term_rows: rows,
            current_fg: DEFAULT_FG,
            current_bg: None,
            current_bold: false,
            max_scrollback: 10_000,
        }
    }

    /// Resize the visible grid to `cols` x `rows`.
    ///
    /// Reflow is minimal: each visible row is truncated or padded to the new width
    /// (scrollback is left untouched). When the height shrinks, blank rows below the
    /// cursor are dropped first, then rows are pushed from the top into scrollback so
    /// the cursor stays on screen. When it grows, blank rows are appended at the bottom.
    pub(super) fn resize(&mut self, cols: usize, rows: usize) {
        if cols == self.cols && rows == self.term_rows {
            return;
        }
        for row in &mut self.rows {
            row.resize(cols, Cell::default());
        }
        self.cols = cols;

        while self.rows.len() > rows {
            let last = self.rows.len() - 1;
            let last_blank = !self.rows[last].iter().any(Cell::is_styled_or_printed);
            if last > self.cursor_row && last_blank {
                self.rows.pop();
            } else {
                let top = self.rows.remove(0);
                self.push_scrollback(top);
                self.cursor_row = self.cursor_row.saturating_sub(1);
            }
        }
        while self.rows.len() < rows {
            self.rows.push(vec![Cell::default(); cols]);
        }
        self.term_rows = rows;
        self.cursor_row = self.cursor_row.min(rows.saturating_sub(1));
        self.cursor_col = self.cursor_col.min(cols);
    }

    pub(super) fn write_char(&mut self, ch: char) {
        if self.cursor_col >= self.cols {
            self.line_feed();
            self.cursor_col = 0;
        }
        // Clamp cursor_row defensively in case external sequences put it out of range.
        let row_idx = self.cursor_row.min(self.rows.len().saturating_sub(1));
        if let Some(row) = self.rows.get_mut(row_idx) {
            if let Some(cell) = row.get_mut(self.cursor_col) {
                *cell = Cell {
                    ch,
                    fg: self.current_fg,
                    bg: self.current_bg,
                    bold: self.current_bold,
                };
            }
        }
        self.cursor_col += 1;
    }

    pub(super) fn carriage_return(&mut self) {
        self.cursor_col = 0;
    }

    pub(super) fn line_feed(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        if self.cursor_row + 1 >= self.term_rows {
            let top = self.rows.remove(0);
            self.push_scrollback(top);
            self.rows.push(vec![Cell::default(); self.cols]);
            // Keep cursor_row in bounds after scroll.
            self.cursor_row = self.cursor_row.min(self.rows.len().saturating_sub(1));
        } else {
            self.cursor_row += 1;
        }
    }

    /// Append a line to the scrollback, dropping the oldest beyond the limit.
    fn push_scrollback(&mut self, line: Vec<Cell>) {
        self.scrollback.push_back(line);
        while self.scrollback.len() > self.max_scrollback {
            self.scrollback.pop_front();
        }
    }

    pub(super) fn move_cursor(&mut self, dir: char, n: usize) {
        match dir {
            'A' => self.cursor_row = self.cursor_row.saturating_sub(n),
            'B' => {
                self.cursor_row = (self.cursor_row + n).min(self.term_rows.saturating_sub(1));
            }
            'C' => {
                self.cursor_col = (self.cursor_col + n).min(self.cols.saturating_sub(1));
            }
            'D' => self.cursor_col = self.cursor_col.saturating_sub(n),
            _ => {}
        }
    }

    pub(super) fn set_cursor_pos(&mut self, row: usize, col: usize) {
        let r = row.max(1) - 1;
        let c = col.max(1) - 1;
        self.cursor_row = r.min(self.term_rows.saturating_sub(1));
        self.cursor_col = c.min(self.cols.saturating_sub(1));
    }

    pub(super) fn erase_display(&mut self, param: u16) {
        let crow = self.cursor_row.min(self.rows.len().saturating_sub(1));
        let ccol = self.cursor_col.min(self.cols.saturating_sub(1));
        match param {
            0 => {
                if let Some(row) = self.rows.get_mut(crow) {
                    for cell in &mut row[ccol..] {
                        *cell = Cell::default();
                    }
                }
                for r in (crow + 1)..self.rows.len() {
                    self.rows[r] = vec![Cell::default(); self.cols];
                }
            }
            1 => {
                for r in 0..crow.min(self.rows.len()) {
                    self.rows[r] = vec![Cell::default(); self.cols];
                }
                if let Some(row) = self.rows.get_mut(crow) {
                    let end = ccol.min(row.len().saturating_sub(1));
                    for cell in &mut row[..=end] {
                        *cell = Cell::default();
                    }
                }
            }
            2 | 3 => {
                for row in &mut self.rows {
                    *row = vec![Cell::default(); self.cols];
                }
                self.cursor_row = 0;
                self.cursor_col = 0;
            }
            _ => {}
        }
    }

    pub(super) fn erase_line(&mut self, param: u16) {
        let crow = self.cursor_row.min(self.rows.len().saturating_sub(1));
        let ccol = self.cursor_col.min(self.cols.saturating_sub(1));
        let Some(row) = self.rows.get_mut(crow) else {
            return;
        };
        match param {
            0 => {
                for cell in &mut row[ccol..] {
                    *cell = Cell::default();
                }
            }
            1 => {
                let end = ccol.min(row.len().saturating_sub(1));
                for cell in &mut row[..=end] {
                    *cell = Cell::default();
                }
            }
            2 => {
                *row = vec![Cell::default(); self.cols];
            }
            _ => {}
        }
    }

    pub(super) fn set_sgr(&mut self, params: &[u16]) {
        let mut i = 0;
        while i < params.len() {
            match params[i] {
                0 => {
                    self.current_fg = DEFAULT_FG;
                    self.current_bg = None;
                    self.current_bold = false;
                }
                1 => self.current_bold = true,
                22 => self.current_bold = false,
                39 => self.current_fg = DEFAULT_FG,
                49 => self.current_bg = None,
                30..=37 => self.current_fg = ansi_color(params[i] - 30, false),
                90..=97 => self.current_fg = ansi_color(params[i] - 90, true),
                40..=47 => self.current_bg = Some(ansi_color(params[i] - 40, false)),
                100..=107 => self.current_bg = Some(ansi_color(params[i] - 100, true)),
                code @ (38 | 48) => {
                    // Extended colour: `5;n` (256-colour) or `2;r;g;b` (truecolor).
                    // Always consume the arguments so they are never misread as
                    // standalone SGR codes, even when the sequence is truncated.
                    let (color, consumed) = parse_extended_color(&params[i + 1..]);
                    if let Some(c) = color {
                        if code == 38 {
                            self.current_fg = c;
                        } else {
                            self.current_bg = Some(c);
                        }
                    }
                    i += consumed;
                }
                _ => {}
            }
            i += 1;
        }
    }
}

/// Parse the arguments following an SGR `38` / `48`. Returns the colour (if
/// complete and valid) and how many parameters were consumed.
fn parse_extended_color(args: &[u16]) -> (Option<Color32>, usize) {
    let comp = |v: u16| v.min(255) as u8;
    match args.first() {
        Some(5) => match args.get(1) {
            Some(&n) => (Some(color_256(n)), 2),
            None => (None, args.len()),
        },
        Some(2) => match args.get(1..4) {
            Some(&[r, g, b]) => (Some(Color32::from_rgb(comp(r), comp(g), comp(b))), 4),
            _ => (None, args.len()),
        },
        _ => (None, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_text(b: &ScreenBuffer, r: usize) -> String {
        b.rows[r].iter().map(|c| c.ch).collect::<String>()
    }

    fn write_str(b: &mut ScreenBuffer, s: &str) {
        for ch in s.chars() {
            b.write_char(ch);
        }
    }

    #[test]
    fn new_buffer_is_blank() {
        let b = ScreenBuffer::new(4, 3);
        assert_eq!(b.rows.len(), 3);
        assert!(b.rows.iter().all(|r| r.len() == 4));
        assert!(b.rows.iter().flatten().all(|c| c.ch == ' ' && !c.bold));
        assert_eq!((b.cursor_row, b.cursor_col), (0, 0));
        assert!(b.scrollback.is_empty());
        assert_eq!(b.current_fg, DEFAULT_FG);
    }

    #[test]
    fn write_char_stores_attributes_and_advances() {
        let mut b = ScreenBuffer::new(5, 2);
        b.current_fg = Color32::RED;
        b.current_bold = true;
        b.write_char('x');
        assert_eq!(b.rows[0][0].ch, 'x');
        assert_eq!(b.rows[0][0].fg, Color32::RED);
        assert!(b.rows[0][0].bold);
        assert_eq!(b.cursor_col, 1);
    }

    #[test]
    fn writing_past_last_column_wraps_to_next_line() {
        let mut b = ScreenBuffer::new(3, 3);
        write_str(&mut b, "abcde");
        assert_eq!(row_text(&b, 0), "abc");
        assert_eq!(row_text(&b, 1), "de ");
        assert_eq!((b.cursor_row, b.cursor_col), (1, 2));
    }

    #[test]
    fn cursor_sits_past_end_until_next_char() {
        let mut b = ScreenBuffer::new(3, 2);
        write_str(&mut b, "abc");
        // Pending-wrap state: no line feed until another character arrives.
        assert_eq!((b.cursor_row, b.cursor_col), (0, 3));
        b.carriage_return();
        assert_eq!(b.cursor_col, 0);
        b.write_char('z');
        assert_eq!(row_text(&b, 0), "zbc");
    }

    #[test]
    fn line_feed_scrolls_into_scrollback_at_bottom() {
        let mut b = ScreenBuffer::new(2, 2);
        b.write_char('1');
        b.line_feed();
        b.carriage_return();
        b.write_char('2');
        b.line_feed();
        b.carriage_return();
        b.write_char('3');
        assert_eq!(b.scrollback.len(), 1);
        assert_eq!(b.scrollback[0][0].ch, '1');
        assert_eq!(row_text(&b, 0), "2 ");
        assert_eq!(row_text(&b, 1), "3 ");
        assert_eq!(b.cursor_row, 1);
        assert_eq!(b.rows.len(), 2, "visible height is constant");
    }

    #[test]
    fn scrollback_is_trimmed_to_max() {
        let mut b = ScreenBuffer::new(1, 1);
        b.max_scrollback = 3;
        for ch in ['a', 'b', 'c', 'd', 'e'] {
            b.carriage_return();
            b.write_char(ch);
            b.line_feed();
        }
        let sb: String = b.scrollback.iter().map(|r| r[0].ch).collect();
        assert_eq!(sb, "cde");
    }

    #[test]
    fn line_feed_on_empty_buffer_is_noop() {
        let mut b = ScreenBuffer::new(0, 0);
        b.line_feed();
        b.write_char('x');
        b.erase_display(0);
        b.erase_line(0);
        assert!(b.rows.is_empty());
        assert!(b.scrollback.is_empty());
    }

    #[test]
    fn write_char_with_out_of_range_row_is_clamped() {
        let mut b = ScreenBuffer::new(3, 2);
        b.cursor_row = 10;
        b.write_char('q');
        assert_eq!(b.rows[1][0].ch, 'q');
    }

    #[test]
    fn move_cursor_clamps_in_every_direction() {
        let mut b = ScreenBuffer::new(10, 5);
        b.move_cursor('B', 2);
        assert_eq!(b.cursor_row, 2);
        b.move_cursor('B', 100);
        assert_eq!(b.cursor_row, 4);
        b.move_cursor('A', 1);
        assert_eq!(b.cursor_row, 3);
        b.move_cursor('A', 100);
        assert_eq!(b.cursor_row, 0);
        b.move_cursor('C', 3);
        assert_eq!(b.cursor_col, 3);
        b.move_cursor('C', 100);
        assert_eq!(b.cursor_col, 9);
        b.move_cursor('D', 4);
        assert_eq!(b.cursor_col, 5);
        b.move_cursor('D', 100);
        assert_eq!(b.cursor_col, 0);
        b.move_cursor('Z', 3);
        assert_eq!((b.cursor_row, b.cursor_col), (0, 0));
    }

    #[test]
    fn set_cursor_pos_is_one_based_and_clamped() {
        let mut b = ScreenBuffer::new(10, 5);
        b.set_cursor_pos(3, 4);
        assert_eq!((b.cursor_row, b.cursor_col), (2, 3));
        b.set_cursor_pos(0, 0);
        assert_eq!((b.cursor_row, b.cursor_col), (0, 0));
        b.set_cursor_pos(99, 99);
        assert_eq!((b.cursor_row, b.cursor_col), (4, 9));
    }

    fn filled(cols: usize, rows: usize) -> ScreenBuffer {
        let mut b = ScreenBuffer::new(cols, rows);
        for row in b.rows.iter_mut().take(rows) {
            for cell in row.iter_mut().take(cols) {
                cell.ch = 'x';
            }
        }
        b
    }

    #[test]
    fn erase_display_below() {
        let mut b = filled(4, 3);
        b.set_cursor_pos(2, 3);
        b.erase_display(0);
        assert_eq!(row_text(&b, 0), "xxxx");
        assert_eq!(row_text(&b, 1), "xx  ");
        assert_eq!(row_text(&b, 2), "    ");
        assert_eq!((b.cursor_row, b.cursor_col), (1, 2), "cursor unchanged");
    }

    #[test]
    fn erase_display_above() {
        let mut b = filled(4, 3);
        b.set_cursor_pos(2, 3);
        b.erase_display(1);
        assert_eq!(row_text(&b, 0), "    ");
        assert_eq!(row_text(&b, 1), "   x");
        assert_eq!(row_text(&b, 2), "xxxx");
    }

    #[test]
    fn erase_display_all_homes_cursor() {
        for mode in [2, 3] {
            let mut b = filled(4, 3);
            b.set_cursor_pos(3, 3);
            b.erase_display(mode);
            assert!(b.rows.iter().flatten().all(|c| c.ch == ' '));
            assert_eq!((b.cursor_row, b.cursor_col), (0, 0));
        }
    }

    #[test]
    fn erase_display_unknown_mode_is_ignored() {
        let mut b = filled(2, 2);
        b.erase_display(7);
        assert_eq!(row_text(&b, 0), "xx");
    }

    #[test]
    fn erase_display_with_pending_wrap_cursor() {
        let mut b = filled(3, 2);
        b.cursor_col = 3; // past the end after writing the last column
        b.erase_display(0);
        assert_eq!(row_text(&b, 0), "xx ");
        assert_eq!(row_text(&b, 1), "   ");
    }

    #[test]
    fn erase_line_modes() {
        let mut b = filled(5, 2);
        b.set_cursor_pos(1, 3);
        b.erase_line(0);
        assert_eq!(row_text(&b, 0), "xx   ");

        let mut b = filled(5, 2);
        b.set_cursor_pos(1, 3);
        b.erase_line(1);
        assert_eq!(row_text(&b, 0), "   xx");

        let mut b = filled(5, 2);
        b.set_cursor_pos(2, 3);
        b.erase_line(2);
        assert_eq!(row_text(&b, 1), "     ");
        assert_eq!(row_text(&b, 0), "xxxxx", "other rows untouched");

        let mut b = filled(5, 2);
        b.erase_line(9);
        assert_eq!(row_text(&b, 0), "xxxxx");
    }

    #[test]
    fn erase_resets_attributes() {
        let mut b = ScreenBuffer::new(3, 1);
        b.current_fg = Color32::RED;
        b.current_bold = true;
        write_str(&mut b, "abc");
        b.cursor_col = 0;
        b.erase_line(2);
        assert!(b.rows[0].iter().all(|c| c.fg == DEFAULT_FG && !c.bold));
    }

    #[test]
    fn sgr_basic_colors_and_bold() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[1, 31]);
        assert!(b.current_bold);
        assert_eq!(b.current_fg, ansi_color(1, false));
        b.set_sgr(&[94]);
        assert_eq!(b.current_fg, ansi_color(4, true));
        b.set_sgr(&[22]);
        assert!(!b.current_bold);
        b.set_sgr(&[39]);
        assert_eq!(b.current_fg, DEFAULT_FG);
        b.set_sgr(&[37, 1]);
        b.set_sgr(&[0]);
        assert_eq!(b.current_fg, DEFAULT_FG);
        assert!(!b.current_bold);
        b.set_sgr(&[30]);
        assert_eq!(b.current_fg, ansi_color(0, false));
        b.set_sgr(&[90]);
        assert_eq!(b.current_fg, ansi_color(0, true));
        b.set_sgr(&[97]);
        assert_eq!(b.current_fg, ansi_color(7, true));
    }

    #[test]
    fn sgr_256_color() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[38, 5, 196]);
        assert_eq!(b.current_fg, color_256(196));
        // Params after the 256-color triple are still processed.
        b.set_sgr(&[38, 5, 21, 1]);
        assert_eq!(b.current_fg, color_256(21));
        assert!(b.current_bold);
    }

    #[test]
    fn sgr_truncated_256_color_is_ignored() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[38, 5]);
        assert_eq!(b.current_fg, DEFAULT_FG);
        b.set_sgr(&[38]);
        assert_eq!(b.current_fg, DEFAULT_FG);
    }

    #[test]
    fn sgr_unknown_codes_are_ignored() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[4, 7, 49, 100]);
        assert_eq!(b.current_fg, DEFAULT_FG);
        assert!(!b.current_bold);
        b.set_sgr(&[]);
        assert_eq!(b.current_fg, DEFAULT_FG);
    }

    #[test]
    fn sgr_truecolor() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[38, 2, 10, 31, 0]);
        assert_eq!(b.current_fg, Color32::from_rgb(10, 31, 0));
    }

    #[test]
    fn sgr_background_256_does_not_change_foreground() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[48, 5, 31]);
        assert_eq!(b.current_fg, DEFAULT_FG);
    }

    #[test]
    fn sgr_background_colors() {
        let mut b = ScreenBuffer::new(1, 1);
        b.set_sgr(&[48, 5, 31]);
        assert_eq!(b.current_bg, Some(color_256(31)));
        b.set_sgr(&[48, 2, 1, 2, 3]);
        assert_eq!(b.current_bg, Some(Color32::from_rgb(1, 2, 3)));
        assert_eq!(b.current_fg, DEFAULT_FG);
        b.set_sgr(&[41]);
        assert_eq!(b.current_bg, Some(ansi_color(1, false)));
        b.set_sgr(&[102]);
        assert_eq!(b.current_bg, Some(ansi_color(2, true)));
        b.set_sgr(&[49]);
        assert_eq!(b.current_bg, None);
        b.set_sgr(&[44]);
        b.set_sgr(&[0]);
        assert_eq!(b.current_bg, None);
        b.set_sgr(&[45]);
        b.write_char('x');
        assert_eq!(b.rows[0][0].bg, Some(ansi_color(5, false)));
        assert!(b.rows[0][0].is_styled_or_printed());
    }

    #[test]
    fn sgr_extended_colors_consume_their_arguments() {
        let mut b = ScreenBuffer::new(1, 1);
        // 38;5;1 followed by bold: the `1` palette index must not set bold.
        b.set_sgr(&[38, 5, 1]);
        assert!(!b.current_bold);
        assert_eq!(b.current_fg, color_256(1));
        // Truecolor then a real code after it is still honoured.
        b.set_sgr(&[38, 2, 0, 1, 31, 1]);
        assert_eq!(b.current_fg, Color32::from_rgb(0, 1, 31));
        assert!(b.current_bold);
        // Background truecolor with components that look like fg codes.
        b.set_sgr(&[0, 48, 2, 31, 32, 33]);
        assert_eq!(b.current_fg, DEFAULT_FG);
        assert_eq!(b.current_bg, Some(Color32::from_rgb(31, 32, 33)));
        // Truncated truecolor is ignored and its partial args are not reinterpreted.
        b.set_sgr(&[0, 38, 2, 31, 1]);
        assert_eq!(b.current_fg, DEFAULT_FG);
        assert!(!b.current_bold);
        // Out-of-range components clamp.
        b.set_sgr(&[38, 2, 300, 0, 0]);
        assert_eq!(b.current_fg, Color32::from_rgb(255, 0, 0));
        // Unknown colour space: just skip the 38.
        b.set_sgr(&[0, 38, 31]);
        assert_eq!(b.current_fg, ansi_color(1, false));
    }

    #[test]
    fn resize_truncates_and_pads_columns() {
        let mut b = ScreenBuffer::new(5, 2);
        write_str(&mut b, "abcde");
        b.resize(3, 2);
        assert_eq!(row_text(&b, 0), "abc");
        assert_eq!(b.cursor_col, 3, "cursor clamped to the pending-wrap column");
        b.resize(6, 2);
        assert_eq!(row_text(&b, 0), "abc   ");
        assert!(b.rows.iter().all(|r| r.len() == 6));
        // New text now wraps at the new width.
        b.carriage_return();
        write_str(&mut b, "1234567");
        assert_eq!(row_text(&b, 0), "123456");
        assert_eq!(row_text(&b, 1), "7     ");
    }

    #[test]
    fn resize_shrinking_height_drops_blank_rows_then_scrolls() {
        let mut b = ScreenBuffer::new(2, 5);
        for ch in ['a', 'b', 'c'] {
            b.carriage_return();
            b.write_char(ch);
            b.line_feed();
        }
        // Cursor on row 3, rows 3 and 4 blank.
        b.resize(2, 4);
        assert!(
            b.scrollback.is_empty(),
            "blank row below cursor dropped first"
        );
        b.resize(2, 2);
        assert_eq!(b.scrollback.len(), 2);
        assert_eq!(b.scrollback[0][0].ch, 'a');
        assert_eq!(row_text(&b, 0), "c ");
        assert_eq!(b.cursor_row, 1);
        assert_eq!(b.rows.len(), 2);
        // Growing appends blank rows; the cursor stays put.
        b.resize(2, 4);
        assert_eq!(b.rows.len(), 4);
        assert_eq!(b.cursor_row, 1);
        b.set_cursor_pos(99, 1);
        assert_eq!(b.cursor_row, 3, "new height is honoured");
    }

    #[test]
    fn resize_to_same_size_is_noop() {
        let mut b = filled(3, 2);
        b.resize(3, 2);
        assert_eq!(row_text(&b, 0), "xxx");
        assert_eq!(b.rows.len(), 2);
    }

    #[test]
    fn cell_default_is_blank() {
        let c = Cell::default();
        assert_eq!(c.ch, ' ');
        assert_eq!(c.fg, DEFAULT_FG);
        assert_eq!(c.bg, None);
        assert!(!c.is_styled_or_printed());
        assert!(!c.bold);
        assert_eq!(c.clone().ch, ' ');
    }
}
