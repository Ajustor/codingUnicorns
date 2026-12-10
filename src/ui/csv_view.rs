//! CSV / TSV table view: the file parsed (RFC 4180 quoting, the delimiter
//! sniffed) and shown as a table in place of its text. Columns sort and
//! resize, rows filter; cells are edited in place, rows inserted and
//! deleted, each change written into the source text (one undo step each).

use std::path::Path;

/// Whether `path` is a delimited text file the preview shows as a table.
pub fn is_csv(path: Option<&Path>) -> bool {
    path.and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_lowercase().as_str(), "csv" | "tsv" | "tab"))
}

/// Where a field starts in the source: line and column (in characters),
/// both from 0, as the editor's cursor counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

/// One record: its fields, unquoted, and where each starts and ends in the
/// source (quotes included).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub fields: Vec<String>,
    pub starts: Vec<Pos>,
    pub ends: Vec<Pos>,
}

/// A change to the source text: the text between `start` and `end`
/// replaced by `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEdit {
    pub start: Pos,
    pub end: Pos,
    pub text: String,
}

/// `value` as a field of a file split on `delimiter`: quoted (its quotes
/// doubled) when it holds the delimiter, a quote, a line break, or spaces at
/// its ends.
pub fn quote(value: &str, delimiter: char) -> String {
    let needs = value.contains(delimiter)
        || value.contains(['"', '\n', '\r'])
        || value.starts_with(' ')
        || value.ends_with(' ');
    if needs {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

/// The delimiters tried when sniffing, most common first.
const CANDIDATES: [char; 4] = [',', ';', '\t', '|'];

/// The delimiter of `text`: tab for `.tsv` / `.tab` files, else the
/// candidate that splits the first records into the same number of fields,
/// most often and into the most fields (comma when nothing splits).
pub fn sniff_delimiter(path: Option<&Path>, text: &str) -> char {
    let ext = path
        .and_then(|p| p.extension())
        .and_then(|e| e.to_str())
        .map(str::to_lowercase);
    if matches!(ext.as_deref(), Some("tsv" | "tab")) {
        return '\t';
    }
    // A sample: enough records to tell, not the whole file.
    let sample: String = text.lines().take(20).collect::<Vec<_>>().join("\n");
    let mut best = (',', 0usize, 0usize);
    for d in CANDIDATES {
        let counts: Vec<usize> = parse(&sample, d)
            .iter()
            .map(|r| r.fields.len())
            .filter(|&n| n > 0)
            .collect();
        let Some(&first) = counts.first() else {
            continue;
        };
        if first < 2 {
            continue;
        }
        let consistent = counts.iter().filter(|&&n| n == first).count();
        if (consistent, first) > (best.1, best.2) {
            best = (d, consistent, first);
        }
    }
    best.0
}

/// The records of `text` split on `delimiter`. Fields may be quoted with
/// `"`: a quoted field holds delimiters, line breaks and `""` for a quote.
/// Line ends are `\n` or `\r\n`; a final line end adds no empty record.
pub fn parse(text: &str, delimiter: char) -> Vec<Record> {
    let mut records = Vec::new();
    let mut record = Record::default();
    let mut field = String::new();
    let (mut line, mut col) = (0usize, 0usize);
    let mut start = Pos { line, col };
    // Inside a quoted field.
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    let mut at_field_start = true;
    // The last character was a `\r` of a `\r\n`, outside quotes.
    let mut after_cr = false;
    let end_field = |record: &mut Record, field: &mut String, start: Pos, end: Pos| {
        record.fields.push(std::mem::take(field));
        record.starts.push(start);
        record.ends.push(end);
    };
    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                    col += 2;
                    continue;
                }
                '"' => in_quotes = false,
                '\n' => {
                    field.push('\n');
                    line += 1;
                    col = 0;
                    continue;
                }
                '\r' if chars.peek() == Some(&'\n') => {
                    // The `\n` that follows ends the line.
                    col += 1;
                    continue;
                }
                _ => field.push(c),
            }
            col += 1;
            continue;
        }
        if at_field_start {
            start = Pos { line, col };
            at_field_start = false;
            if c == '"' {
                in_quotes = true;
                col += 1;
                continue;
            }
        }
        let cr = std::mem::take(&mut after_cr);
        match c {
            c if c == delimiter => {
                end_field(&mut record, &mut field, start, Pos { line, col });
                at_field_start = true;
                col += 1;
            }
            '\r' if chars.peek() == Some(&'\n') => {
                after_cr = true;
                col += 1;
            }
            '\n' => {
                let end = Pos {
                    line,
                    col: col - usize::from(cr),
                };
                end_field(&mut record, &mut field, start, end);
                records.push(std::mem::take(&mut record));
                at_field_start = true;
                line += 1;
                col = 0;
            }
            _ => {
                // Text after a closing quote is kept, as most readers do.
                field.push(c);
                col += 1;
            }
        }
    }
    if !at_field_start || !record.fields.is_empty() {
        if at_field_start {
            // A trailing delimiter: one more, empty, field.
            start = Pos { line, col };
        }
        end_field(&mut record, &mut field, start, Pos { line, col });
        records.push(record);
    }
    records
}

/// A cell read as a number: `1234`, `-3.5`, `1e3`, or with a decimal comma
/// (`2,75`) when that is its only separator.
pub fn number(cell: &str) -> Option<f64> {
    let t = cell.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>()
        .ok()
        .or_else(|| {
            (t.matches(',').count() == 1 && !t.contains('.'))
                .then(|| t.replace(',', ".").parse::<f64>().ok())
                .flatten()
        })
        .filter(|n| n.is_finite())
}

/// Whether column `col` of `rows` holds numbers: every non-empty cell is
/// one, and there is at least one.
pub fn is_numeric(rows: &[Record], col: usize) -> bool {
    let mut any = false;
    for r in rows {
        match r.fields.get(col).map(|f| f.trim()) {
            None | Some("") => {}
            Some(cell) => {
                if number(cell).is_none() {
                    return false;
                }
                any = true;
            }
        }
    }
    any
}

/// How the rows are ordered by a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Ascending(usize),
    Descending(usize),
}

impl Sort {
    /// The next state of a click on the header of `col`: ascending, then
    /// descending, then the file's order.
    pub fn cycle(current: Option<Sort>, col: usize) -> Option<Sort> {
        match current {
            Some(Sort::Ascending(c)) if c == col => Some(Sort::Descending(col)),
            Some(Sort::Descending(c)) if c == col => None,
            _ => Some(Sort::Ascending(col)),
        }
    }

    fn column(self) -> usize {
        match self {
            Sort::Ascending(c) | Sort::Descending(c) => c,
        }
    }
}

/// The indices of `rows` to show: those with a cell containing `filter`
/// (case ignored), in the order `sort` asks. Numbers sort as numbers, other
/// text case-insensitively; empty cells go last either way.
pub fn visible_rows(rows: &[Record], filter: &str, sort: Option<Sort>) -> Vec<usize> {
    let needle = filter.trim().to_lowercase();
    let mut out: Vec<usize> = (0..rows.len())
        .filter(|&i| {
            needle.is_empty()
                || rows[i]
                    .fields
                    .iter()
                    .any(|f| f.to_lowercase().contains(&needle))
        })
        .collect();
    let Some(sort) = sort else {
        return out;
    };
    let col = sort.column();
    let numeric = is_numeric(rows, col);
    let cell = |i: usize| rows[i].fields.get(col).map(|f| f.trim()).unwrap_or("");
    out.sort_by(|&a, &b| {
        let (ca, cb) = (cell(a), cell(b));
        // Empty cells last, whatever the direction.
        match (ca.is_empty(), cb.is_empty()) {
            (true, true) => return std::cmp::Ordering::Equal,
            (true, false) => return std::cmp::Ordering::Greater,
            (false, true) => return std::cmp::Ordering::Less,
            _ => {}
        }
        let ord = if numeric {
            let (na, nb) = (number(ca).unwrap_or(0.0), number(cb).unwrap_or(0.0));
            na.total_cmp(&nb)
        } else {
            ca.to_lowercase().cmp(&cb.to_lowercase())
        };
        match sort {
            Sort::Ascending(_) => ord,
            Sort::Descending(_) => ord.reverse(),
        }
    });
    out
}

/// What the parsed records were read from: the file, its content version
/// and its length (a reload from disk may keep the version).
type Source = (std::path::PathBuf, i32, usize);

/// The preview's state: the parsed file (parsed again when it changes), the
/// header choice, the sort and the filter.
pub struct CsvView {
    parsed: Option<Source>,
    records: Vec<Record>,
    delimiter: char,
    columns: usize,
    /// The first record names the columns.
    pub header: bool,
    sort: Option<Sort>,
    filter: String,
    /// The body rows shown, and what they were computed from.
    order: Vec<usize>,
    order_of: Option<(Source, bool, Option<Sort>, String)>,
    numeric: Vec<bool>,
    widths: Vec<f32>,
    /// The cell picked last (record index, column): Enter edits it, the
    /// arrows move it.
    selected: Option<(usize, usize)>,
    /// The cell being edited and its text so far.
    editing: Option<Editing>,
    /// The arrows moved the picked cell: scroll its row into view.
    reveal: bool,
}

/// A cell being edited.
struct Editing {
    record: usize,
    col: usize,
    text: String,
    /// Its field has had the focus (a later loss of it commits).
    focused: bool,
}

/// What the table asks of the editor holding its source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CsvAction {
    /// A cell was picked: put the source's cursor there.
    Jump(Pos),
    /// Change the source.
    Edit(TextEdit),
}

impl Default for CsvView {
    fn default() -> Self {
        Self {
            parsed: None,
            records: Vec::new(),
            delimiter: ',',
            columns: 0,
            header: true,
            sort: None,
            filter: String::new(),
            order: Vec::new(),
            order_of: None,
            numeric: Vec::new(),
            widths: Vec::new(),
            selected: None,
            editing: None,
            reveal: false,
        }
    }
}

/// How a delimiter is named in the toolbar.
fn delimiter_name(d: char) -> &'static str {
    match d {
        ',' => "comma",
        ';' => "semicolon",
        '\t' => "tab",
        '|' => "pipe",
        _ => "other",
    }
}

impl CsvView {
    /// Parses `text()` again when the file, its version or its length
    /// changed. Another file starts unsorted and unfiltered.
    pub fn update(&mut self, path: &Path, version: i32, len: usize, text: impl FnOnce() -> String) {
        let source = (path.to_path_buf(), version, len);
        if self.parsed.as_ref() == Some(&source) {
            return;
        }
        if self.parsed.as_ref().is_none_or(|(p, _, _)| p != path) {
            self.sort = None;
            self.filter.clear();
            self.header = true;
            self.selected = None;
            self.editing = None;
        }
        let text = text();
        self.delimiter = sniff_delimiter(Some(path), &text);
        self.records = parse(&text, self.delimiter);
        self.columns = self
            .records
            .iter()
            .map(|r| r.fields.len())
            .max()
            .unwrap_or(0);
        self.parsed = Some(source);
        self.order_of = None;
    }

    /// The change setting the cell `col` of record `record` to `value`; none
    /// when it already holds it. A record short of that column gets the
    /// missing fields.
    pub fn cell_edit(&self, record: usize, col: usize, value: &str) -> Option<TextEdit> {
        let r = self.records.get(record)?;
        if r.fields.get(col).map(String::as_str) == Some(value) {
            return None;
        }
        let d = self.delimiter;
        Some(match (r.starts.get(col), r.ends.get(col)) {
            (Some(&start), Some(&end)) => TextEdit {
                start,
                end,
                text: quote(value, d),
            },
            _ => {
                let end = *r.ends.last()?;
                let missing = col + 1 - r.fields.len();
                TextEdit {
                    start: end,
                    end,
                    text: format!("{}{}", d.to_string().repeat(missing), quote(value, d)),
                }
            }
        })
    }

    /// An empty record as text: the delimiters between its fields.
    fn empty_record(&self) -> String {
        self.delimiter
            .to_string()
            .repeat(self.columns.saturating_sub(1))
    }

    /// The change adding an empty record after record `record`, or at the
    /// end of the file for `None`.
    pub fn insert_row_edit(&self, record: Option<usize>) -> TextEdit {
        let after = record
            .and_then(|i| self.records.get(i))
            .or(self.records.last())
            .and_then(|r| r.ends.last().copied());
        match after {
            Some(end) => TextEdit {
                start: end,
                end,
                text: format!("\n{}", self.empty_record()),
            },
            None => {
                let start = Pos { line: 0, col: 0 };
                TextEdit {
                    start,
                    end: start,
                    text: self.empty_record(),
                }
            }
        }
    }

    /// The change removing record `record` and its line end.
    pub fn delete_row_edit(&self, record: usize) -> Option<TextEdit> {
        let r = self.records.get(record)?;
        let (first, last) = (*r.starts.first()?, *r.ends.last()?);
        let (start, end) = match (self.records.get(record + 1), record.checked_sub(1)) {
            // Up to the next record's start: the line end goes too.
            (Some(next), _) => (first, *next.starts.first()?),
            // The last one: from the end of the one before.
            (None, Some(prev)) => (*self.records[prev].ends.last()?, last),
            (None, None) => (first, last),
        };
        Some(TextEdit {
            start,
            end,
            text: String::new(),
        })
    }

    /// The header record, if the first one is used as such, and the rest.
    fn split(&self) -> (Option<&Record>, &[Record]) {
        match self.records.split_first() {
            Some((first, rest)) if self.header => (Some(first), rest),
            _ => (None, &self.records),
        }
    }

    /// The body rows to show, the column kinds and widths, computed again
    /// when the data, the header choice, the sort or the filter changed.
    fn refresh_order(&mut self, char_width: f32) {
        let Some(source) = self.parsed.clone() else {
            return;
        };
        let key = (source, self.header, self.sort, self.filter.clone());
        if self.order_of.as_ref() == Some(&key) {
            return;
        }
        let (head, body) = self.split();
        let order = visible_rows(body, &self.filter, self.sort);
        let numeric: Vec<bool> = (0..self.columns).map(|c| is_numeric(body, c)).collect();
        // A column as wide as its longest cell among the first rows (and its
        // name), within bounds: resizable from there.
        let widths: Vec<f32> = (0..self.columns)
            .map(|c| {
                let longest = head
                    .into_iter()
                    .chain(body.iter().take(200))
                    .filter_map(|r| r.fields.get(c))
                    .map(|f| f.lines().next().unwrap_or("").chars().count())
                    .max()
                    .unwrap_or(0);
                (longest as f32 * char_width + 24.0).clamp(48.0, 320.0)
            })
            .collect();
        self.order = order;
        self.numeric = numeric;
        self.widths = widths;
        self.order_of = Some(key);
    }

    /// The record index of body row `i` (the header, if any, is record 0).
    fn record_of(&self, i: usize) -> usize {
        i + usize::from(self.header && !self.records.is_empty())
    }

    /// Starts editing cell `col` of record `record` with `text`.
    fn begin_edit(&mut self, record: usize, col: usize, text: Option<String>) {
        let text = text.unwrap_or_else(|| {
            self.records
                .get(record)
                .and_then(|r| r.fields.get(col))
                .cloned()
                .unwrap_or_default()
        });
        self.selected = Some((record, col));
        self.editing = Some(Editing {
            record,
            col,
            text,
            focused: false,
        });
    }

    /// The keys of a picked cell, when nothing has the keyboard: arrows
    /// move it, Enter / F2 edit it, typing replaces it, Delete empties it,
    /// Escape lets it go.
    fn cell_keys(&mut self, ui: &egui::Ui, actions: &mut Vec<CsvAction>) {
        let Some((record, col)) = self.selected else {
            return;
        };
        if self.editing.is_some() || ui.memory(|m| m.focused().is_some()) {
            return;
        }
        let mut typed = None;
        let mut keys = Vec::new();
        ui.input_mut(|i| {
            i.events.retain(|e| match e {
                egui::Event::Text(t) if !i.modifiers.command => {
                    typed.get_or_insert_with(String::new).push_str(t);
                    false
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.is_none()
                    && matches!(
                        key,
                        egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::Enter
                            | egui::Key::F2
                            | egui::Key::Delete
                            | egui::Key::Escape
                    ) =>
                {
                    keys.push(*key);
                    false
                }
                _ => true,
            })
        });
        if let Some(text) = typed {
            self.begin_edit(record, col, Some(text));
            return;
        }
        let row = self.order.iter().position(|&i| self.record_of(i) == record);
        for key in keys {
            self.reveal |= matches!(key, egui::Key::ArrowUp | egui::Key::ArrowDown);
            let (record, col) = self.selected.unwrap_or((record, col));
            let step = |row: Option<usize>, up: bool| -> Option<usize> {
                let row = row?;
                let next = if up { row.checked_sub(1)? } else { row + 1 };
                self.order.get(next).map(|&i| self.record_of(i))
            };
            match key {
                egui::Key::ArrowUp => {
                    if let Some(r) = step(row, true) {
                        self.selected = Some((r, col));
                    }
                }
                egui::Key::ArrowDown => {
                    if let Some(r) = step(row, false) {
                        self.selected = Some((r, col));
                    }
                }
                egui::Key::ArrowLeft => self.selected = Some((record, col.saturating_sub(1))),
                egui::Key::ArrowRight => {
                    let last = self.columns.saturating_sub(1);
                    self.selected = Some((record, (col + 1).min(last)));
                }
                egui::Key::Enter | egui::Key::F2 => self.begin_edit(record, col, None),
                egui::Key::Delete => {
                    actions.extend(self.cell_edit(record, col, "").map(CsvAction::Edit))
                }
                egui::Key::Escape => self.selected = None,
                _ => {}
            }
        }
    }

    /// Draws the toolbar and the table; returns what it asks of the source:
    /// the cursor on a picked cell, the changes made to it.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        palette: &crate::ui::theme::Palette,
    ) -> Vec<CsvAction> {
        use egui::{Align, Layout, RichText};
        use egui_extras::{Column, TableBuilder};

        let mut actions = Vec::new();
        let char_width =
            ui.fonts_mut(|f| f.glyph_width(&egui::TextStyle::Body.resolve(ui.style()), 'm'));
        self.refresh_order(char_width);
        self.cell_keys(ui, &mut actions);

        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.header, "Header row")
                        .on_hover_text("Use the first row as the column names");
                    if ui
                        .button(format!("{} Row", egui_phosphor::regular::PLUS))
                        .on_hover_text("Add an empty row at the end")
                        .clicked()
                    {
                        actions.push(CsvAction::Edit(self.insert_row_edit(None)));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (_, body) = self.split();
                        let shown = if self.order.len() == body.len() {
                            format!("{} rows", body.len())
                        } else {
                            format!("{} of {} rows", self.order.len(), body.len())
                        };
                        ui.label(
                            RichText::new(format!(
                                "{shown} · {} columns · {}",
                                self.columns,
                                delimiter_name(self.delimiter)
                            ))
                            .small()
                            .color(palette.text_muted),
                        )
                        .on_hover_text(
                            "Double-click a cell (or Enter) to edit it; Enter keeps the change, \
                             Tab moves to the next cell, Escape drops it. Right-click a row to \
                             insert or delete rows.",
                        );
                    });
                });
                ui.add_space(4.0);
                unicorns_ui::kit::search_field(ui, &mut self.filter, "Filter rows…");
            });
        // The filter or the header box may have changed: rows of this frame.
        self.refresh_order(char_width);

        if self.records.is_empty() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Empty file").color(palette.text_muted));
            });
            return actions;
        }

        let offset = usize::from(self.header);
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
        let mut sort_click = None;
        let mut picked: Option<(usize, usize)> = None;
        let mut start_edit: Option<(usize, usize)> = None;
        // (record, column, text, move to the next column)
        let mut commit: Option<(usize, usize, String, bool)> = None;
        let mut cancel = false;
        let mut row_action: Option<(usize, bool)> = None; // (record, insert below / delete)
        let mut editing = self.editing.take();
        let selected = self.selected;
        let reveal = std::mem::take(&mut self.reveal);
        let accent = palette.accent;

        let (head, body) = self.split();
        // Wider than the panel, the table scrolls: its width must not
        // become the panel's (egui keeps a panel as wide as what it holds,
        // which then filled the window and could no longer be resized).
        egui::ScrollArea::horizontal()
            .id_salt("csv_table_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut table = TableBuilder::new(ui)
                    .id_salt("csv_table")
                    .striped(true)
                    .resizable(true)
                    .sense(egui::Sense::click())
                    .cell_layout(Layout::left_to_right(Align::Center))
                    .auto_shrink([false, false])
                    // Row numbers.
                    .column(Column::auto().at_least(28.0).resizable(false));
                for &w in &self.widths {
                    table = table.column(Column::initial(w).at_least(40.0).clip(true));
                }
                if let Some((record, _)) = selected.filter(|_| reveal) {
                    if let Some(row) = self.order.iter().position(|&i| i + offset == record) {
                        table = table.scroll_to_row(row, None);
                    }
                }
                table
                    .header(row_height + 2.0, |mut header| {
                        header.col(|ui| {
                            ui.label(RichText::new("#").small().color(palette.text_muted));
                        });
                        for c in 0..self.columns {
                            header.col(|ui| {
                                let name = head
                                    .and_then(|h| h.fields.get(c))
                                    .map(|f| f.trim().to_string())
                                    .filter(|f| !f.is_empty())
                                    .unwrap_or_else(|| format!("Column {}", c + 1));
                                let arrow = match self.sort {
                                    Some(Sort::Ascending(s)) if s == c => " ▲",
                                    Some(Sort::Descending(s)) if s == c => " ▼",
                                    _ => "",
                                };
                                let label = RichText::new(format!("{name}{arrow}")).strong();
                                let response = ui
                                    .add(egui::Button::new(label).frame(false).truncate())
                                    .on_hover_text(format!("{name}\nClick to sort"));
                                if response.clicked() {
                                    sort_click = Some(c);
                                }
                            });
                        }
                    })
                    .body(|body_ui| {
                        body_ui.rows(row_height, self.order.len(), |mut row| {
                            let i = self.order[row.index()];
                            let record = &body[i];
                            let index = i + offset;
                            row.set_selected(selected.is_some_and(|(r, _)| r == index));
                            row.col(|ui| {
                                ui.label(
                                    RichText::new((index + 1).to_string())
                                        .small()
                                        .color(palette.text_muted),
                                );
                            });
                            for c in 0..self.columns {
                                let field = record.fields.get(c).map(String::as_str).unwrap_or("");
                                let (_, response) = row.col(|ui| {
                                    if let Some(ed) =
                                        editing.as_mut().filter(|e| e.record == index && e.col == c)
                                    {
                                        let response = ui.add(
                                            egui::TextEdit::singleline(&mut ed.text)
                                                .id_salt(("csv_cell", index, c))
                                                .desired_width(f32::INFINITY),
                                        );
                                        if response.has_focus() {
                                            ed.focused = true;
                                        } else if !ed.focused {
                                            response.request_focus();
                                        }
                                        let key = |k| ui.input(|i| i.key_pressed(k));
                                        if key(egui::Key::Escape) {
                                            cancel = true;
                                        } else if response.lost_focus() {
                                            commit = Some((
                                                index,
                                                c,
                                                ed.text.clone(),
                                                key(egui::Key::Tab),
                                            ));
                                        }
                                        return;
                                    }
                                    if selected == Some((index, c)) {
                                        ui.painter().rect_stroke(
                                            ui.max_rect().shrink(1.0),
                                            egui::CornerRadius::same(2),
                                            egui::Stroke::new(1.5_f32, accent),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    // One line per cell: the rest shows on hover.
                                    let mut lines = field.lines();
                                    let first = lines.next().unwrap_or("");
                                    let text = if lines.next().is_some() {
                                        format!("{first} …")
                                    } else {
                                        first.to_string()
                                    };
                                    let label = egui::Label::new(text).truncate().selectable(false);
                                    if self.numeric.get(c) == Some(&true) {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.add(label);
                                            },
                                        );
                                    } else {
                                        ui.add(label);
                                    }
                                });
                                let response = if field.chars().count() > 24 || field.contains('\n')
                                {
                                    response.on_hover_text(field)
                                } else {
                                    response
                                };
                                if response.double_clicked() {
                                    start_edit = Some((index, c));
                                } else if response.clicked() {
                                    picked = Some((index, c));
                                }
                                response.context_menu(|ui| {
                                    if ui.button("Edit Cell").clicked() {
                                        start_edit = Some((index, c));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui.button("Insert Row Below").clicked() {
                                        row_action = Some((index, true));
                                        ui.close();
                                    }
                                    if ui.button("Delete Row").clicked() {
                                        row_action = Some((index, false));
                                        ui.close();
                                    }
                                });
                            }
                        });
                    });
            });

        self.editing = editing;
        if cancel {
            self.editing = None;
        }
        if let Some((record, col, text, next)) = commit {
            self.editing = None;
            actions.extend(self.cell_edit(record, col, &text).map(CsvAction::Edit));
            if next && col + 1 < self.columns {
                self.begin_edit(record, col + 1, None);
            }
        }
        if let Some((record, col)) = picked {
            self.selected = Some((record, col));
            if let Some(&pos) = self.records[record].starts.get(col) {
                actions.push(CsvAction::Jump(pos));
            }
        }
        if let Some((record, col)) = start_edit {
            self.begin_edit(record, col, None);
        }
        match row_action {
            Some((record, true)) => {
                actions.push(CsvAction::Edit(self.insert_row_edit(Some(record))))
            }
            Some((record, false)) => {
                self.selected = None;
                actions.extend(self.delete_row_edit(record).map(CsvAction::Edit));
            }
            None => {}
        }
        if let Some(c) = sort_click {
            self.sort = Sort::cycle(self.sort, c);
        }
        actions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(records: &[Record]) -> Vec<Vec<&str>> {
        records
            .iter()
            .map(|r| r.fields.iter().map(String::as_str).collect())
            .collect()
    }

    #[test]
    fn plain_records_split_on_the_delimiter() {
        let r = parse("a,b,c\n1,2,3\n", ',');
        assert_eq!(fields(&r), vec![vec!["a", "b", "c"], vec!["1", "2", "3"]]);
    }

    #[test]
    fn a_missing_final_line_end_keeps_the_last_record() {
        assert_eq!(
            fields(&parse("a,b\n1,2", ',')),
            vec![vec!["a", "b"], vec!["1", "2"]]
        );
    }

    #[test]
    fn crlf_line_ends_leave_no_carriage_return() {
        assert_eq!(
            fields(&parse("a,b\r\n1,2\r\n", ',')),
            vec![vec!["a", "b"], vec!["1", "2"]]
        );
    }

    #[test]
    fn quoted_fields_hold_delimiters_quotes_and_line_breaks() {
        let r = parse(
            "name,note\n\"Doe, John\",\"said \"\"hi\"\"\nthen left\"\nx,y\n",
            ',',
        );
        assert_eq!(
            fields(&r),
            vec![
                vec!["name", "note"],
                vec!["Doe, John", "said \"hi\"\nthen left"],
                vec!["x", "y"],
            ]
        );
    }

    #[test]
    fn empty_fields_are_kept() {
        assert_eq!(fields(&parse("a,,c,\n", ',')), vec![vec!["a", "", "c", ""]]);
    }

    #[test]
    fn fields_know_where_they_start_in_the_source() {
        let r = parse("id;name\n1;\"Dé, a\"\n2;b", ';');
        assert_eq!(
            r[1].starts,
            vec![Pos { line: 1, col: 0 }, Pos { line: 1, col: 2 }]
        );
        // After a multi-line quoted field the lines still count.
        let r = parse("\"a\nb\",c\nd,e", ',');
        assert_eq!(
            r[0].starts,
            vec![Pos { line: 0, col: 0 }, Pos { line: 1, col: 3 }]
        );
        assert_eq!(r[1].starts[1], Pos { line: 2, col: 2 });
    }

    #[test]
    fn the_delimiter_is_sniffed_from_the_content() {
        assert_eq!(sniff_delimiter(None, "a,b,c\n1,2,3\n"), ',');
        // French exports: semicolons, decimal commas.
        assert_eq!(
            sniff_delimiter(None, "nom;prix\npomme;1,50\npoire;2,10\n"),
            ';'
        );
        assert_eq!(sniff_delimiter(None, "a\tb\n1\t2\n"), '\t');
        assert_eq!(sniff_delimiter(None, "a|b|c\n1|2|3\n"), '|');
        // A comma inside quotes does not count.
        assert_eq!(sniff_delimiter(None, "\"x,y\";z\n\"1,2\";3\n"), ';');
        assert_eq!(sniff_delimiter(None, "single column\nvalue\n"), ',');
    }

    #[test]
    fn tsv_files_are_tab_separated() {
        assert_eq!(sniff_delimiter(Some(Path::new("data.TSV")), "a,b\n"), '\t');
        assert!(is_csv(Some(Path::new("x.csv"))));
        assert!(is_csv(Some(Path::new("x.Tsv"))));
        assert!(!is_csv(Some(Path::new("x.rs"))));
        assert!(!is_csv(None));
    }

    #[test]
    fn numbers_read_with_a_point_or_a_decimal_comma() {
        assert_eq!(number(" 12 "), Some(12.0));
        assert_eq!(number("-3.5"), Some(-3.5));
        assert_eq!(number("2,75"), Some(2.75));
        assert_eq!(number("1e3"), Some(1000.0));
        assert_eq!(number("1,234.5"), None);
        assert_eq!(number("abc"), None);
        assert_eq!(number("inf"), None);
        assert_eq!(number(""), None);
    }

    #[test]
    fn a_column_is_numeric_when_every_filled_cell_is_a_number() {
        let rows = parse("1,a\n,b\n2.5,3\n", ',');
        assert!(is_numeric(&rows, 0));
        assert!(!is_numeric(&rows, 1));
        assert!(!is_numeric(&rows, 5));
    }

    #[test]
    fn rows_sort_by_a_column_numbers_as_numbers() {
        let rows = parse("10,b\n9,a\n,c\n100,B\n", ',');
        assert_eq!(visible_rows(&rows, "", None), vec![0, 1, 2, 3]);
        assert_eq!(
            visible_rows(&rows, "", Some(Sort::Ascending(0))),
            vec![1, 0, 3, 2]
        );
        assert_eq!(
            visible_rows(&rows, "", Some(Sort::Descending(0))),
            vec![3, 0, 1, 2]
        );
        // Text ignores case; ties keep the file's order.
        assert_eq!(
            visible_rows(&rows, "", Some(Sort::Ascending(1))),
            vec![1, 0, 3, 2]
        );
    }

    #[test]
    fn the_filter_keeps_rows_with_a_matching_cell() {
        let rows = parse("Paris,FR\nLyon,FR\nBerlin,DE\n", ',');
        assert_eq!(visible_rows(&rows, "fr", None), vec![0, 1]);
        assert_eq!(visible_rows(&rows, " BER ", None), vec![2]);
        assert_eq!(visible_rows(&rows, "zzz", None), Vec::<usize>::new());
    }

    /// `text` with `edit` made.
    fn apply(text: &str, edit: &TextEdit) -> String {
        let index = |p: Pos| -> usize {
            let mut line_start = 0;
            for (n, l) in text.split_inclusive('\n').enumerate() {
                if n == p.line {
                    return line_start + p.col;
                }
                line_start += l.chars().count();
            }
            line_start + p.col
        };
        let chars: Vec<char> = text.chars().collect();
        let (a, b) = (index(edit.start), index(edit.end));
        let mut out: String = chars[..a].iter().collect();
        out.push_str(&edit.text);
        out.extend(&chars[b..]);
        out
    }

    fn view_of(text: &str) -> CsvView {
        let mut view = CsvView::default();
        view.update(Path::new("data.csv"), 0, text.len(), || text.to_string());
        view
    }

    /// A view of `text` (as `data.csv`) drawn frame by frame; its edits are
    /// made to `text`, parsed again, as the editor holding it would.
    struct Harness {
        ctx: egui::Context,
        view: CsvView,
        text: String,
        version: i32,
        time: f64,
        /// The cursor positions asked for.
        jumps: Vec<Pos>,
    }

    impl Harness {
        fn new(text: &str) -> Self {
            Self {
                ctx: egui::Context::default(),
                view: view_of(text),
                text: text.to_string(),
                version: 0,
                time: 0.0,
                jumps: Vec::new(),
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> (Vec<(String, egui::Rect)>, Option<Pos>) {
            use crate::test_frame::{RunFrame, ShowCtx};
            // Short enough for two clicks to make a double-click.
            self.time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let palette =
                crate::ui::theme::Palette::from_ui(unicorns_ui::Palette::family(egui::Theme::Dark));
            let view = &mut self.view;
            let mut actions = Vec::new();
            let out = self.ctx.run_test(input, |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    actions = view.show(ui, &palette);
                });
            });
            let mut clicked = None;
            for a in actions {
                match a {
                    CsvAction::Jump(p) => {
                        clicked = Some(p);
                        self.jumps.push(p);
                    }
                    CsvAction::Edit(e) => {
                        self.text = apply(&self.text, &e);
                        self.version += 1;
                        let text = self.text.clone();
                        self.view
                            .update(Path::new("data.csv"), self.version, text.len(), || text);
                    }
                }
            }
            let mut texts = Vec::new();
            fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
                match s {
                    egui::Shape::Text(t) => out.push((
                        t.galley.text().to_string(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                    )),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                    _ => {}
                }
            }
            for c in &out.shapes {
                walk(&c.shape, &mut texts);
            }
            (texts, clicked)
        }

        fn at(&mut self, label: &str) -> egui::Pos2 {
            // The first frames size the table: where it lands after them.
            self.frame(vec![]);
            self.frame(vec![]);
            let (texts, _) = self.frame(vec![]);
            texts
                .iter()
                .find(|(t, _)| t == label)
                .unwrap_or_else(|| panic!("{label:?} painted in {texts:?}"))
                .1
                .center()
        }

        /// Clicks the painted text `label`; returns the clicked cell.
        fn click(&mut self, label: &str) -> Option<Pos> {
            let at = self.at(label);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let a = self
                .frame(vec![egui::Event::PointerMoved(at), button(true)])
                .1;
            self.frame(vec![button(false)]).1.or(a)
        }

        /// Double-clicks the painted text `label`, then lets the field take
        /// the focus.
        fn double_click(&mut self, label: &str) {
            let at = self.at(label);
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(at), button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![]);
            self.frame(vec![]);
        }

        fn key(&mut self, key: egui::Key) {
            let ev = |pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![ev(true)]);
            self.frame(vec![ev(false)]);
            self.frame(vec![]);
        }

        /// Selects all of the focused field and types `text` over it.
        fn retype(&mut self, text: &str) {
            let all = egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            };
            self.frame(vec![
                egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
                all,
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
            ]);
            self.frame(vec![egui::Event::Text(text.into())]);
        }

        /// The painted texts, top to bottom, among `among`.
        fn column(&mut self, among: &[&str]) -> Vec<String> {
            let (mut texts, _) = self.frame(vec![]);
            texts.retain(|(t, _)| among.contains(&t.as_str()));
            texts.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
            texts.into_iter().map(|(t, _)| t).collect()
        }
    }

    const CITIES: &str = "city;population\nParis;2100000\nLyon;520000\nNantes;320000\n";

    #[test]
    fn the_table_shows_the_header_and_the_rows() {
        let mut h = Harness::new(CITIES);
        let (texts, _) = h.frame(vec![]);
        let painted = |s: &str| texts.iter().any(|(t, _)| t == s);
        assert!(painted("city"), "{texts:?}");
        assert!(painted("population"));
        assert!(painted("Lyon"));
        assert!(painted("320000"));
        assert!(painted("3 rows · 2 columns · semicolon"));
    }

    #[test]
    fn a_click_on_a_cell_gives_its_place_in_the_source() {
        let mut h = Harness::new(CITIES);
        assert_eq!(h.click("520000"), Some(Pos { line: 2, col: 5 }));
    }

    #[test]
    fn a_header_click_sorts_numbers_as_numbers() {
        let mut h = Harness::new(CITIES);
        let cities = ["Paris", "Lyon", "Nantes"];
        assert_eq!(h.column(&cities), ["Paris", "Lyon", "Nantes"]);
        h.click("population");
        assert_eq!(h.column(&cities), ["Nantes", "Lyon", "Paris"]);
        h.click("population ▲");
        assert_eq!(h.column(&cities), ["Paris", "Lyon", "Nantes"]);
    }

    #[test]
    fn without_a_header_row_the_columns_are_numbered() {
        let mut h = Harness::new(CITIES);
        h.view.header = false;
        let (texts, _) = h.frame(vec![]);
        assert!(texts.iter().any(|(t, _)| t == "Column 1"));
        assert!(texts.iter().any(|(t, _)| t == "city"));
        assert!(texts
            .iter()
            .any(|(t, _)| t == "4 rows · 2 columns · semicolon"));
    }

    #[test]
    fn the_filter_narrows_the_rows_and_says_so() {
        let mut h = Harness::new(CITIES);
        h.view.filter = "an".into();
        let (texts, _) = h.frame(vec![]);
        assert!(texts.iter().any(|(t, _)| t == "Nantes"));
        assert!(!texts.iter().any(|(t, _)| t == "Lyon"));
        assert!(texts
            .iter()
            .any(|(t, _)| t == "1 of 3 rows · 2 columns · semicolon"));
    }

    #[test]
    fn an_edit_of_the_source_is_parsed_again() {
        let mut view = CsvView::default();
        view.update(Path::new("a.csv"), 1, 3, || "a,b".into());
        assert_eq!(view.records.len(), 1);
        view.update(Path::new("a.csv"), 1, 3, || unreachable!("same source"));
        view.update(Path::new("a.csv"), 2, 7, || "a,b\n1,2".into());
        assert_eq!(view.records.len(), 2);
    }

    #[test]
    fn a_header_click_cycles_ascending_descending_off() {
        let s = Sort::cycle(None, 2);
        assert_eq!(s, Some(Sort::Ascending(2)));
        let s = Sort::cycle(s, 2);
        assert_eq!(s, Some(Sort::Descending(2)));
        assert_eq!(Sort::cycle(s, 2), None);
        assert_eq!(
            Sort::cycle(Some(Sort::Descending(1)), 0),
            Some(Sort::Ascending(0))
        );
    }

    #[test]
    fn a_field_ends_where_its_text_does() {
        let r = parse("a,\"b,c\",d\r\ne,f", ',');
        assert_eq!(r[0].ends[0], Pos { line: 0, col: 1 });
        assert_eq!(
            r[0].ends[1],
            Pos { line: 0, col: 7 },
            "the closing quote in"
        );
        assert_eq!(r[0].ends[2], Pos { line: 0, col: 9 }, "before the \\r");
        assert_eq!(r[1].ends[1], Pos { line: 1, col: 3 });
    }

    #[test]
    fn a_value_is_quoted_only_when_it_has_to_be() {
        assert_eq!(quote("plain", ','), "plain");
        assert_eq!(quote("a,b", ','), "\"a,b\"");
        assert_eq!(quote("a,b", ';'), "a,b");
        assert_eq!(quote("say \"hi\"", ','), "\"say \"\"hi\"\"\"");
        assert_eq!(quote("two\nlines", ','), "\"two\nlines\"");
        assert_eq!(quote(" padded", ','), "\" padded\"");
    }

    #[test]
    fn a_cell_edit_replaces_just_its_field() {
        let text = "name,note\nAda,\"x, y\"\nBob,z\n";
        let view = view_of(text);
        let e = view.cell_edit(1, 1, "plain").unwrap();
        assert_eq!(apply(text, &e), "name,note\nAda,plain\nBob,z\n");
        let e = view.cell_edit(2, 0, "Bo, b").unwrap();
        assert_eq!(apply(text, &e), "name,note\nAda,\"x, y\"\n\"Bo, b\",z\n");
        assert_eq!(view.cell_edit(2, 1, "z"), None, "unchanged");
    }

    #[test]
    fn a_cell_past_the_end_of_a_short_record_adds_the_fields() {
        let text = "a,b,c\n1\n";
        let view = view_of(text);
        let e = view.cell_edit(1, 2, "3").unwrap();
        assert_eq!(apply(text, &e), "a,b,c\n1,,3\n");
    }

    #[test]
    fn rows_are_inserted_and_deleted_whole() {
        let text = "a,b\n1,2\n3,4\n";
        let view = view_of(text);
        assert_eq!(
            apply(text, &view.insert_row_edit(Some(1))),
            "a,b\n1,2\n,\n3,4\n"
        );
        assert_eq!(
            apply(text, &view.insert_row_edit(None)),
            "a,b\n1,2\n3,4\n,\n"
        );
        assert_eq!(apply(text, &view.delete_row_edit(1).unwrap()), "a,b\n3,4\n");
        assert_eq!(apply(text, &view.delete_row_edit(2).unwrap()), "a,b\n1,2\n");
        let one = "only\n";
        assert_eq!(apply(one, &view_of(one).delete_row_edit(0).unwrap()), "\n");
        assert_eq!(apply("", &view_of("").insert_row_edit(None)), "");
    }

    #[test]
    fn a_double_click_edits_a_cell_and_enter_writes_it_to_the_source() {
        let mut h = Harness::new(CITIES);
        h.double_click("Lyon");
        h.retype("Lille");
        h.key(egui::Key::Enter);
        assert_eq!(
            h.text,
            "city;population\nParis;2100000\nLille;520000\nNantes;320000\n"
        );
        let (texts, _) = h.frame(vec![]);
        assert!(
            texts.iter().any(|(t, _)| t == "Lille"),
            "the table shows it"
        );
    }

    #[test]
    fn escape_drops_the_edit() {
        let mut h = Harness::new(CITIES);
        h.double_click("Lyon");
        h.retype("Lille");
        h.key(egui::Key::Escape);
        assert_eq!(h.text, CITIES);
    }

    #[test]
    fn tab_writes_the_cell_and_edits_the_next_one() {
        let mut h = Harness::new(CITIES);
        h.double_click("Lyon");
        h.retype("Lille");
        h.key(egui::Key::Tab);
        h.frame(vec![]);
        h.retype("230000");
        h.key(egui::Key::Enter);
        assert_eq!(
            h.text,
            "city;population\nParis;2100000\nLille;230000\nNantes;320000\n"
        );
    }

    #[test]
    fn a_picked_cell_is_moved_with_the_arrows_and_edited_by_typing() {
        let mut h = Harness::new(CITIES);
        h.click("Paris");
        h.key(egui::Key::ArrowDown);
        h.key(egui::Key::ArrowRight);
        h.frame(vec![egui::Event::Text("9".into())]);
        h.frame(vec![]);
        h.frame(vec![]);
        h.key(egui::Key::Enter);
        assert_eq!(
            h.text,
            "city;population\nParis;2100000\nLyon;9\nNantes;320000\n"
        );
    }

    #[test]
    fn delete_empties_the_picked_cell() {
        let mut h = Harness::new(CITIES);
        h.click("Nantes");
        h.key(egui::Key::Delete);
        assert_eq!(
            h.text,
            "city;population\nParis;2100000\nLyon;520000\n;320000\n"
        );
    }

    #[test]
    fn the_row_button_adds_an_empty_row() {
        let mut h = Harness::new(CITIES);
        let at = h.at(&format!("{} Row", egui_phosphor::regular::PLUS));
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(vec![egui::Event::PointerMoved(at), button(true)]);
        h.frame(vec![button(false)]);
        assert_eq!(h.text, format!("{CITIES};\n"));
    }
}
