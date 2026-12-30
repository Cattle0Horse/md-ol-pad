//! Document envelope helpers and equal-byte-length masking for parser compatibility.
//!
//! Masking replaces non-newline bytes 1:1 with ASCII bytes so every UTF-8 byte offset produced
//! by `pulldown-cmark` or `markdown-rs` matches the original source string without remapping:
//! - `:::` container directive fence lines (outside code fences, HTML comments, math blocks, and
//!   open MDX template literals) are masked to a CommonMark thematic break (`***` + ASCII spaces)
//!   so directives separate adjacent lists and interrupt preceding paragraphs without forming
//!   Setext headings or merging lists across container boundaries.
//! - In standard `.md` mode (`pulldown-cmark`):
//!   - `$$` display math blocks are masked so ordered lists inside math are never treated as
//!     Markdown lists (`pulldown-cmark` treats `$$` as inline math rather than a flow block).
//!   - Trailing `\t` bytes after a closing code fence are normalized to ASCII spaces because
//!     `pulldown-cmark` 0.13 only accepts trailing spaces on closing code fences.

use std::borrow::Cow;

const UTF8_BOM: &str = "\u{FEFF}";

/// Splits a leading UTF-8 BOM from the rest of the document so parsers see line 1 at byte 0.
pub(crate) fn strip_bom(content: &str) -> (&str, &str) {
    match content.strip_prefix(UTF8_BOM) {
        Some(rest) => (UTF8_BOM, rest),
        None => ("", content),
    }
}

#[derive(Debug, Clone, Copy)]
struct ActiveFence {
    ch: u8,
    len: usize,
    bq_depth: usize,
    max_close_indent: usize,
}

#[derive(Debug, Clone, Copy)]
struct ActiveMath {
    bq_depth: usize,
    indented: bool,
}

/// Produces a byte-offset-aligned view of `body` suitable for parsing.
pub(crate) fn mask_document(body: &str, mdx: bool) -> Cow<'_, str> {
    let has_directive = body.contains(":::");
    let has_math = !mdx && body.contains("$$");
    let has_tab = !mdx && body.contains('\t');
    if !has_directive && !has_math && !has_tab {
        return Cow::Borrowed(body);
    }

    let bytes = body.as_bytes();
    let mut masked: Option<Vec<u8>> = None;
    let mut pos = frontmatter_len(body);
    let mut active_fence: Option<ActiveFence> = None;
    let mut active_math: Option<ActiveMath> = None;
    let mut in_html_comment = false;
    let mut in_mdx_template = false;
    let mut list_context: Option<(usize, usize)> = None; // (bq_depth, content_col)

    while pos < bytes.len() {
        let line_end = find_line_end(bytes, pos).unwrap_or(bytes.len());
        let content_end = trim_line_ending(bytes, line_end);
        let line = &bytes[pos..content_end];

        let (bq_depth, after_bq, bq_origin_col) = scan_blockquote_prefixes(line);
        let (indent_end, indent_cols) = scan_indent(line, after_bq, bq_origin_col);
        let rest = &line[indent_end..];
        let is_blank = rest.is_empty();

        // Leaving a blockquote closes any list/math context scoped inside it.
        if let Some((list_bq, _)) = list_context
            && (bq_depth != list_bq || (!is_blank && indent_cols == 0))
        {
            list_context = None;
        }
        if let Some(math) = active_math
            && bq_depth < math.bq_depth
        {
            active_math = None;
        }

        if let Some(fence) = active_fence {
            if bq_depth < fence.bq_depth {
                active_fence = None;
                // Re-process this line outside the fence below.
            } else if indent_cols <= fence.max_close_indent
                && let Some(trailing_start) = closing_code_fence_trailing(rest, fence.ch, fence.len)
            {
                if !mdx && rest[trailing_start..].contains(&b'\t') {
                    let buf = masked.get_or_insert_with(|| bytes.to_vec());
                    let tab_start = pos + indent_end + trailing_start;
                    for b in &mut buf[tab_start..content_end] {
                        if *b == b'\t' {
                            *b = b' ';
                        }
                    }
                }
                active_fence = None;
                pos = line_end;
                continue;
            } else {
                pos = line_end;
                continue;
            }
        }

        if in_html_comment {
            if find_subslice(rest, b"-->").is_some() {
                in_html_comment = false;
            }
            pos = line_end;
            continue;
        }

        if let Some(math) = active_math {
            let closes = is_closing_math_fence(rest);
            if !is_blank {
                let buf = masked.get_or_insert_with(|| bytes.to_vec());
                let start = pos + indent_end;
                if math.indented {
                    mask_bytes_with(buf, start, content_end, b'x');
                } else {
                    mask_bytes_with(buf, start, content_end, b' ');
                    if closes && content_end - start >= 2 {
                        // Top-level closing `$$` -> `# ` (ATX heading) so lists before/after a
                        // math block are never merged and a following `1.` does not interrupt a
                        // paragraph.
                        buf[start] = b'#';
                    }
                }
            }
            if closes {
                active_math = None;
            }
            pos = line_end;
            continue;
        }

        if mdx {
            let started_in_template = in_mdx_template;
            update_mdx_template_state(rest, &mut in_mdx_template);
            if started_in_template {
                pos = line_end;
                continue;
            }
        }

        let max_open_indent = match list_context {
            Some((list_bq, content_col)) if list_bq == bq_depth => content_col + 3,
            _ => 3,
        };

        if !mdx && indent_cols <= max_open_indent && rest.starts_with(b"<!--") {
            if find_subslice(&rest[4..], b"-->").is_none() {
                in_html_comment = true;
            }
            pos = line_end;
            continue;
        }

        // Check for code fence opening directly at this indentation or immediately after a list
        // marker on the same line (e.g. `1. ```md`).
        if indent_cols <= max_open_indent {
            if let Some((fence_char, fence_len)) = parse_opening_code_fence(rest) {
                active_fence = Some(ActiveFence {
                    ch: fence_char,
                    len: fence_len,
                    bq_depth,
                    max_close_indent: max_open_indent,
                });
                pos = line_end;
                continue;
            }

            if let Some((after_marker, marker_content_col)) =
                parse_list_marker_prefix(rest, bq_origin_col + indent_cols)
            {
                let content_col = marker_content_col.saturating_sub(bq_origin_col);
                list_context = Some((bq_depth, content_col));
                let after_ws_in_rest = &rest[after_marker..];
                let (post_end, post_cols) = scan_indent(after_ws_in_rest, 0, marker_content_col);
                if post_cols <= 3
                    && let Some((fence_char, fence_len)) =
                        parse_opening_code_fence(&after_ws_in_rest[post_end..])
                {
                    active_fence = Some(ActiveFence {
                        ch: fence_char,
                        len: fence_len,
                        bq_depth,
                        max_close_indent: content_col + 3,
                    });
                }
                pos = line_end;
                continue;
            }
        }

        if has_math && indent_cols <= max_open_indent && rest.starts_with(b"$$") {
            let indented = indent_cols > 0;
            let buf = masked.get_or_insert_with(|| bytes.to_vec());
            let start = pos + indent_end;
            if indented {
                mask_bytes_with(buf, start, content_end, b'x');
            } else {
                mask_bytes_with(buf, start, content_end, b' ');
                // Top-level `$$` -> `# ` (empty ATX heading, 2+ bytes) to separate lists across
                // the math block without turning it into a paragraph.
                buf[start] = b'#';
            }
            if !is_single_line_math(rest) {
                active_math = Some(ActiveMath { bq_depth, indented });
            }
            pos = line_end;
            continue;
        }

        if has_directive && indent_cols <= max_open_indent && rest.starts_with(b":::") {
            let buf = masked.get_or_insert_with(|| bytes.to_vec());
            let start = pos + indent_end;
            mask_bytes_with(buf, start, content_end, b' ');
            // Replace the leading `:::` with `***` (thematic break): never forms a Setext
            // heading (unlike `---`), never merges lists across the directive boundary (unlike
            // blank spaces), and cleanly interrupts a preceding paragraph.
            buf[start..start + 3].copy_from_slice(b"***");
            pos = line_end;
            continue;
        }

        if let Some((list_bq, content_col)) = list_context
            && list_bq == bq_depth
            && !is_blank
            && indent_cols < content_col
        {
            list_context = None;
        }

        pos = line_end;
    }

    match masked {
        // SAFETY: Every masked span starts at an ASCII token boundary (`:::`, `$$`, `\t`, or the
        // first non-whitespace byte of a math line) and ends at an ASCII line ending, overwriting
        // whole UTF-8 codepoint spans with ASCII bytes.
        Some(buf) => Cow::Owned(String::from_utf8(buf).expect("masked output must be valid UTF-8")),
        None => Cow::Borrowed(body),
    }
}

/// Returns the byte length of a leading YAML (`---`) or TOML (`+++`) frontmatter block, if any.
fn frontmatter_len(body: &str) -> usize {
    let bytes = body.as_bytes();
    let delimiter = if bytes.starts_with(b"---") {
        b'-'
    } else if bytes.starts_with(b"+++") {
        b'+'
    } else {
        return 0;
    };

    let Some(first_line_end) = find_line_end(bytes, 0) else {
        return 0;
    };
    let first_content_end = trim_line_ending(bytes, first_line_end);
    if !is_only_horizontal_ws(&bytes[3..first_content_end]) {
        return 0;
    }

    let mut pos = first_line_end;
    while pos < bytes.len() {
        let line_end = find_line_end(bytes, pos).unwrap_or(bytes.len());
        let content_end = trim_line_ending(bytes, line_end);
        let line = &bytes[pos..content_end];
        if line.len() >= 3
            && line[0] == delimiter
            && line[1] == delimiter
            && line[2] == delimiter
            && is_only_horizontal_ws(&line[3..])
        {
            return line_end;
        }
        pos = line_end;
    }

    0
}

fn mask_bytes_with(buf: &mut [u8], start: usize, end: usize, fill: u8) {
    let clamped_end = end.min(buf.len());
    for byte in &mut buf[start..clamped_end] {
        if *byte != b'\n' && *byte != b'\r' {
            *byte = fill;
        }
    }
}

fn find_line_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut i = start;
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            return Some(i + 1);
        }
        if bytes[i] == b'\r' {
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                return Some(i + 2);
            }
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn trim_line_ending(bytes: &[u8], line_end: usize) -> usize {
    let mut end = line_end;
    if end > 0 && bytes[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && bytes[end - 1] == b'\r' {
        end -= 1;
    }
    end
}

fn is_only_horizontal_ws(slice: &[u8]) -> bool {
    slice.iter().all(|b| *b == b' ' || *b == b'\t')
}

/// Scans CommonMark blockquote markers (`>` plus optional single space) and returns
/// `(bq_depth, offset_after_last_bq, visual_origin_col)`.
fn scan_blockquote_prefixes(line: &[u8]) -> (usize, usize, usize) {
    let mut idx = 0usize;
    let mut col = 0usize;
    let mut depth = 0usize;
    loop {
        let mut probe = idx;
        let mut probe_col = col;
        while probe < line.len() && (line[probe] == b' ' || line[probe] == b'\t') {
            if line[probe] == b'\t' {
                probe_col += 4 - (probe_col % 4);
            } else {
                probe_col += 1;
            }
            probe += 1;
        }
        if probe_col - col <= 3 && probe < line.len() && line[probe] == b'>' {
            depth += 1;
            idx = probe + 1;
            col = probe_col + 1;
            if line.get(idx) == Some(&b' ') {
                idx += 1;
                col += 1;
            }
        } else {
            return (depth, idx, col);
        }
    }
}

fn scan_indent(line: &[u8], from: usize, start_col: usize) -> (usize, usize) {
    let mut idx = from;
    let mut col = start_col;
    while idx < line.len() {
        match line[idx] {
            b' ' => col += 1,
            b'\t' => col += 4 - (col % 4),
            _ => break,
        }
        idx += 1;
    }
    (idx, col - start_col)
}

fn parse_opening_code_fence(rest: &[u8]) -> Option<(u8, usize)> {
    let first = *rest.first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = rest.iter().take_while(|b| **b == first).count();
    if count < 3 {
        return None;
    }
    if first == b'`' && rest[count..].contains(&b'`') {
        return None;
    }
    Some((first, count))
}

fn closing_code_fence_trailing(rest: &[u8], fence_char: u8, min_len: usize) -> Option<usize> {
    let count = rest.iter().take_while(|b| **b == fence_char).count();
    (count >= min_len && is_only_horizontal_ws(&rest[count..])).then_some(count)
}

/// Recognizes a CommonMark list marker at the start of `rest` and returns
/// `(byte_offset_after_marker_and_ws, content_visual_col)`.
fn parse_list_marker_prefix(rest: &[u8], start_col: usize) -> Option<(usize, usize)> {
    let marker_len = match *rest.first()? {
        b'-' | b'+' | b'*' => 1,
        b'0'..=b'9' => {
            let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits == 0 || digits > 9 {
                return None;
            }
            if !matches!(rest.get(digits), Some(b'.' | b')')) {
                return None;
            }
            digits + 1
        }
        _ => return None,
    };

    match rest.get(marker_len) {
        None => Some((marker_len, start_col + marker_len + 1)),
        Some(b' ' | b'\t') => {
            let marker_end_col = start_col + marker_len;
            let (ws_end, ws_cols) = scan_indent(rest, marker_len, marker_end_col);
            let effective_ws = if ws_end == rest.len() || ws_cols >= 5 {
                1
            } else {
                ws_cols
            };
            Some((ws_end, marker_end_col + effective_ws))
        }
        _ => None,
    }
}

fn is_single_line_math(rest: &[u8]) -> bool {
    let trimmed = trim_trailing_ws(rest);
    trimmed.len() >= 4 && trimmed[2..].ends_with(b"$$")
}

fn is_closing_math_fence(rest: &[u8]) -> bool {
    let trimmed = trim_trailing_ws(rest);
    trimmed == b"$$" || trimmed.ends_with(b"$$")
}

fn trim_trailing_ws(slice: &[u8]) -> &[u8] {
    let mut end = slice.len();
    while end > 0 && (slice[end - 1] == b' ' || slice[end - 1] == b'\t') {
        end -= 1;
    }
    &slice[..end]
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Tracks unescaped backticks across lines in MDX mode so lines inside open multi-line JS
/// template literals are not masked as container directives.
fn update_mdx_template_state(rest: &[u8], in_template: &mut bool) {
    let mut i = 0usize;
    let mut quote: Option<u8> = None;
    while i < rest.len() {
        let ch = rest[i];
        if ch == b'\\' {
            i = (i + 2).min(rest.len());
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if *in_template {
            if ch == b'`' {
                *in_template = false;
            }
            i += 1;
            continue;
        }
        match ch {
            b'"' | b'\'' => {
                quote = Some(ch);
                i += 1;
            }
            b'`' => {
                // Skip balanced inline backtick code spans (e.g. `` `code` ``) cleanly: toggling
                // twice on the same line leaves `in_template == false`.
                *in_template = true;
                i += 1;
            }
            b'/' if rest.get(i + 1) == Some(&b'/') => break,
            _ => i += 1,
        }
    }
}
