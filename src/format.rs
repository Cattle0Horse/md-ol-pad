use std::collections::BTreeMap;

use markdown::{Constructs, ParseOptions, mdast::Node, to_mdast};

use crate::{
    FormatOptions, FormatResult,
    mask::{check_balanced_js, mask_container_directives, mask_mdx_non_markdown, strip_bom},
};

#[derive(Debug, Clone, Copy)]
struct LineInfo {
    start: usize,
    content_end: usize,
}

#[derive(Debug, Clone)]
struct TextEdit {
    start: usize,
    end: usize,
    replacement: String,
}

#[derive(Debug)]
struct ParsedItem {
    start_offset: usize,
    start_line: usize,
    end_line: usize,
    raw_digits_len: usize,
    numeric_value: u64,
}

pub(crate) fn format_ordered_lists(content: &str, options: FormatOptions) -> FormatResult {
    let (bom, body) = strip_bom(content);
    if body.is_empty() {
        return FormatResult {
            content: content.to_string(),
            changed: false,
        };
    }

    let directive_masked = mask_container_directives(body);
    let tree = parse_markdown_ast(&directive_masked, options.mdx);
    let edits = collect_ordered_list_edits(&tree, body);

    if edits.is_empty() {
        return FormatResult {
            content: content.to_string(),
            changed: false,
        };
    }

    let updated_body = apply_edits(body, edits);
    let mut next = String::with_capacity(bom.len() + updated_body.len());
    next.push_str(bom);
    next.push_str(&updated_body);

    let changed = next != content;
    FormatResult {
        content: next,
        changed,
    }
}

fn base_markdown_constructs() -> Constructs {
    Constructs {
        frontmatter: true,
        math_flow: true,
        math_text: true,
        gfm_footnote_definition: true,
        gfm_strikethrough: true,
        gfm_table: true,
        gfm_task_list_item: true,
        ..Constructs::default()
    }
}

fn mdx_constructs() -> Constructs {
    Constructs {
        frontmatter: true,
        math_flow: true,
        math_text: true,
        gfm_footnote_definition: true,
        gfm_strikethrough: true,
        gfm_table: true,
        gfm_task_list_item: true,
        ..Constructs::mdx()
    }
}

fn parse_markdown_ast(input: &str, mdx: bool) -> Node {
    if mdx {
        let mdx_options = ParseOptions {
            constructs: mdx_constructs(),
            mdx_esm_parse: Some(Box::new(check_balanced_js)),
            mdx_expression_parse: Some(Box::new(|value, _kind| check_balanced_js(value))),
            ..ParseOptions::default()
        };
        if let Ok(tree) = to_mdast(input, &mdx_options) {
            return tree;
        }

        // Fall back to byte-preserving JSX/ESM masking + standard Markdown when a document
        // contains non-standard MDX fragments (e.g. HTML comments or unescaped `<`).
        let fallback_masked = mask_mdx_non_markdown(input);
        let standard_options = ParseOptions {
            constructs: base_markdown_constructs(),
            ..ParseOptions::default()
        };
        return to_mdast(&fallback_masked, &standard_options)
            .expect("standard Markdown parsing without MDX cannot fail");
    }

    let standard_options = ParseOptions {
        constructs: base_markdown_constructs(),
        ..ParseOptions::default()
    };
    to_mdast(input, &standard_options).expect("standard Markdown parsing cannot fail")
}

/// Builds a 0-indexed line table matching `markdown-rs`'s `Location` line-splitting rules
/// (`\r\n`, `\n`, and standalone `\r`).
fn build_line_index(text: &str) -> Vec<LineInfo> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'\r' {
            lines.push(LineInfo {
                start,
                content_end: i,
            });
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            lines.push(LineInfo {
                start,
                content_end: i,
            });
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }

    lines.push(LineInfo {
        start,
        content_end: bytes.len(),
    });
    lines
}

fn parse_ordered_marker(slice: &str) -> Option<(usize, u64)> {
    let bytes = slice.as_bytes();
    let digit_len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 0 || digit_len > 9 {
        return None;
    }
    let delim = *bytes.get(digit_len)?;
    if delim != b'.' && delim != b')' {
        return None;
    }
    let value = slice[..digit_len].parse::<u64>().ok()?;
    Some((digit_len, value))
}

fn digit_width(value: u64) -> usize {
    if value == 0 {
        return 1;
    }
    let mut n = value;
    let mut width = 0;
    while n > 0 {
        width += 1;
        n /= 10;
    }
    width
}

fn visual_column(prefix: &str) -> usize {
    let mut col = 0;
    for ch in prefix.chars() {
        if ch == '\t' {
            col += 4 - (col % 4);
        } else {
            col += 1;
        }
    }
    col
}

/// Returns `(byte_len, visual_cols)` of leading horizontal whitespace (`' '` / `'\t'`) starting
/// at `from`, accounting for CommonMark 4-column tab stops relative to `start_col`.
fn leading_ws_columns(line: &[u8], from: usize, start_col: usize) -> (usize, usize) {
    let mut byte_len = 0;
    let mut col = start_col;
    while from + byte_len < line.len() {
        match line[from + byte_len] {
            b' ' => col += 1,
            b'\t' => col += 4 - (col % 4),
            _ => break,
        }
        byte_len += 1;
    }
    (byte_len, col - start_col)
}

fn required_content_indent_cols(
    line: &[u8],
    prefix_col: usize,
    marker_end_offset: usize,
    marker_end_col: usize,
) -> usize {
    let mut post_cols = leading_ws_columns(line, marker_end_offset, marker_end_col).1;
    if is_blank_after(line, marker_end_offset) || post_cols >= 5 || post_cols == 0 {
        post_cols = 1;
    }
    (marker_end_col - prefix_col) + post_cols
}

fn offset_after_blockquotes(line: &[u8], blockquote_depth: usize) -> Option<usize> {
    if blockquote_depth == 0 {
        return Some(0);
    }
    let mut cursor = 0usize;
    let mut seen = 0usize;
    while cursor < line.len() && seen < blockquote_depth {
        while cursor < line.len() && (line[cursor] == b' ' || line[cursor] == b'\t') {
            cursor += 1;
        }
        if cursor >= line.len() || line[cursor] != b'>' {
            return None;
        }
        cursor += 1;
        seen += 1;
    }
    if seen == blockquote_depth {
        Some(cursor)
    } else {
        None
    }
}

/// Finds the byte offset immediately after the innermost enclosing blockquote `>` on a list
/// item's opening line, allowing preceding outer list markers on the same line (e.g. `- > 1.`).
fn first_line_prefix_offset(
    line: &[u8],
    marker_in_line: usize,
    blockquote_depth: usize,
) -> Option<usize> {
    if blockquote_depth == 0 {
        return Some(0);
    }
    line[..marker_in_line]
        .iter()
        .rposition(|&b| b == b'>')
        .map(|idx| idx + 1)
}

fn is_blank_after(line: &[u8], from: usize) -> bool {
    line[from..].iter().all(|b| *b == b' ' || *b == b'\t')
}

fn collect_ordered_list_edits(tree: &Node, body: &str) -> Vec<TextEdit> {
    let lines = build_line_index(body);
    let mut marker_edits = Vec::new();
    let mut indent_deltas: BTreeMap<(usize, usize), isize> = BTreeMap::new();

    visit_node(
        tree,
        0,
        false,
        body,
        &lines,
        &mut marker_edits,
        &mut indent_deltas,
    );

    let mut edits = marker_edits;
    let body_bytes = body.as_bytes();
    for ((line_index, prefix_offset), delta) in indent_deltas {
        if delta == 0 {
            continue;
        }
        let line_info = lines[line_index];
        let line = &body_bytes[line_info.start..line_info.content_end];
        let ws_start = line_info.start + prefix_offset;
        let prefix_col = visual_column(&body[line_info.start..ws_start]);
        let (ws_len, ws_cols) = leading_ws_columns(line, prefix_offset, prefix_col);
        let ws_end = ws_start + ws_len;
        let has_tab = line[prefix_offset..prefix_offset + ws_len].contains(&b'\t');

        if delta > 0 {
            // When leading indentation contains tabs, insert spaces after the tab prefix so a
            // following tab stop does not absorb the added spaces.
            let insert_at = if has_tab { ws_end } else { ws_start };
            edits.push(TextEdit {
                start: insert_at,
                end: insert_at,
                replacement: " ".repeat(delta as usize),
            });
        } else {
            let remove_cols = (-delta) as usize;
            if !has_tab {
                let removable = remove_cols.min(ws_len);
                if removable > 0 {
                    edits.push(TextEdit {
                        start: ws_start,
                        end: ws_start + removable,
                        replacement: String::new(),
                    });
                }
            } else {
                let trailing_spaces = line[prefix_offset..prefix_offset + ws_len]
                    .iter()
                    .rev()
                    .take_while(|&&b| b == b' ')
                    .count();
                if trailing_spaces >= remove_cols {
                    edits.push(TextEdit {
                        start: ws_end - remove_cols,
                        end: ws_end,
                        replacement: String::new(),
                    });
                } else {
                    let target_cols = ws_cols.saturating_sub(remove_cols);
                    edits.push(TextEdit {
                        start: ws_start,
                        end: ws_end,
                        replacement: " ".repeat(target_cols),
                    });
                }
            }
        }
    }

    edits
}

fn list_interrupts_paragraph(prev_sibling: Option<&Node>, node: &Node) -> bool {
    let (Some(Node::Paragraph(para)), Node::List(list)) = (prev_sibling, node) else {
        return false;
    };
    let (Some(para_pos), Some(list_pos)) = (para.position.as_ref(), list.position.as_ref()) else {
        return false;
    };
    list_pos.start.line <= para_pos.end.line + 1
}

fn visit_node(
    node: &Node,
    blockquote_depth: usize,
    interrupts_paragraph: bool,
    body: &str,
    lines: &[LineInfo],
    marker_edits: &mut Vec<TextEdit>,
    indent_deltas: &mut BTreeMap<(usize, usize), isize>,
) {
    if let Node::Blockquote(bq) = node {
        visit_children(
            &bq.children,
            blockquote_depth + 1,
            body,
            lines,
            marker_edits,
            indent_deltas,
        );
        return;
    }

    if let Node::List(list) = node
        && list.ordered
        && !list.children.is_empty()
    {
        collect_list_edits(
            &list.children,
            blockquote_depth,
            interrupts_paragraph,
            body,
            lines,
            marker_edits,
            indent_deltas,
        );
    }

    if let Some(children) = node.children() {
        visit_children(
            children,
            blockquote_depth,
            body,
            lines,
            marker_edits,
            indent_deltas,
        );
    }
}

fn visit_children(
    children: &[Node],
    blockquote_depth: usize,
    body: &str,
    lines: &[LineInfo],
    marker_edits: &mut Vec<TextEdit>,
    indent_deltas: &mut BTreeMap<(usize, usize), isize>,
) {
    for (idx, child) in children.iter().enumerate() {
        let prev = idx.checked_sub(1).and_then(|i| children.get(i));
        let interrupts = list_interrupts_paragraph(prev, child);
        visit_node(
            child,
            blockquote_depth,
            interrupts,
            body,
            lines,
            marker_edits,
            indent_deltas,
        );
    }
}

fn collect_list_edits(
    children: &[Node],
    blockquote_depth: usize,
    interrupts_paragraph: bool,
    body: &str,
    lines: &[LineInfo],
    marker_edits: &mut Vec<TextEdit>,
    indent_deltas: &mut BTreeMap<(usize, usize), isize>,
) {
    let mut parsed_items = Vec::with_capacity(children.len());
    let mut max_number = 0u64;

    for child in children {
        let Node::ListItem(item) = child else {
            return;
        };
        let Some(pos) = item.position.as_ref() else {
            return;
        };
        if pos.start.line == 0 || pos.end.line == 0 || pos.start.offset >= body.len() {
            return;
        }
        // `markdown-rs` may start `ListItem.position` at the leading indentation before the
        // list marker (e.g. `  1. item`). Advance across horizontal whitespace on the same line
        // to locate the actual numeric marker offset.
        let start_line = pos.start.line - 1;
        let line_content_end = lines.get(start_line).map_or(body.len(), |l| l.content_end);
        let mut marker_offset = pos.start.offset;
        let body_bytes = body.as_bytes();
        while marker_offset < line_content_end
            && (body_bytes[marker_offset] == b' ' || body_bytes[marker_offset] == b'\t')
        {
            marker_offset += 1;
        }
        let Some((raw_digits_len, numeric_value)) = parse_ordered_marker(&body[marker_offset..])
        else {
            return;
        };
        if numeric_value > max_number {
            max_number = numeric_value;
        }
        parsed_items.push(ParsedItem {
            start_offset: marker_offset,
            start_line,
            end_line: (pos.end.line - 1).min(lines.len().saturating_sub(1)),
            raw_digits_len,
            numeric_value,
        });
    }

    let target_width = digit_width(max_number);
    // In `markdown-rs` 1.0 / `micromark` (micromark/micromark#254), only a literal `1.` — not
    // `01.` — interrupts an immediately preceding paragraph without a blank line. Padding such a
    // list would collapse it into paragraph text and break idempotency/reversibility.
    if interrupts_paragraph && target_width > 1 {
        return;
    }

    let body_bytes = body.as_bytes();

    for entry in &parsed_items {
        let formatted_digits = format!("{:0width$}", entry.numeric_value, width = target_width);
        let delta = formatted_digits.len() as isize - entry.raw_digits_len as isize;
        if delta == 0 {
            continue;
        }

        marker_edits.push(TextEdit {
            start: entry.start_offset,
            end: entry.start_offset + entry.raw_digits_len,
            replacement: formatted_digits,
        });

        // Adjust continuation and nested child lines belonging to this list item so CommonMark
        // list nesting and column alignment stay intact when the marker width grows or shrinks.
        let first_line_info = lines[entry.start_line];
        let first_line = &body_bytes[first_line_info.start..first_line_info.content_end];
        let marker_in_line = entry.start_offset - first_line_info.start;
        let Some(first_prefix_offset) =
            first_line_prefix_offset(first_line, marker_in_line, blockquote_depth)
        else {
            continue;
        };

        let marker_end_in_line = marker_in_line + entry.raw_digits_len + 1;
        let first_prefix_col = visual_column(
            &body[first_line_info.start..first_line_info.start + first_prefix_offset],
        );
        let old_marker_end_col =
            visual_column(&body[first_line_info.start..first_line_info.start + marker_end_in_line]);
        let new_marker_end_col = (old_marker_end_col as isize + delta) as usize;

        let old_required_cols = required_content_indent_cols(
            first_line,
            first_prefix_col,
            marker_end_in_line,
            old_marker_end_col,
        );
        let new_required_cols = required_content_indent_cols(
            first_line,
            first_prefix_col,
            marker_end_in_line,
            new_marker_end_col,
        );
        let indent_delta = new_required_cols as isize - old_required_cols as isize;
        if indent_delta == 0 {
            continue;
        }

        for (line_index, line_info) in lines
            .iter()
            .enumerate()
            .take(entry.end_line + 1)
            .skip(entry.start_line + 1)
        {
            let line = &body_bytes[line_info.start..line_info.content_end];
            let Some(prefix_offset) = offset_after_blockquotes(line, blockquote_depth) else {
                continue;
            };
            if is_blank_after(line, prefix_offset) {
                continue;
            }
            let prefix_col = visual_column(&body[line_info.start..line_info.start + prefix_offset]);
            let (_, ws_cols) = leading_ws_columns(line, prefix_offset, prefix_col);
            if ws_cols >= old_required_cols {
                *indent_deltas
                    .entry((line_index, prefix_offset))
                    .or_insert(0) += indent_delta;
            }
        }
    }
}

fn apply_edits(body: &str, mut edits: Vec<TextEdit>) -> String {
    edits.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
    let mut updated = body.to_string();
    for edit in edits {
        updated.replace_range(edit.start..edit.end, &edit.replacement);
    }
    updated
}
