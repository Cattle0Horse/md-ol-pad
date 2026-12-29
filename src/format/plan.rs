//! AST traversal and ordered-list edit planning (marker replacements + continuation indent deltas).

use markdown::mdast::Node;

use super::{
    layout::{
        LineInfo, first_line_prefix_offset, is_blank_after, leading_ws_columns,
        offset_after_blockquotes, required_content_indent_cols, visual_column,
    },
    patch::{EditPlan, TextEdit},
};

#[derive(Debug)]
struct ParsedItem {
    start_offset: usize,
    start_line: usize,
    end_line: usize,
    raw_digits_len: usize,
    numeric_value: u64,
}

pub(super) fn plan_ordered_list_edits(tree: &Node, body: &str, lines: &[LineInfo]) -> EditPlan {
    let mut plan = EditPlan::default();
    visit_node(tree, 0, false, body, lines, &mut plan);
    plan
}

fn visit_node(
    node: &Node,
    blockquote_depth: usize,
    interrupts_paragraph: bool,
    body: &str,
    lines: &[LineInfo],
    plan: &mut EditPlan,
) {
    if let Node::Blockquote(bq) = node {
        visit_children(&bq.children, blockquote_depth + 1, body, lines, plan);
        return;
    }

    if let Node::List(list) = node
        && list.ordered
        && !list.children.is_empty()
    {
        plan_list_edits(
            &list.children,
            blockquote_depth,
            interrupts_paragraph,
            body,
            lines,
            plan,
        );
    }

    if let Some(children) = node.children() {
        visit_children(children, blockquote_depth, body, lines, plan);
    }
}

fn visit_children(
    children: &[Node],
    blockquote_depth: usize,
    body: &str,
    lines: &[LineInfo],
    plan: &mut EditPlan,
) {
    for (idx, child) in children.iter().enumerate() {
        let prev = idx.checked_sub(1).and_then(|i| children.get(i));
        let interrupts = list_interrupts_paragraph(prev, child);
        visit_node(child, blockquote_depth, interrupts, body, lines, plan);
    }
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

fn plan_list_edits(
    children: &[Node],
    blockquote_depth: usize,
    interrupts_paragraph: bool,
    body: &str,
    lines: &[LineInfo],
    plan: &mut EditPlan,
) {
    let Some((parsed_items, max_number)) = parse_list_items(children, body, lines) else {
        return;
    };

    let target_width = digit_width(max_number);
    // In `markdown-rs` 1.0 / `micromark` (micromark/micromark#254), only a literal `1.` — not
    // `01.` — interrupts an immediately preceding paragraph without a blank line. Padding such a
    // list would collapse it into paragraph text and break idempotency/reversibility.
    if interrupts_paragraph && target_width > 1 {
        return;
    }

    for entry in &parsed_items {
        plan_item_edits(entry, target_width, blockquote_depth, body, lines, plan);
    }
}

fn parse_list_items(
    children: &[Node],
    body: &str,
    lines: &[LineInfo],
) -> Option<(Vec<ParsedItem>, u64)> {
    let mut parsed_items = Vec::with_capacity(children.len());
    let mut max_number = 0u64;
    let body_bytes = body.as_bytes();

    for child in children {
        let Node::ListItem(item) = child else {
            return None;
        };
        let pos = item.position.as_ref()?;
        if pos.start.line == 0 || pos.end.line == 0 || pos.start.offset >= body.len() {
            return None;
        }
        // `markdown-rs` may start `ListItem.position` at the leading indentation before the
        // list marker (e.g. `  1. item`). Advance across horizontal whitespace on the same line
        // to locate the actual numeric marker offset.
        let start_line = pos.start.line - 1;
        let line_content_end = lines.get(start_line).map_or(body.len(), |l| l.content_end);
        let mut marker_offset = pos.start.offset;
        while marker_offset < line_content_end
            && (body_bytes[marker_offset] == b' ' || body_bytes[marker_offset] == b'\t')
        {
            marker_offset += 1;
        }
        let (raw_digits_len, numeric_value) = parse_ordered_marker(&body[marker_offset..])?;
        max_number = max_number.max(numeric_value);
        parsed_items.push(ParsedItem {
            start_offset: marker_offset,
            start_line,
            end_line: (pos.end.line - 1).min(lines.len().saturating_sub(1)),
            raw_digits_len,
            numeric_value,
        });
    }

    Some((parsed_items, max_number))
}

fn plan_item_edits(
    entry: &ParsedItem,
    target_width: usize,
    blockquote_depth: usize,
    body: &str,
    lines: &[LineInfo],
    plan: &mut EditPlan,
) {
    let formatted_digits = format!("{:0width$}", entry.numeric_value, width = target_width);
    let delta = formatted_digits.len() as isize - entry.raw_digits_len as isize;
    if delta == 0 {
        return;
    }

    plan.marker_edits.push(TextEdit {
        start: entry.start_offset,
        end: entry.start_offset + entry.raw_digits_len,
        replacement: formatted_digits,
    });

    // Adjust continuation and nested child lines belonging to this list item so CommonMark
    // list nesting and column alignment stay intact when the marker width grows or shrinks.
    let body_bytes = body.as_bytes();
    let first_line_info = lines[entry.start_line];
    let first_line = &body_bytes[first_line_info.start..first_line_info.content_end];
    let marker_in_line = entry.start_offset - first_line_info.start;
    let Some(first_prefix_offset) =
        first_line_prefix_offset(first_line, marker_in_line, blockquote_depth)
    else {
        return;
    };

    let marker_end_in_line = marker_in_line + entry.raw_digits_len + 1;
    let first_prefix_col =
        visual_column(&body[first_line_info.start..first_line_info.start + first_prefix_offset]);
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
        return;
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
            *plan
                .indent_deltas
                .entry((line_index, prefix_offset))
                .or_insert(0) += indent_delta;
        }
    }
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
