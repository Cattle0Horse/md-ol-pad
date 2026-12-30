//! Pure in-memory ordered-list formatting pipeline:
//! `strip_bom -> fast pre-scan -> mask -> parse -> plan -> patch -> structure guard`.

mod layout;
mod mdx;
mod patch;
mod plan;
mod pulldown;

use crate::{FormatOptions, FormatResult, mask};

pub(crate) fn format_ordered_lists(content: &str, options: FormatOptions) -> FormatResult {
    match format_ordered_lists_if_changed(content, options) {
        Some(updated) => FormatResult {
            content: updated,
            changed: true,
        },
        None => FormatResult {
            content: content.to_string(),
            changed: false,
        },
    }
}

/// Formats `content` and returns `Some(updated)` only when the output actually differs, avoiding
/// cloning unchanged documents on the CLI batch path.
pub(crate) fn format_ordered_lists_if_changed(
    content: &str,
    options: FormatOptions,
) -> Option<String> {
    let (bom, body) = mask::strip_bom(content);
    if body.is_empty() || !may_need_ordered_list_padding(body) {
        return None;
    }

    let masked = mask::mask_document(body, options.mdx);
    let lines = layout::build_line_index(body);

    let updated_body = if options.mdx {
        format_mdx_body(body, &masked, &lines)?
    } else {
        format_standard_body(body, &masked, &lines)?
    };

    if updated_body == body {
        return None;
    }

    if bom.is_empty() {
        Some(updated_body)
    } else {
        let mut next = String::with_capacity(bom.len() + updated_body.len());
        next.push_str(bom);
        next.push_str(&updated_body);
        Some(next)
    }
}

/// Zero-allocation byte pre-scan: an ordered list can only gain or shed leading zeros if the
/// source contains at least one 2+ digit sequence followed by `.` or `)` and horizontal
/// whitespace or end-of-line/EOF (CommonMark §5.2).
fn may_need_ordered_list_padding(body: &str) -> bool {
    let bytes = body.as_bytes();
    let mut digits = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_digit() {
            digits += 1;
        } else {
            if (2..=9).contains(&digits)
                && (b == b'.' || b == b')')
                && bytes
                    .get(i + 1)
                    .is_none_or(|&next| matches!(next, b' ' | b'\t' | b'\n' | b'\r'))
            {
                return true;
            }
            digits = 0;
        }
        i += 1;
    }
    false
}

fn format_standard_body(body: &str, masked: &str, lines: &[layout::LineInfo]) -> Option<String> {
    let groups = pulldown::extract_ordered_lists(masked, lines);
    if groups.is_empty() {
        return None;
    }
    let plan = plan::plan_ordered_list_edits(&groups, None, body, lines);
    if plan.is_empty() {
        return None;
    }
    let candidate = patch::apply_plan(body, lines, plan)?;
    if candidate == body {
        return None;
    }

    let preserves = |text: &str| {
        let after_masked = mask::mask_document(text, false);
        pulldown::events_equivalent(masked, &after_masked)
    };
    if preserves(&candidate) {
        return Some(candidate);
    }

    isolate_safe_groups(&groups, body, lines, &preserves)
}

fn format_mdx_body(body: &str, masked: &str, lines: &[layout::LineInfo]) -> Option<String> {
    let mut before_ast = mdx::parse_mdx(masked)?;
    let groups = mdx::extract_ordered_lists(&before_ast, lines);
    if groups.is_empty() {
        return None;
    }
    let plan = plan::plan_ordered_list_edits(&groups, None, body, lines);
    if plan.is_empty() {
        return None;
    }
    let candidate = patch::apply_plan(body, lines, plan)?;
    if candidate == body {
        return None;
    }

    mdx::strip_positions(&mut before_ast);
    let preserves = |text: &str| {
        let after_masked = mask::mask_document(text, true);
        let Some(mut after_ast) = mdx::parse_mdx(&after_masked) else {
            return false;
        };
        mdx::strip_positions(&mut after_ast);
        before_ast == after_ast
    };
    if preserves(&candidate) {
        return Some(candidate);
    }

    isolate_safe_groups(&groups, body, lines, &preserves)
}

/// When a whole-document edit alters parsed structure (e.g. shrinking an inner list captures a
/// parent paragraph, or a marker-adjacent tab crosses CommonMark's 5-column indented code
/// threshold), bisect active ordered list groups so safe lists still format while unsafe ones
/// are skipped cleanly.
fn isolate_safe_groups(
    groups: &[plan::OrderedListGroup],
    body: &str,
    lines: &[layout::LineInfo],
    preserves: &impl Fn(&str) -> bool,
) -> Option<String> {
    let active = plan::active_group_indices(groups, body, lines);
    if active.len() <= 1 {
        return None;
    }

    let renders_ok = |subset: &[usize]| -> bool {
        let plan = plan::plan_ordered_list_edits(groups, Some(subset), body, lines);
        if plan.is_empty() {
            return true;
        }
        patch::apply_plan(body, lines, plan).is_some_and(|text| preserves(&text))
    };

    let mut kept = bisect_safe_groups(&active, &renders_ok);
    if kept.len() > 1 && !renders_ok(&kept) {
        let candidates = std::mem::take(&mut kept);
        for idx in candidates {
            kept.push(idx);
            if !renders_ok(&kept) {
                kept.pop();
            }
        }
    }
    if kept.is_empty() {
        return None;
    }

    let plan = plan::plan_ordered_list_edits(groups, Some(&kept), body, lines);
    patch::apply_plan(body, lines, plan)
}

fn bisect_safe_groups(groups: &[usize], renders_ok: &impl Fn(&[usize]) -> bool) -> Vec<usize> {
    if groups.is_empty() || renders_ok(groups) {
        return groups.to_vec();
    }
    if groups.len() == 1 {
        return Vec::new();
    }
    let (left, right) = groups.split_at(groups.len() / 2);
    let mut kept = bisect_safe_groups(left, renders_ok);
    kept.extend(bisect_safe_groups(right, renders_ok));
    kept
}
