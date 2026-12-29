//! Line indexing, CommonMark 4-column tab-stop column math, and blockquote prefix location.

#[derive(Debug, Clone, Copy)]
pub(super) struct LineInfo {
    pub(super) start: usize,
    pub(super) content_end: usize,
}

/// Builds a 0-indexed line table matching `markdown-rs`'s `Location` line-splitting rules
/// (`\r\n`, `\n`, and standalone `\r`).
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

/// Computes the CommonMark §5.2 required content indentation column width after `prefix_col`.
pub(super) fn required_content_indent_cols(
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

pub(super) fn offset_after_blockquotes(line: &[u8], blockquote_depth: usize) -> Option<usize> {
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
pub(super) fn first_line_prefix_offset(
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

pub(super) fn is_blank_after(line: &[u8], from: usize) -> bool {
    line[from..].iter().all(|b| *b == b' ' || *b == b'\t')
}
