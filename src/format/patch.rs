//! Materializing planned edits (marker replacements + indent deltas) and applying them in a
//! single O(N + E log E) forward pass.

use std::collections::BTreeMap;

use super::layout::{LineInfo, leading_ws_columns, visual_column};

#[derive(Debug, Clone)]
pub(super) struct TextEdit {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) replacement: String,
}

#[derive(Debug, Default)]
pub(super) struct EditPlan {
    pub(super) marker_edits: Vec<TextEdit>,
    /// Accumulated column indentation deltas keyed by `(line_index, prefix_offset)`.
    pub(super) indent_deltas: BTreeMap<(usize, usize), isize>,
}

impl EditPlan {
    pub(super) fn is_empty(&self) -> bool {
        self.marker_edits.is_empty() && self.indent_deltas.is_empty()
    }
}

pub(super) fn apply_plan(body: &str, lines: &[LineInfo], plan: EditPlan) -> Option<String> {
    let mut edits = plan.marker_edits;
    for ((line_index, prefix_offset), delta) in plan.indent_deltas {
        if let Some(edit) = materialize_indent_edit(body, lines[line_index], prefix_offset, delta) {
            edits.push(edit);
        }
    }
    if edits.is_empty() {
        return None;
    }
    apply_edits(body, edits)
}

fn materialize_indent_edit(
    body: &str,
    line_info: LineInfo,
    prefix_offset: usize,
    delta: isize,
) -> Option<TextEdit> {
    if delta == 0 {
        return None;
    }

    let line = &body.as_bytes()[line_info.start..line_info.content_end];
    let ws_start = line_info.start + prefix_offset;
    let prefix_col = visual_column(&body[line_info.start..ws_start]);
    let (ws_len, ws_cols) = leading_ws_columns(line, prefix_offset, prefix_col);
    let ws_end = ws_start + ws_len;
    let has_tab = line[prefix_offset..prefix_offset + ws_len].contains(&b'\t');

    if delta > 0 {
        // When leading indentation contains tabs, insert spaces after the tab prefix so a
        // following tab stop does not absorb the added spaces.
        let insert_at = if has_tab { ws_end } else { ws_start };
        return Some(TextEdit {
            start: insert_at,
            end: insert_at,
            replacement: " ".repeat(delta as usize),
        });
    }

    let remove_cols = (-delta) as usize;
    if !has_tab {
        let removable = remove_cols.min(ws_len);
        return (removable > 0).then(|| TextEdit {
            start: ws_start,
            end: ws_start + removable,
            replacement: String::new(),
        });
    }

    let trailing_spaces = line[prefix_offset..prefix_offset + ws_len]
        .iter()
        .rev()
        .take_while(|&&b| b == b' ')
        .count();
    if trailing_spaces >= remove_cols {
        Some(TextEdit {
            start: ws_end - remove_cols,
            end: ws_end,
            replacement: String::new(),
        })
    } else {
        let target_cols = ws_cols.saturating_sub(remove_cols);
        Some(TextEdit {
            start: ws_start,
            end: ws_end,
            replacement: " ".repeat(target_cols),
        })
    }
}

/// Applies non-overlapping edits in a single O(N + E log E) forward copy.
///
/// Sorting ascending by `(start, end)` places a zero-width indent insertion at `pos..pos`
/// strictly before a marker replacement at `pos..pos+k`, matching the exact semantics of
/// inserting indentation before the list marker.
fn apply_edits(body: &str, mut edits: Vec<TextEdit>) -> Option<String> {
    edits.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.end.cmp(&b.end)));

    let mut growth = 0isize;
    let mut prev_end = 0usize;
    for edit in &edits {
        if edit.start > edit.end
            || edit.end > body.len()
            || edit.start < prev_end
            || !body.is_char_boundary(edit.start)
            || !body.is_char_boundary(edit.end)
        {
            return None;
        }
        prev_end = edit.end;
        growth += edit.replacement.len() as isize - (edit.end - edit.start) as isize;
    }

    let capacity = (body.len() as isize + growth).max(0) as usize;
    let mut updated = String::with_capacity(capacity);
    let mut copied = 0usize;
    for edit in &edits {
        updated.push_str(&body[copied..edit.start]);
        updated.push_str(&edit.replacement);
        copied = edit.end;
    }
    updated.push_str(&body[copied..]);
    Some(updated)
}
