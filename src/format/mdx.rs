//! Hardened native MDX (`.mdx`) backend backed by `markdown-rs`, with panic containment,
//! iterative AST traversal/deallocation, JS lexical scanning, and a parse budget guard.

use std::{cell::Cell, panic::AssertUnwindSafe, rc::Rc, sync::Once};

use markdown::{
    Constructs, MdxSignal, ParseOptions,
    mdast::{AttributeContent, AttributeValue, Node},
    to_mdast,
    unist::Position,
};

use super::{
    layout::{LineInfo, line_index_at_offset},
    plan::{OrderedItemSpan, OrderedListGroup},
};

/// Maximum AST nesting depth accepted for `PartialEq` structural comparisons (guards against
/// recursive `PartialEq` stack overflow on pathological inputs).
const MAX_SAFE_AST_DEPTH: usize = 256;

/// Multiplier for total bytes scanned across `mdx_esm_parse` and `mdx_expression_parse` callbacks,
/// preventing O(n^2) CPU exhaustion in `markdown-rs` 1.0 on inputs with thousands of `}` or blank
/// lines inside JS blocks.
const MDX_PARSE_BUDGET_FACTOR: usize = 32;
const MIN_MDX_BUDGET_BASE: usize = 4096;

/// Wrapper around `markdown::mdast::Node` whose `Drop` drains children iteratively so deeply
/// nested trees cannot overflow the call stack on deallocation.
#[derive(PartialEq)]
pub(super) struct SafeAst(Node);

impl Drop for SafeAst {
    fn drop(&mut self) {
        let Some(children) = self.0.children_mut() else {
            return;
        };
        let mut pending = std::mem::take(children);
        while let Some(mut node) = pending.pop() {
            if let Some(grandchildren) = node.children_mut() {
                pending.append(grandchildren);
            }
        }
    }
}

thread_local! {
    /// Set only while `parse_without_crashing` is running inside `markdown-rs`.
    static RECOVERING_MDX_PARSE: Cell<bool> = const { Cell::new(false) };
}

fn parse_without_crashing<T, E>(parse: impl FnOnce() -> Result<T, E>) -> Option<T> {
    static INSTALL_HOOK: Once = Once::new();
    INSTALL_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !RECOVERING_MDX_PARSE.get() {
                previous(info);
            }
        }));
    });

    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            RECOVERING_MDX_PARSE.set(false);
        }
    }

    RECOVERING_MDX_PARSE.set(true);
    let _guard = Guard;
    std::panic::catch_unwind(AssertUnwindSafe(parse))
        .ok()
        .and_then(Result::ok)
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

/// Parses an MDX document with panic recovery and an O(n^2) callback budget.
pub(super) fn parse_mdx(input: &str) -> Option<SafeAst> {
    let budget_limit = input
        .len()
        .max(MIN_MDX_BUDGET_BASE)
        .saturating_mul(MDX_PARSE_BUDGET_FACTOR);
    let esm_budget = Rc::new(Cell::new(budget_limit));
    let expr_budget = Rc::clone(&esm_budget);

    let options = ParseOptions {
        constructs: mdx_constructs(),
        mdx_esm_parse: Some(Box::new(move |value| {
            check_balanced_js_with_budget(value, &esm_budget)
        })),
        mdx_expression_parse: Some(Box::new(move |value, _kind| {
            check_balanced_js_with_budget(value, &expr_budget)
        })),
        ..ParseOptions::default()
    };

    let root = parse_without_crashing(|| to_mdast(input, &options))?;
    let ast = SafeAst(root);
    if exceeds_safe_depth(&ast.0, MAX_SAFE_AST_DEPTH) {
        return None;
    }
    Some(ast)
}

fn exceeds_safe_depth(root: &Node, max_depth: usize) -> bool {
    let mut stack = vec![(root, 0usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > max_depth {
            return true;
        }
        if let Some(children) = node.children() {
            for child in children {
                stack.push((child, depth + 1));
            }
        }
    }
    false
}

/// Iteratively extracts all ordered lists from an MDX AST.
pub(super) fn extract_ordered_lists(ast: &SafeAst, lines: &[LineInfo]) -> Vec<OrderedListGroup> {
    struct Frame<'a> {
        node: &'a Node,
        blockquote_depth: usize,
        interrupts_paragraph: bool,
        footnote_start_line: Option<usize>,
    }

    let mut groups = Vec::new();
    let mut stack = vec![Frame {
        node: &ast.0,
        blockquote_depth: 0,
        interrupts_paragraph: false,
        footnote_start_line: None,
    }];

    while let Some(frame) = stack.pop() {
        let next_bq = if matches!(frame.node, Node::Blockquote(_)) {
            frame.blockquote_depth + 1
        } else {
            frame.blockquote_depth
        };
        let next_fn_line = if let Node::FootnoteDefinition(def) = frame.node {
            def.position
                .as_ref()
                .map(|pos| line_index_at_offset(lines, pos.start.offset))
        } else {
            frame.footnote_start_line
        };

        if let Node::List(list) = frame.node
            && list.ordered
            && !list.children.is_empty()
        {
            let mut items = Vec::with_capacity(list.children.len());
            let mut valid = true;
            for child in &list.children {
                let Node::ListItem(item) = child else {
                    valid = false;
                    break;
                };
                let Some(pos) = item.position.as_ref() else {
                    valid = false;
                    break;
                };
                let start_line = line_index_at_offset(lines, pos.start.offset);
                items.push(OrderedItemSpan {
                    start_offset: pos.start.offset,
                    end_offset: pos.end.offset,
                    same_line_footnote: frame.footnote_start_line == Some(start_line),
                });
            }
            if valid {
                groups.push(OrderedListGroup {
                    blockquote_depth: frame.blockquote_depth,
                    interrupts_paragraph: frame.interrupts_paragraph,
                    items,
                });
            }
        }

        if let Some(children) = frame.node.children() {
            // Push in reverse order so source order is preserved when popping.
            for idx in (0..children.len()).rev() {
                let child = &children[idx];
                let prev = idx.checked_sub(1).and_then(|i| children.get(i));
                let interrupts = list_interrupts_paragraph(prev, child);
                stack.push(Frame {
                    node: child,
                    blockquote_depth: next_bq,
                    interrupts_paragraph: interrupts,
                    footnote_start_line: next_fn_line,
                });
            }
        }
    }

    groups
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

/// Iteratively zeros all source positions and MDX expression stops so two ASTs can be compared
/// purely by structure and literal values.
pub(super) fn strip_positions(ast: &mut SafeAst) {
    let zero_pos = Position::new(1, 1, 0, 1, 1, 0);
    let mut stack = vec![&mut ast.0];
    while let Some(node) = stack.pop() {
        if let Some(position) = node.position_mut() {
            *position = zero_pos.clone();
        }
        match node {
            Node::MdxFlowExpression(expr) => expr.stops.clear(),
            Node::MdxTextExpression(expr) => expr.stops.clear(),
            Node::MdxjsEsm(esm) => esm.stops.clear(),
            Node::MdxJsxFlowElement(el) => strip_attribute_stops(&mut el.attributes),
            Node::MdxJsxTextElement(el) => strip_attribute_stops(&mut el.attributes),
            _ => {}
        }
        if let Some(children) = node.children_mut() {
            for child in children {
                stack.push(child);
            }
        }
    }
}

fn strip_attribute_stops(attributes: &mut [AttributeContent]) {
    for attr in attributes {
        match attr {
            AttributeContent::Expression(expr) => expr.stops.clear(),
            AttributeContent::Property(prop) => {
                if let Some(AttributeValue::Expression(expr)) = &mut prop.value {
                    expr.stops.clear();
                }
            }
        }
    }
}

fn check_balanced_js_with_budget(source: &str, budget: &Cell<usize>) -> MdxSignal {
    let cost = source.len().max(1);
    let remaining = budget.get();
    if cost > remaining {
        budget.set(0);
        return MdxSignal::Error(
            "MDX parse budget exceeded".to_string(),
            0,
            Box::new("md-ol-pad".to_string()),
            Box::new("mdx-budget".to_string()),
        );
    }
    budget.set(remaining - cost);
    check_balanced_js(source)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delim {
    Brace,
    Paren,
    Bracket,
    TemplateExpr,
}

/// Iterative JS lexical balance checker passed to `markdown-rs` `mdx_esm_parse` and
/// `mdx_expression_parse`.
///
/// Handles quoted strings (including CRLF escaped line continuations), nested template literals
/// with `${...}` interpolations, line/block comments, basic RegExp literals in expression
/// position, and matched delimiters without pulling in a full JS parser.
fn check_balanced_js(source: &str) -> MdxSignal {
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut stack: Vec<Delim> = Vec::new();
    let mut in_template = false;
    let mut regex_allowed = true;

    while i < bytes.len() {
        if in_template {
            match bytes[i] {
                b'\\' => {
                    i = advance_js_escape(bytes, i);
                }
                b'`' => {
                    in_template = false;
                    regex_allowed = false;
                    i += 1;
                }
                b'$' if bytes.get(i + 1) == Some(&b'{') => {
                    stack.push(Delim::TemplateExpr);
                    in_template = false;
                    regex_allowed = true;
                    i += 2;
                }
                _ => {
                    i += 1;
                }
            }
            continue;
        }

        let ch = bytes[i];
        match ch {
            b' ' | b'\t' | b'\n' | b'\r' => {
                i += 1;
            }
            b'"' | b'\'' => {
                let Some(end) = scan_quoted_string(bytes, i) else {
                    return js_eof("Unterminated string literal");
                };
                regex_allowed = false;
                i = end;
            }
            b'`' => {
                in_template = true;
                i += 1;
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let Some(rel_end) = find_subslice(&bytes[i + 2..], b"*/") else {
                    return js_eof("Unterminated block comment");
                };
                i = i + 2 + rel_end + 2;
            }
            b'/' if regex_allowed => {
                if let Some(end) = scan_regex_literal(bytes, i) {
                    regex_allowed = false;
                    i = end;
                } else {
                    // Treat as division operator if not a valid single-line regex literal.
                    regex_allowed = true;
                    i += 1;
                }
            }
            b'/' => {
                regex_allowed = true;
                i += 1;
            }
            b'{' => {
                stack.push(Delim::Brace);
                regex_allowed = true;
                i += 1;
            }
            b'(' => {
                stack.push(Delim::Paren);
                regex_allowed = true;
                i += 1;
            }
            b'[' => {
                stack.push(Delim::Bracket);
                regex_allowed = true;
                i += 1;
            }
            b'}' => match stack.pop() {
                Some(Delim::TemplateExpr) => {
                    in_template = true;
                    i += 1;
                }
                Some(Delim::Brace) => {
                    regex_allowed = true;
                    i += 1;
                }
                _ => return js_error("Unexpected closing brace", i),
            },
            b')' => {
                if stack.pop() != Some(Delim::Paren) {
                    return js_error("Unexpected closing parenthesis", i);
                }
                regex_allowed = false;
                i += 1;
            }
            b']' => {
                if stack.pop() != Some(Delim::Bracket) {
                    return js_error("Unexpected closing bracket", i);
                }
                regex_allowed = false;
                i += 1;
            }
            b'=' | b',' | b';' | b':' | b'?' | b'!' | b'&' | b'|' | b'^' | b'~' | b'<' | b'>'
            | b'+' | b'-' | b'*' | b'%' => {
                regex_allowed = true;
                i += 1;
            }
            b if is_js_ident_start(b) => {
                let start = i;
                i += 1;
                while i < bytes.len() && is_js_ident_continue(bytes[i]) {
                    i += 1;
                }
                regex_allowed = is_regex_preceding_keyword(&source[start..i]);
            }
            _ => {
                regex_allowed = false;
                i += 1;
            }
        }
    }

    if in_template || !stack.is_empty() {
        js_eof("Unclosed delimiter in JS block")
    } else {
        MdxSignal::Ok
    }
}

fn js_eof(msg: &str) -> MdxSignal {
    MdxSignal::Eof(
        msg.to_string(),
        Box::new("md-ol-pad".to_string()),
        Box::new("mdx".to_string()),
    )
}

fn js_error(msg: &str, offset: usize) -> MdxSignal {
    MdxSignal::Error(
        msg.to_string(),
        offset,
        Box::new("md-ol-pad".to_string()),
        Box::new("mdx".to_string()),
    )
}

fn advance_js_escape(bytes: &[u8], backslash_idx: usize) -> usize {
    if bytes.get(backslash_idx + 1) == Some(&b'\r') && bytes.get(backslash_idx + 2) == Some(&b'\n')
    {
        backslash_idx + 3
    } else {
        (backslash_idx + 2).min(bytes.len())
    }
}

fn scan_quoted_string(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let quote = bytes[open_idx];
    let mut i = open_idx + 1;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'\\' {
            i = advance_js_escape(bytes, i);
            continue;
        }
        if ch == b'\n' || ch == b'\r' {
            return None;
        }
        if ch == quote {
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn scan_regex_literal(bytes: &[u8], open_idx: usize) -> Option<usize> {
    let mut i = open_idx + 1;
    let mut in_char_class = false;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'\n' || ch == b'\r' {
            return None;
        }
        if ch == b'\\' {
            if i + 1 >= bytes.len() || bytes[i + 1] == b'\n' || bytes[i + 1] == b'\r' {
                return None;
            }
            i += 2;
            continue;
        }
        if in_char_class {
            if ch == b']' {
                in_char_class = false;
            }
            i += 1;
            continue;
        }
        match ch {
            b'[' => {
                in_char_class = true;
                i += 1;
            }
            b'/' => {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                return Some(i);
            }
            _ => i += 1,
        }
    }
    None
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn is_js_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'$'
}

fn is_js_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'$'
}

fn is_regex_preceding_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "return"
            | "typeof"
            | "void"
            | "delete"
            | "in"
            | "of"
            | "instanceof"
            | "case"
            | "throw"
            | "yield"
            | "await"
            | "new"
            | "else"
            | "do"
    )
}
