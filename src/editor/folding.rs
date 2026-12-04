use super::buffer::Buffer;

/// Compute foldable regions from buffer by indent level.
/// Returns list of `(start_line, end_line)`.
///
/// A region runs from a line to the last line before the next non-blank line
/// indented as much or less. Each line's indent is read once and the next
/// such line found with a stack: linear in the document, which matters for
/// big files (the former scan was quadratic in the nesting).
pub(super) fn compute_fold_regions(buffer: &Buffer) -> Vec<(usize, usize)> {
    let total = buffer.num_lines();
    let indent = |i: usize| -> Option<usize> {
        let line = buffer.line(i);
        if line.trim().is_empty() {
            return None;
        }
        let tabs = line.chars().take_while(|&c| c == '\t').count();
        let spaces = line.chars().take_while(|&c| c == ' ').count();
        Some(tabs.max(spaces / 2))
    };
    let indents: Vec<Option<usize>> = (0..total).map(indent).collect();
    // next_le[i]: the next non-blank line after i indented <= line i.
    let mut next_le = vec![None; total];
    let mut stack: Vec<usize> = Vec::new();
    for i in (0..total).rev() {
        let Some(ind) = indents[i] else {
            continue;
        };
        while stack
            .last()
            .is_some_and(|&j| indents[j].is_some_and(|d| d > ind))
        {
            stack.pop();
        }
        next_le[i] = stack.last().copied();
        stack.push(i);
    }
    // Longest region starting on each line: indentation blocks, and the lines
    // between a `{` `(` `[` and its closing bracket (that line stays shown).
    let mut longest: std::collections::BTreeMap<usize, usize> = Default::default();
    for i in 0..total.saturating_sub(1) {
        if indents[i].is_none() {
            continue;
        }
        let end = next_le[i].unwrap_or(total) - 1;
        if end > i + 1 {
            longest.insert(i, end);
        }
    }
    for b in bracket_blocks(buffer) {
        if b.close.0 >= b.open.0 + 2 {
            let end = longest.entry(b.open.0).or_insert(0);
            *end = (*end).max(b.close.0 - 1);
        }
    }
    longest.into_iter().collect()
}

/// A pair of matching brackets: `(row, col)` of the opening and closing char.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct BracketBlock {
    pub open: (usize, usize),
    pub close: (usize, usize),
}

/// Every `{}` `()` `[]` pair spanning more than one line, outside strings and
/// comments. Strings end with their line (an odd quote in prose doesn't hide
/// the rest of the file); `/* */` comments run across lines. A closing bracket
/// that doesn't match the innermost open one is ignored.
pub(super) fn bracket_blocks(buffer: &Buffer) -> Vec<BracketBlock> {
    let mut blocks = Vec::new();
    let mut stack: Vec<(char, (usize, usize))> = Vec::new();
    let mut in_block_comment = false;
    for row in 0..buffer.num_lines() {
        let chars: Vec<char> = buffer.line(row).chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            if in_block_comment {
                if c == '*' && next == Some('/') {
                    in_block_comment = false;
                    i += 1;
                }
                i += 1;
                continue;
            }
            match c {
                '/' if next == Some('/') => break,
                '/' if next == Some('*') => {
                    in_block_comment = true;
                    i += 1;
                }
                '"' => {
                    // Skip to the closing quote, or the end of the line.
                    i += 1;
                    while i < chars.len() && chars[i] != '"' {
                        if chars[i] == '\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                }
                '\'' => {
                    // A char literal ('x', '\n', '\u{7b}'); a lone quote (a
                    // lifetime, an apostrophe) is just skipped.
                    if let Some(len) = char_literal_len(&chars[i..]) {
                        i += len - 1;
                    }
                }
                '{' | '(' | '[' => stack.push((c, (row, i))),
                '}' | ')' | ']' => {
                    let opener = match c {
                        '}' => '{',
                        ')' => '(',
                        _ => '[',
                    };
                    if stack.last().is_some_and(|&(o, _)| o == opener) {
                        let (_, open) = stack.pop().expect("checked above");
                        if open.0 < row {
                            blocks.push(BracketBlock {
                                open,
                                close: (row, i),
                            });
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    blocks
}

/// Length of the char literal at the start of `s` (which begins with `'`).
fn char_literal_len(s: &[char]) -> Option<usize> {
    if s.get(1) == Some(&'\\') {
        // An escape: up to the next quote, within a short distance.
        (3..s.len().min(12)).find(|&j| s[j] == '\'').map(|j| j + 1)
    } else if s.len() > 2 && s[2] == '\'' {
        Some(3)
    } else {
        None
    }
}

/// The innermost multi-line bracket block holding `(row, col)`: the cursor is
/// after its opening bracket and not after its closing one, or anywhere on
/// the opening bracket's line. Only blocks hiding at least one line count.
pub(super) fn enclosing_block(buffer: &Buffer, row: usize, col: usize) -> Option<BracketBlock> {
    bracket_blocks(buffer)
        .into_iter()
        .filter(|b| b.close.0 >= b.open.0 + 2)
        .filter(|b| row == b.open.0 || (b.open < (row, col) && (row, col) <= b.close))
        .max_by_key(|b| b.open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regions(src: &str) -> Vec<(usize, usize)> {
        compute_fold_regions(&Buffer::from_str(src))
    }

    #[test]
    fn simple_block_folds_its_body() {
        assert_eq!(regions("fn a() {\n    x();\n    y();\n}"), vec![(0, 2)]);
    }

    #[test]
    fn nested_blocks_produce_nested_regions() {
        let src = "fn a() {\n    if x {\n        y();\n        z();\n    }\n}";
        assert_eq!(regions(src), vec![(0, 4), (1, 3)]);
    }

    #[test]
    fn single_nested_line_is_not_foldable() {
        assert!(regions("a\n  b\nc").is_empty());
    }

    #[test]
    fn blank_lines_are_skipped_and_do_not_end_a_region() {
        assert_eq!(regions("\nfn\n    a\n\n    b\nend"), vec![(1, 4)]);
    }

    #[test]
    fn tabs_count_as_one_level_and_single_spaces_do_not() {
        assert_eq!(regions("a\n\tb\n\tc"), vec![(0, 2)]);
        assert!(
            regions("a\n b\n c").is_empty(),
            "1 space < one indent level"
        );
        assert_eq!(regions("a\n  b\n  c"), vec![(0, 2)]);
    }

    fn blocks(src: &str) -> Vec<((usize, usize), (usize, usize))> {
        bracket_blocks(&Buffer::from_str(src))
            .into_iter()
            .map(|b| (b.open, b.close))
            .collect()
    }

    #[test]
    fn multi_line_brackets_of_every_kind_are_blocks() {
        let src = "call(\n  a,\n  [\n    1,\n  ],\n)\n{ x }";
        assert_eq!(blocks(src), vec![((2, 2), (4, 2)), ((0, 4), (5, 0))]);
    }

    #[test]
    fn brackets_in_strings_comments_and_char_literals_are_ignored() {
        let src = "a(\n \"(\" // (\n /* {\n } */ '(' '\\u{28}' 'a\n)";
        assert_eq!(blocks(src), vec![((0, 1), (4, 0))]);
    }

    #[test]
    fn an_unmatched_closing_bracket_is_ignored() {
        assert_eq!(blocks("[\n)\n]"), vec![((0, 0), (2, 0))]);
    }

    #[test]
    fn bracket_blocks_fold_even_without_indentation() {
        // Unindented body: only the brackets make it foldable; `)` stays shown.
        assert_eq!(regions("f(\na,\nb\n)\nend"), vec![(0, 2)]);
        assert_eq!(regions("x = [\n1\n]"), vec![(0, 1)]);
        // Adjacent lines hide nothing.
        assert!(regions("f(a,\nb)").is_empty());
    }

    #[test]
    fn a_line_keeps_its_longest_region() {
        // The indentation block of line 0 ends at 1; its bracket block at 2.
        assert_eq!(regions("f(\n  a,\nb,\n)"), vec![(0, 2)]);
    }

    #[test]
    fn the_enclosing_block_is_the_innermost_around_the_cursor() {
        let src = "fn a() {\n  g(\n    1,\n  );\n  x;\n}";
        let b = Buffer::from_str(src);
        // Inside g( ... ): the parentheses.
        assert_eq!(enclosing_block(&b, 2, 4).map(|b| b.open), Some((1, 3)));
        // On line `x;`: the braces.
        assert_eq!(enclosing_block(&b, 4, 2).map(|b| b.open), Some((0, 7)));
        // Anywhere on an opening line, even before its bracket.
        assert_eq!(enclosing_block(&b, 1, 0).map(|b| b.open), Some((1, 3)));
        assert_eq!(enclosing_block(&b, 0, 0).map(|b| b.open), Some((0, 7)));
        // After the closing brace: nothing.
        assert_eq!(enclosing_block(&b, 5, 1), None);
    }

    #[test]
    fn trivial_buffers_have_no_regions() {
        assert!(regions("").is_empty());
        assert!(regions("one line").is_empty());
        assert!(regions("a\nb\nc").is_empty());
    }
}
