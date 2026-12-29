//! Pure in-memory ordered-list formatting pipeline:
//! `strip_bom -> mask -> parse -> plan -> patch`.

mod layout;
mod mdx;
mod patch;
mod plan;

use markdown::{Constructs, ParseOptions, mdast::Node, to_mdast};

use crate::{FormatOptions, FormatResult, mask};

pub(crate) fn format_ordered_lists(content: &str, options: FormatOptions) -> FormatResult {
    let (bom, body) = mask::strip_bom(content);
    if body.is_empty() {
        return FormatResult {
            content: content.to_string(),
            changed: false,
        };
    }

    let directive_masked = mask::mask_container_directives(body);
    let Some(tree) = parse_markdown_ast(&directive_masked, options.mdx) else {
        return FormatResult {
            content: content.to_string(),
            changed: false,
        };
    };
    let lines = layout::build_line_index(body);
    let plan = plan::plan_ordered_list_edits(&tree, body, &lines);

    if plan.is_empty() {
        return FormatResult {
            content: content.to_string(),
            changed: false,
        };
    }

    let updated_body = patch::apply_plan(body, &lines, plan);
    let mut next = String::with_capacity(bom.len() + updated_body.len());
    next.push_str(bom);
    next.push_str(&updated_body);

    let changed = next != content;
    FormatResult {
        content: next,
        changed,
    }
}

fn base_markdown_constructs() -> Constructs {
    Constructs {
        frontmatter: true,
        math_flow: true,
        math_text: true,
        gfm_footnote_definition: true,
        gfm_strikethrough: true,
        gfm_table: true,
        gfm_task_list_item: true,
        ..Constructs::default()
    }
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

fn parse_markdown_ast(input: &str, mdx: bool) -> Option<Node> {
    if mdx {
        let mdx_options = ParseOptions {
            constructs: mdx_constructs(),
            mdx_esm_parse: Some(Box::new(mdx::check_balanced_js)),
            mdx_expression_parse: Some(Box::new(|value, _kind| mdx::check_balanced_js(value))),
            ..ParseOptions::default()
        };
        return to_mdast(input, &mdx_options).ok();
    }

    let standard_options = ParseOptions {
        constructs: base_markdown_constructs(),
        ..ParseOptions::default()
    };
    Some(to_mdast(input, &standard_options).expect("standard Markdown parsing cannot fail"))
}
