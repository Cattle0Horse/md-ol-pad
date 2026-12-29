use std::borrow::Cow;

use markdown::MdxSignal;

const UTF8_BOM: &str = "\u{FEFF}";

/// Splits a leading UTF-8 BOM from the rest of the document so parsers see line 1 at byte 0.
pub(crate) fn strip_bom(content: &str) -> (&str, &str) {
    match content.strip_prefix(UTF8_BOM) {
        Some(rest) => (UTF8_BOM, rest),
        None => ("", content),
    }
}

/// Returns the byte length of a leading YAML (`---`) or TOML (`+++`) frontmatter block, if any.
pub(crate) fn frontmatter_len(body: &str) -> usize {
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

/// Replaces non-newline bytes in `[start..end)` with ASCII spaces.
///
/// Replacing byte-for-byte keeps every subsequent UTF-8 byte offset identical between the
/// masked copy fed to `markdown-rs` and the original source string, even when masked spans
/// contain multibyte UTF-8 characters. Both `start` and `end` must lie on UTF-8 boundaries.
fn mask_bytes_preserving_newlines(buf: &mut [u8], start: usize, end: usize) {
    let clamped_end = end.min(buf.len());
    for byte in &mut buf[start..clamped_end] {
        if *byte != b'\n' && *byte != b'\r' {
            *byte = b' ';
        }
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

/// Fallback MDX masker used when strict MDX 2 parsing fails on non-standard JSX/MDX syntax.
///
/// Masks JSX comments (`{/* ... */}`), top-level `import`/`export` blocks, uppercase JSX
/// tags (`<Component ...>` / `</Component>`), and line-start `{...}` expression blocks outside
/// fenced and inline code spans while preserving every UTF-8 byte offset.
pub(crate) fn mask_mdx_non_markdown(body: &str) -> String {
    let bytes = body.as_bytes();
    let mut buf = bytes.to_vec();
    let fm_end = frontmatter_len(body);
    let fenced_spans = collect_fenced_code_spans(bytes, fm_end);

    let mut span_cursor = 0usize;
    let mut i = fm_end;

    while i < bytes.len() {
        while span_cursor < fenced_spans.len() && fenced_spans[span_cursor].1 <= i {
            span_cursor += 1;
        }
        if span_cursor < fenced_spans.len()
            && i >= fenced_spans[span_cursor].0
            && i < fenced_spans[span_cursor].1
        {
            i = fenced_spans[span_cursor].1;
            continue;
        }

        if bytes[i] == b'`' {
            let mut ticks = 1;
            while i + ticks < bytes.len() && bytes[i + ticks] == b'`' {
                ticks += 1;
            }
            let scan_limit = fenced_spans
                .get(span_cursor)
                .map_or(bytes.len(), |&(start, _)| start);
            if let Some(close_end) = find_inline_code_close(bytes, i + ticks, scan_limit, ticks) {
                i = close_end;
                continue;
            }
            i += ticks;
            continue;
        }

        if bytes[i..].starts_with(b"{/*")
            && let Some(rel_close) = find_subslice(&bytes[i + 3..], b"*/}")
        {
            let end = i + 3 + rel_close + 3;
            mask_bytes_preserving_newlines(&mut buf, i, end);
            i = end;
            continue;
        }

        let at_line_start = i == fm_end || bytes[i - 1] == b'\n' || bytes[i - 1] == b'\r';
        if at_line_start && let Some(esm_end) = scan_esm_statement(bytes, i) {
            mask_bytes_preserving_newlines(&mut buf, i, esm_end);
            i = esm_end;
            continue;
        }

        if bytes[i] == b'<' {
            if let Some(tag_end) = scan_jsx_opening_tag(bytes, i) {
                mask_bytes_preserving_newlines(&mut buf, i, tag_end);
                i = tag_end;
                continue;
            }
            if let Some(close_end) = scan_jsx_closing_tag(bytes, i) {
                mask_bytes_preserving_newlines(&mut buf, i, close_end);
                i = close_end;
                continue;
            }
        }

        if at_line_start
            && bytes[i] == b'{'
            && let Some(brace_end) = scan_balanced_braces(bytes, i)
        {
            mask_bytes_preserving_newlines(&mut buf, i, brace_end);
            i = brace_end;
            continue;
        }

        i += 1;
    }

    String::from_utf8(buf).expect("masked MDX output must be valid UTF-8")
}

/// Lightweight JS lexical balance checker passed to `markdown-rs` `mdx_esm_parse` and
/// `mdx_expression_parse`.
///
/// `markdown-rs` requires an `mdx_esm_parse` callback to recognize `import`/`export` blocks at
/// all (otherwise ESM lines are parsed as regular Markdown paragraphs). Checking string literals,
/// comments, and bracket nesting lets multi-line template literals containing ordered lists stay
/// inside ESM/expression nodes without pulling in a full JS parser.
pub(crate) fn check_balanced_js(source: &str) -> MdxSignal {
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;

    while i < bytes.len() {
        let ch = bytes[i];
        match ch {
            b'"' | b'\'' | b'`' => {
                let Some(end) = scan_js_string(bytes, i) else {
                    return MdxSignal::Eof(
                        "Unterminated string literal".to_string(),
                        Box::new("md-ol-pad".to_string()),
                        Box::new("mdx".to_string()),
                    );
                };
                i = end;
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
                continue;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                let Some(rel_end) = find_subslice(&bytes[i + 2..], b"*/") else {
                    return MdxSignal::Eof(
                        "Unterminated block comment".to_string(),
                        Box::new("md-ol-pad".to_string()),
                        Box::new("mdx".to_string()),
                    );
                };
                i = i + 2 + rel_end + 2;
                continue;
            }
            b'{' => brace_depth += 1,
            b'}' => brace_depth = brace_depth.saturating_sub(1),
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            _ => {}
        }
        i += 1;
    }

    if brace_depth > 0 || paren_depth > 0 || bracket_depth > 0 {
        MdxSignal::Eof(
            "Unclosed delimiter in JS block".to_string(),
            Box::new("md-ol-pad".to_string()),
            Box::new("mdx".to_string()),
        )
    } else {
        MdxSignal::Ok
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

fn collect_fenced_code_spans(bytes: &[u8], from: usize) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut pos = from;
    let mut open: Option<(usize, u8, usize)> = None;

    while pos < bytes.len() {
        let line_end = find_line_end(bytes, pos).unwrap_or(bytes.len());
        let content_end = trim_line_ending(bytes, line_end);
        let line = &bytes[pos..content_end];

        let after_bq = skip_blockquote_prefixes(line);
        let indent_end = skip_spaces_and_tabs(line, after_bq);
        let rest = &line[indent_end..];

        if let Some((start, fence_char, fence_len)) = open {
            if is_closing_code_fence(rest, fence_char, fence_len) {
                spans.push((start, line_end));
                open = None;
            }
        } else if let Some((fence_char, fence_len)) = parse_opening_code_fence(rest) {
            open = Some((pos, fence_char, fence_len));
        }

        pos = line_end;
    }

    if let Some((start, _, _)) = open {
        spans.push((start, bytes.len()));
    }

    spans
}

fn find_inline_code_close(bytes: &[u8], mut i: usize, limit: usize, ticks: usize) -> Option<usize> {
    let end = limit.min(bytes.len());
    while i < end {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            if bytes[i] == b'\r' && i + 1 < end && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            // In CommonMark, inline code spans cannot cross blank lines (paragraph boundaries).
            let mut probe = i;
            while probe < end && (bytes[probe] == b' ' || bytes[probe] == b'\t') {
                probe += 1;
            }
            if probe >= end || bytes[probe] == b'\n' || bytes[probe] == b'\r' {
                return None;
            }
            i = probe;
            continue;
        }
        if bytes[i] == b'`' {
            let mut count = 1;
            while i + count < end && bytes[i + count] == b'`' {
                count += 1;
            }
            if count == ticks {
                return Some(i + count);
            }
            i += count;
            continue;
        }
        i += 1;
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn scan_js_string(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let quote = bytes[open_idx];
    let mut i = open_idx + 1;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'\\' {
            i = (i + 2).min(bytes.len());
            continue;
        }
        if quote != b'`' && (ch == b'\n' || ch == b'\r') {
            return None;
        }
        if ch == quote {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn scan_esm_statement(bytes: &[u8], start: usize) -> Option<usize> {
    let rest = &bytes[start..];
    let has_keyword = (rest.starts_with(b"import") || rest.starts_with(b"export"))
        && rest.get(6).is_some_and(u8::is_ascii_whitespace);
    if !has_keyword {
        return None;
    }

    let mut cursor = start + 7;
    let mut quote: u8 = 0;
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;

    while cursor < bytes.len() {
        let ch = bytes[cursor];
        if quote != 0 {
            if ch == b'\\' && cursor + 1 < bytes.len() {
                cursor += 2;
                continue;
            }
            if quote != b'`' && (ch == b'\n' || ch == b'\r') {
                // Single/double-quoted JS strings cannot span lines; prevent prose apostrophes
                // on a fallback pass from masking the rest of the file.
                quote = 0;
                if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 {
                    break;
                }
                cursor += 1;
                continue;
            }
            if ch == quote {
                quote = 0;
            }
            cursor += 1;
            continue;
        }
        match ch {
            b'"' | b'\'' | b'`' => quote = ch,
            b'{' => brace_depth += 1,
            b'}' => brace_depth = brace_depth.saturating_sub(1),
            b'(' => paren_depth += 1,
            b')' => paren_depth = paren_depth.saturating_sub(1),
            b'[' => bracket_depth += 1,
            b']' => bracket_depth = bracket_depth.saturating_sub(1),
            b'\n' | b'\r' if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                break;
            }
            _ => {}
        }
        cursor += 1;
    }

    Some(cursor)
}

fn is_jsx_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-'
}

fn scan_jsx_opening_tag(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'<') {
        return None;
    }
    let first = *bytes.get(start + 1)?;
    if !first.is_ascii_uppercase() {
        return None;
    }

    let mut i = start + 2;
    while i < bytes.len() && is_jsx_ident_cont(bytes[i]) {
        i += 1;
    }
    let next = *bytes.get(i)?;
    if !next.is_ascii_whitespace() && next != b'/' && next != b'>' {
        return None;
    }

    let mut quote: u8 = 0;
    let mut brace_depth = 0usize;
    while i < bytes.len() {
        let ch = bytes[i];
        if quote != 0 {
            if ch == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if ch == quote {
                quote = 0;
            }
            i += 1;
            continue;
        }
        match ch {
            b'"' | b'\'' | b'`' => quote = ch,
            b'{' => brace_depth += 1,
            b'}' => brace_depth = brace_depth.saturating_sub(1),
            b'>' if brace_depth == 0 => return Some(i + 1),
            _ => {}
        }
        i += 1;
    }

    None
}

fn scan_jsx_closing_tag(bytes: &[u8], start: usize) -> Option<usize> {
    if !bytes[start..].starts_with(b"</") {
        return None;
    }
    let first = *bytes.get(start + 2)?;
    if !first.is_ascii_uppercase() {
        return None;
    }

    let mut i = start + 3;
    while i < bytes.len() && is_jsx_ident_cont(bytes[i]) {
        i += 1;
    }
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'>') {
        Some(i + 1)
    } else {
        None
    }
}

fn scan_balanced_braces(bytes: &[u8], open_idx: usize) -> Option<usize> {
    if bytes.get(open_idx) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut quote: u8 = 0;
    let mut i = open_idx;

    while i < bytes.len() {
        let ch = bytes[i];
        if quote != 0 {
            if ch == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if ch == quote {
                quote = 0;
            }
            i += 1;
            continue;
        }
        match ch {
            b'"' | b'\'' | b'`' => quote = ch,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
        i += 1;
    }

    None
}
