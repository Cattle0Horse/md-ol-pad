//! Document envelope helpers and equal-byte-length masking for `:::` container directives.
//!
//! Masking replaces non-newline bytes 1:1 with ASCII spaces so every UTF-8 byte offset produced
//! by `markdown-rs` matches the original source string without remapping.

use std::borrow::Cow;

const UTF8_BOM: &str = "\u{FEFF}";

/// Splits a leading UTF-8 BOM from the rest of the document so parsers see line 1 at byte 0.
pub(crate) fn strip_bom(content: &str) -> (&str, &str) {
    match content.strip_prefix(UTF8_BOM) {
        Some(rest) => (UTF8_BOM, rest),
        None => ("", content),
    }
}

/// Masks standalone container directive fence lines (`:::...`) outside fenced code blocks
/// with equal-byte-length ASCII spaces.
///
/// `markdown-rs` 1.0 does not implement generic directives. Without masking, a `:::note`
/// opening line is parsed as a paragraph (blocking non-`1.` ordered lists from interrupting it)
/// and a closing `:::` can be absorbed as a lazy continuation line of the last list item.
pub(crate) fn mask_container_directives(body: &str) -> Cow<'_, str> {
    if !body.contains(":::") {
        return Cow::Borrowed(body);
    }

    let bytes = body.as_bytes();
    let mut masked: Option<Vec<u8>> = None;
    let mut pos = frontmatter_len(body);
    let mut active_fence: Option<(u8, usize)> = None;

    while pos < bytes.len() {
        let line_end = find_line_end(bytes, pos).unwrap_or(bytes.len());
        let content_end = trim_line_ending(bytes, line_end);
        let line = &bytes[pos..content_end];

        let after_bq = skip_blockquote_prefixes(line);
        let indent_end = skip_spaces_and_tabs(line, after_bq);
        let rest = &line[indent_end..];

        if let Some((fence_char, fence_len)) = active_fence {
            if is_closing_code_fence(rest, fence_char, fence_len) {
                active_fence = None;
            }
        } else if let Some(fence) = parse_opening_code_fence(rest) {
            active_fence = Some(fence);
        } else if rest.starts_with(b":::") {
            let buf = masked.get_or_insert_with(|| bytes.to_vec());
            let mask_start = pos + indent_end;
            mask_bytes_preserving_newlines(buf, mask_start, content_end);
        }

        pos = line_end;
    }

    match masked {
        // SAFETY: `mask_bytes_preserving_newlines` only overwrites whole UTF-8 slices starting at
        // ASCII `:` through ASCII line endings with ASCII `b' '`, preserving UTF-8 validity.
        Some(buf) => {
            Cow::Owned(String::from_utf8(buf).expect("masked directive output must be valid UTF-8"))
        }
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

fn mask_bytes_preserving_newlines(buf: &mut [u8], start: usize, end: usize) {
    let clamped_end = end.min(buf.len());
    for byte in &mut buf[start..clamped_end] {
        if *byte != b'\n' && *byte != b'\r' {
            *byte = b' ';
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

fn skip_spaces_and_tabs(line: &[u8], mut idx: usize) -> usize {
    while idx < line.len() && (line[idx] == b' ' || line[idx] == b'\t') {
        idx += 1;
    }
    idx
}

fn skip_blockquote_prefixes(line: &[u8]) -> usize {
    let mut idx = 0;
    loop {
        let next = skip_spaces_and_tabs(line, idx);
        if next < line.len() && line[next] == b'>' {
            idx = next + 1;
        } else {
            return idx;
        }
    }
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

fn is_closing_code_fence(rest: &[u8], fence_char: u8, min_len: usize) -> bool {
    let count = rest.iter().take_while(|b| **b == fence_char).count();
    count >= min_len && is_only_horizontal_ws(&rest[count..])
}
