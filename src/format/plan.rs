//! Parser-agnostic ordered-list edit planning (marker replacements + continuation indent deltas).

use super::{
    layout::{
        LineInfo, blockquote_prefix_after, first_line_blockquote_prefix, is_blank_after,
        leading_ws_columns, line_index_at_offset, required_content_indent_cols,
        same_line_footnote_origin_col, visual_column,
    },
    patch::{EditPlan, TextEdit},
};

/// One ordered list extracted by either the `pulldown-cmark` (`.md`) or `markdown-rs` (`.mdx`)
/// backend.
#[derive(Debug, Clone)]
pub(super) struct OrderedListGroup {
    pub(super) blockquote_depth: usize,
    pub(super) interrupts_paragraph: bool,
    pub(super) items: Vec<OrderedItemSpan>,
}

/// Source byte span of a single ordered list item.
#[derive(Debug, Clone, Copy)]
pub(super) struct OrderedItemSpan {
    /// Byte offset where the list item begins (may include leading indentation before the marker).
    pub(super) start_offset: usize,
    /// Exclusive byte offset where the list item ends.
    pub(super) end_offset: usize,
    /// Whether this item opens on the same line as an enclosing GFM footnote definition
    /// (`[^id]: 1. item`), where continuation lines strip 4 columns instead of `[^id]: `'s width.
    pub(super) same_line_footnote: bool,
}

#[derive(Debug)]
struct ParsedItem {
    start_offset: usize,
    start_line: usize,
    end_line: usize,
    raw_digits_len: usize,
    numeric_value: u64,
    same_line_footnote: bool,
}

/// Plans marker and continuation-indent edits for all ordered list groups, or only those whose
/// indices appear in `selected` (when isolating unsafe lists in the structure guard).
pub(super) fn plan_ordered_list_edits(
    groups: &[OrderedListGroup],
    selected: Option<&[usize]>,
    body: &str,
    lines: &[LineInfo],
) -> EditPlan {
    let mut plan = EditPlan::default();
    match selected {
        Some(indices) => {
            for &idx in indices {
                if let Some(group) = groups.get(idx) {
                    plan_group_edits(group, body, lines, &mut plan);
                }
            }
        }
        None => {
            for group in groups {
                plan_group_edits(group, body, lines, &mut plan);
            }
        }
    }
    plan
}

/// Returns indices of ordered list groups that would actually emit at least one edit.
pub(super) fn active_group_indices(
    groups: &[OrderedListGroup],
    body: &str,
    lines: &[LineInfo],
) -> Vec<usize> {
    let mut active = Vec::new();
    for (idx, group) in groups.iter().enumerate() {
        let mut probe = EditPlan::default();
        plan_group_edits(group, body, lines, &mut probe);
        if !probe.is_empty() {
            active.push(idx);
        }
    }
    active
}

fn plan_group_edits(group: &OrderedListGroup, body: &str, lines: &[LineInfo], plan: &mut EditPlan) {
    if group.items.is_empty() {
        return;
    }
    let Some((parsed_items, max_number)) = parse_list_items(&group.items, body, lines) else {
        return;
    };

    let target_width = digit_width(max_number);
    // In `micromark` / `markdown-rs` (micromark/micromark#254), only a literal `1.` — not `01.` —
    // interrupts an immediately preceding paragraph without a blank line. Keep paragraph-interrupting
    // lists unpadded so formatted documents stay portable across CommonMark and micromark/MDX tools.
    if group.interrupts_paragraph && target_width > 1 {
        return;
    }

    for entry in &parsed_items {
        plan_item_edits(
            entry,
            target_width,
            group.blockquote_depth,
            body,
            lines,
            plan,
        );
    }
}

fn parse_list_items(
    items: &[OrderedItemSpan],
    body: &str,
    lines: &[LineInfo],
) -> Option<(Vec<ParsedItem>, u64)> {
    let mut parsed_items = Vec::with_capacity(items.len());
    let mut max_number = 0u64;
    let body_bytes = body.as_bytes();

    for item in items {
        if item.start_offset >= body.len() || item.end_offset == 0 {
            return None;
        }
        let start_line = line_index_at_offset(lines, item.start_offset);
        let line_content_end = lines.get(start_line).map_or(body.len(), |l| l.content_end);
        let mut marker_offset = item.start_offset;
        while marker_offset < line_content_end
            && (body_bytes[marker_offset] == b' ' || body_bytes[marker_offset] == b'\t')
        {
            marker_offset += 1;
        }
        let (raw_digits_len, numeric_value) = parse_ordered_marker(&body[marker_offset..])?;
        max_number = max_number.max(numeric_value);

        let last_byte = item
            .end_offset
            .min(body.len())
            .saturating_sub(1)
            .max(marker_offset);
        let end_line = line_index_at_offset(lines, last_byte);
        parsed_items.push(ParsedItem {
            start_offset: marker_offset,
            start_line,
            end_line,
            raw_digits_len,
            numeric_value,
            same_line_footnote: item.same_line_footnote,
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
    let first_line_str = &body[first_line_info.start..first_line_info.content_end];
    let first_line = first_line_str.as_bytes();
    let marker_in_line = entry.start_offset - first_line_info.start;
    let Some(first_bq) =
        first_line_blockquote_prefix(first_line_str, marker_in_line, blockquote_depth)
    else {
        return;
    };

    let marker_end_in_line = marker_in_line + entry.raw_digits_len + 1;
    let old_marker_end_col = visual_column(&first_line_str[..marker_end_in_line]);
    let new_marker_end_col = (old_marker_end_col as isize + delta) as usize;

    let (origin_col, continuation_base_cols) = if entry.same_line_footnote {
        match same_line_footnote_origin_col(first_line_str, first_bq.offset, marker_in_line) {
            // GFM footnote continuation lines strip 4 columns instead of `[^id]: `'s width.
            Some(fn_origin) => (fn_origin, 4usize),
            None => (first_bq.content_origin_col, 0usize),
        }
    } else {
        (first_bq.content_origin_col, 0usize)
    };

    let old_required_cols = continuation_base_cols
        + required_content_indent_cols(
            first_line,
            origin_col,
            marker_end_in_line,
            old_marker_end_col,
        );
    let new_required_cols = continuation_base_cols
        + required_content_indent_cols(
            first_line,
            origin_col,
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
        let line_str = &body[line_info.start..line_info.content_end];
        let line = &body_bytes[line_info.start..line_info.content_end];
        let Some(bq) = blockquote_prefix_after(line_str, blockquote_depth) else {
            continue;
        };
        if is_blank_after(line, bq.offset) {
            continue;
        }
        let (_, raw_ws_cols) = leading_ws_columns(line, bq.offset, bq.edit_col);
        let ws_cols = (bq.edit_col + raw_ws_cols).saturating_sub(bq.content_origin_col);
        if ws_cols >= old_required_cols {
            *plan
                .indent_deltas
                .entry((line_index, bq.offset))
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
