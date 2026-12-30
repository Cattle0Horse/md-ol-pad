//! Line indexing, CommonMark 4-column tab-stop column math, and container prefix location.

#[derive(Debug, Clone, Copy)]
pub(super) struct LineInfo {
    pub(super) start: usize,
    pub(super) content_end: usize,
}

/// Byte offset and visual column origin immediately after a line's enclosing blockquote prefixes
/// (including CommonMark §5.1's optional single space after the innermost `>`).
#[derive(Debug, Clone, Copy)]
pub(super) struct BlockquotePrefix {
    /// Byte offset where editable indentation after the innermost `>` begins.
    pub(super) offset: usize,
    /// Visual column at `offset` (used when expanding leading tabs starting at `offset`).
    pub(super) edit_col: usize,
    /// Visual column where content inside the blockquote begins (after the optional space, or
    /// 1 column into a tab immediately following `>`).
    pub(super) content_origin_col: usize,
}

/// Builds a 0-indexed line table splitting on `\r\n`, `\n`, and standalone `\r`.
pub(super) fn build_line_index(text: &str) -> Vec<LineInfo> {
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

/// Maps a byte offset in the body to its 0-indexed line number.
pub(super) fn line_index_at_offset(lines: &[LineInfo], offset: usize) -> usize {
    lines
        .partition_point(|line| line.start <= offset)
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1))
}

pub(super) fn visual_column(prefix: &str) -> usize {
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
pub(super) fn leading_ws_columns(line: &[u8], from: usize, start_col: usize) -> (usize, usize) {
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

/// Computes the CommonMark §5.2 required content indentation column width after `origin_col`.
pub(super) fn required_content_indent_cols(
    line: &[u8],
    origin_col: usize,
    marker_end_offset: usize,
    marker_end_col: usize,
) -> usize {
    let mut post_cols = leading_ws_columns(line, marker_end_offset, marker_end_col).1;
    if is_blank_after(line, marker_end_offset) || post_cols >= 5 || post_cols == 0 {
        post_cols = 1;
    }
    marker_end_col.saturating_sub(origin_col) + post_cols
}

/// Locates the prefix immediately after `blockquote_depth` blockquote markers (`>`) on a
/// continuation line, honoring CommonMark §5.1's optional single space (or first column of a tab)
/// after the innermost `>`.
pub(super) fn blockquote_prefix_after(
    line_str: &str,
    blockquote_depth: usize,
) -> Option<BlockquotePrefix> {
    if blockquote_depth == 0 {
        return Some(BlockquotePrefix {
            offset: 0,
            edit_col: 0,
            content_origin_col: 0,
        });
    }
    let line = line_str.as_bytes();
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
    if seen != blockquote_depth {
        return None;
    }
    Some(blockquote_prefix_from_gt_end(line_str, cursor))
}

/// Finds the prefix immediately after the innermost enclosing blockquote `>` on a list item's
/// opening line, allowing preceding outer list markers on the same line (e.g. `- > 1.`).
pub(super) fn first_line_blockquote_prefix(
    line_str: &str,
    marker_in_line: usize,
    blockquote_depth: usize,
) -> Option<BlockquotePrefix> {
    if blockquote_depth == 0 {
        return Some(BlockquotePrefix {
            offset: 0,
            edit_col: 0,
            content_origin_col: 0,
        });
    }
    let gt_end = line_str.as_bytes()[..marker_in_line]
        .iter()
        .rposition(|&b| b == b'>')?
        + 1;
    Some(blockquote_prefix_from_gt_end(line_str, gt_end))
}

fn blockquote_prefix_from_gt_end(line_str: &str, gt_end: usize) -> BlockquotePrefix {
    let bytes = line_str.as_bytes();
    let col_after_gt = visual_column(&line_str[..gt_end]);
    match bytes.get(gt_end) {
        Some(b' ') => BlockquotePrefix {
            offset: gt_end + 1,
            edit_col: col_after_gt + 1,
            content_origin_col: col_after_gt + 1,
        },
        Some(b'\t') => BlockquotePrefix {
            // A tab directly after `>` supplies the optional 1-column space with its first
            // column and indents with the remainder. Keep `offset` at the tab so tab-aware
            // indentation edits operate on the full whitespace run.
            offset: gt_end,
            edit_col: col_after_gt,
            content_origin_col: col_after_gt + 1,
        },
        _ => BlockquotePrefix {
            offset: gt_end,
            edit_col: col_after_gt,
            content_origin_col: col_after_gt,
        },
    }
}

/// Computes the visual column where content begins after a same-line GFM footnote prefix
/// (`[^label]:`) before `marker_in_line`, returning `None` if no `]:` prefix precedes the marker.
pub(super) fn same_line_footnote_origin_col(
    line_str: &str,
    after_bq_offset: usize,
    marker_in_line: usize,
) -> Option<usize> {
    let prefix_slice = &line_str[after_bq_offset..marker_in_line];
    let rel_colon = prefix_slice.find("]:")?;
    let after_colon = after_bq_offset + rel_colon + 2;
    let col_after_colon = visual_column(&line_str[..after_colon]);
    let origin_col = match line_str.as_bytes().get(after_colon) {
        Some(b' ' | b'\t') => col_after_colon + 1,
        _ => col_after_colon,
    };
    Some(origin_col)
}

pub(super) fn is_blank_after(line: &[u8], from: usize) -> bool {
    line[from..].iter().all(|b| *b == b' ' || *b == b'\t')
}
