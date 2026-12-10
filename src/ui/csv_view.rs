//! CSV / TSV preview: the file parsed (RFC 4180 quoting, the delimiter
//! sniffed) and shown as a table next to its source, as the Markdown preview
//! is. Columns sort and resize, rows filter, and a click on a cell puts the
//! editor's cursor on that cell in the source.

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

/// One record: its fields, unquoted, and where each starts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub fields: Vec<String>,
    pub starts: Vec<Pos>,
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
    let end_field = |record: &mut Record, field: &mut String, start: Pos| {
        record.fields.push(std::mem::take(field));
        record.starts.push(start);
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
        match c {
            c if c == delimiter => {
                end_field(&mut record, &mut field, start);
                at_field_start = true;
                col += 1;
            }
            '\r' if chars.peek() == Some(&'\n') => col += 1,
            '\n' => {
                end_field(&mut record, &mut field, start);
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
        end_field(&mut record, &mut field, start);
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

    /// Draws the toolbar and the table. Returns where the clicked cell
    /// starts in the source, if one was clicked.
    pub fn show(&mut self, ui: &mut egui::Ui, palette: &crate::ui::theme::Palette) -> Option<Pos> {
        use egui::{Align, Layout, RichText};
        use egui_extras::{Column, TableBuilder};

        let char_width =
            ui.fonts_mut(|f| f.glyph_width(&egui::TextStyle::Body.resolve(ui.style()), 'm'));
        self.refresh_order(char_width);

        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.header, "Header row")
                        .on_hover_text("Use the first row as the column names");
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
            return None;
        }

        let (head, body) = self.split();
        let row_height = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
        let mut clicked = None;
        let mut sort_click = None;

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
                            // The number of the record in the file (the header is 1).
                            let number = i + 1 + usize::from(head.is_some());
                            row.col(|ui| {
                                ui.label(
                                    RichText::new(number.to_string())
                                        .small()
                                        .color(palette.text_muted),
                                );
                            });
                            for c in 0..self.columns {
                                let field = record.fields.get(c).map(String::as_str).unwrap_or("");
                                let (_, response) = row.col(|ui| {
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
                                if response.clicked() {
                                    clicked =
                                        record.starts.get(c).or(record.starts.first()).copied();
                                }
                            }
                        });
                    });
            });

        if let Some(c) = sort_click {
            self.sort = Sort::cycle(self.sort, c);
        }
        clicked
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

    /// A view of `text` (as `data.csv`), drawn for a few frames with
    /// `events` in the last one; the texts painted and the clicked cell.
    struct Harness {
        ctx: egui::Context,
        view: CsvView,
        time: f64,
    }

    impl Harness {
        fn new(text: &str) -> Self {
            let mut view = CsvView::default();
            view.update(Path::new("data.csv"), 0, text.len(), || text.to_string());
            Self {
                ctx: egui::Context::default(),
                view,
                time: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> (Vec<(String, egui::Rect)>, Option<Pos>) {
            use crate::test_frame::{RunFrame, ShowCtx};
            self.time += 0.5;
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
            let mut clicked = None;
            let out = self.ctx.run_test(input, |ctx| {
                egui::CentralPanel::default().show_ctx(ctx, |ui| {
                    clicked = view.show(ui, &palette);
                });
            });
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

        /// Clicks the painted text `label`; returns the clicked cell.
        fn click(&mut self, label: &str) -> Option<Pos> {
            let (texts, _) = self.frame(vec![]);
            let at = texts
                .iter()
                .find(|(t, _)| t == label)
                .unwrap_or_else(|| panic!("{label:?} painted in {texts:?}"))
                .1
                .center();
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(at), button(true)]);
            self.frame(vec![button(false)]).1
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
}

#[cfg(test)]
mod panel_tests {
    use super::*;
    use crate::test_frame::RunFrame;

    /// The CSV view in a resizable right panel of a 1200pt window, beside
    /// an editor; one frame with `events`, the panel's outer width.
    struct PanelHarness {
        ctx: egui::Context,
        view: CsvView,
        time: f64,
    }

    impl PanelHarness {
        fn frame(&mut self, events: Vec<egui::Event>) -> f32 {
            self.time += 0.1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 700.0),
                )),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let palette =
                crate::ui::theme::Palette::from_ui(unicorns_ui::Palette::family(egui::Theme::Dark));
            let view = &mut self.view;
            let mut width = 0.0;
            self.ctx.run_test(input, |ctx| {
                ctx.root_ui(|root| {
                    egui::Panel::right("csv_preview")
                        .resizable(true)
                        .default_size(600.0)
                        .min_size(280.0)
                        .frame(egui::Frame::new())
                        .show(root, |ui| {
                            width = ui.max_rect().width();
                            view.show(ui, &palette);
                        });
                    egui::CentralPanel::default().show(root, |ui| ui.label("editor"));
                });
            });
            width
        }

        /// Drags the panel's edge from `from` to `to` (x).
        fn drag(&mut self, from: f32, to: f32) -> f32 {
            let at = |x: f32| egui::pos2(x, 300.0);
            let button = |x: f32, pressed| egui::Event::PointerButton {
                pos: at(x),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            self.frame(vec![egui::Event::PointerMoved(at(from))]);
            self.frame(vec![button(from, true)]);
            let steps = 5;
            for i in 1..=steps {
                let x = from + (to - from) * i as f32 / steps as f32;
                self.frame(vec![egui::Event::PointerMoved(at(x))]);
            }
            self.frame(vec![button(to, false)]);
            self.frame(vec![])
        }
    }

    #[test]
    fn a_table_wider_than_its_panel_scrolls_and_the_panel_still_resizes() {
        let mut text = String::from("id,name,email,city,country,phone,company,job,notes,amount\n");
        for i in 0..100 {
            text.push_str(&format!(
                "{i},Name {i},user{i}@example.com,Some City,France,+33 6 00 00 {i},\
                 Company {i},Software engineer,Some rather long notes on row {i},{i}.50\n"
            ));
        }
        let mut view = CsvView::default();
        view.update(Path::new("wide.csv"), 0, text.len(), || text.clone());
        let mut h = PanelHarness {
            ctx: egui::Context::default(),
            view,
            time: 0.0,
        };
        // Within the panel's 1pt separator.
        let near = |got: f32, want: f32, what: &str| {
            assert!((got - want).abs() <= 1.0, "{what}: {got}, not {want}");
        };
        for _ in 0..3 {
            near(h.frame(vec![]), 600.0, "the table does not widen it");
        }
        near(h.drag(600.0, 400.0), 800.0, "wider");
        near(h.drag(400.0, 700.0), 500.0, "narrower");
    }
}
