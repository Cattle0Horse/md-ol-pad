//! Lightweight JS lexical balance checker passed to `markdown-rs` native MDX hooks.

use markdown::MdxSignal;

/// Lightweight JS lexical balance checker passed to `markdown-rs` `mdx_esm_parse` and
/// `mdx_expression_parse`.
///
/// `markdown-rs` requires an `mdx_esm_parse` callback to recognize `import`/`export` blocks at
/// all (otherwise ESM lines are parsed as regular Markdown paragraphs). Checking string literals,
/// comments, and bracket nesting lets multi-line template literals containing ordered lists stay
/// inside ESM/expression nodes without pulling in a full JS parser.
pub(super) fn check_balanced_js(source: &str) -> MdxSignal {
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
