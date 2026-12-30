//! Standard Markdown (`.md`) backend powered by `pulldown-cmark` streaming events.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{
    layout::{LineInfo, line_index_at_offset},
    plan::{OrderedItemSpan, OrderedListGroup},
};

fn parser_options() -> Options {
    Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS
        | Options::ENABLE_MATH
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Root,
    BlockQuote,
    List { ordered: bool },
    Item,
    Footnote { start_line: usize },
    OtherBlock,
}

#[derive(Debug)]
struct ContainerFrame {
    kind: ContainerKind,
    /// Last line (0-indexed) of an immediately preceding paragraph (or tight list item text)
    /// directly inside this container, used to detect paragraph-interrupting ordered lists.
    last_para_end_line: Option<usize>,
    /// Index in `groups` when `kind` is `ContainerKind::List { ordered: true }`.
    group_index: Option<usize>,
}

/// Extracts all ordered lists and their item source spans from `masked_input` in one pass.
pub(super) fn extract_ordered_lists(
    masked_input: &str,
    lines: &[LineInfo],
) -> Vec<OrderedListGroup> {
    let mut groups: Vec<OrderedListGroup> = Vec::new();
    let mut stack = vec![ContainerFrame {
        kind: ContainerKind::Root,
        last_para_end_line: None,
        group_index: None,
    }];
    let mut blockquote_depth = 0usize;

    for (event, range) in Parser::new_ext(masked_input, parser_options()).into_offset_iter() {
        match event {
            Event::Start(tag) => match tag {
                Tag::BlockQuote(_) => {
                    blockquote_depth += 1;
                    stack.push(ContainerFrame {
                        kind: ContainerKind::BlockQuote,
                        last_para_end_line: None,
                        group_index: None,
                    });
                }
                Tag::List(start_num) => {
                    let ordered = start_num.is_some();
                    let list_start_line = line_index_at_offset(lines, range.start);
                    let interrupts_paragraph = ordered
                        && stack
                            .last()
                            .and_then(|frame| frame.last_para_end_line)
                            .is_some_and(|para_end| list_start_line <= para_end + 1);
                    let group_index = if ordered {
                        let idx = groups.len();
                        groups.push(OrderedListGroup {
                            blockquote_depth,
                            interrupts_paragraph,
                            items: Vec::new(),
                        });
                        Some(idx)
                    } else {
                        None
                    };
                    stack.push(ContainerFrame {
                        kind: ContainerKind::List { ordered },
                        last_para_end_line: None,
                        group_index,
                    });
                }
                Tag::Item => {
                    let item_start_line = line_index_at_offset(lines, range.start);
                    let same_line_footnote = stack.iter().rev().any(|frame| {
                        matches!(frame.kind, ContainerKind::Footnote { start_line } if start_line == item_start_line)
                    });
                    if let Some(group_idx) = stack.last().and_then(|frame| frame.group_index) {
                        groups[group_idx].items.push(OrderedItemSpan {
                            start_offset: range.start,
                            end_offset: range.end,
                            same_line_footnote,
                        });
                    }
                    stack.push(ContainerFrame {
                        kind: ContainerKind::Item,
                        last_para_end_line: None,
                        group_index: None,
                    });
                }
                Tag::FootnoteDefinition(_) => {
                    let start_line = line_index_at_offset(lines, range.start);
                    stack.push(ContainerFrame {
                        kind: ContainerKind::Footnote { start_line },
                        last_para_end_line: None,
                        group_index: None,
                    });
                }
                Tag::Paragraph
                | Tag::Heading { .. }
                | Tag::CodeBlock(_)
                | Tag::HtmlBlock
                | Tag::Table(_)
                | Tag::TableHead
                | Tag::TableRow
                | Tag::TableCell
                | Tag::MetadataBlock(_)
                | Tag::DefinitionList
                | Tag::DefinitionListTitle
                | Tag::DefinitionListDefinition => {
                    stack.push(ContainerFrame {
                        kind: ContainerKind::OtherBlock,
                        last_para_end_line: None,
                        group_index: None,
                    });
                }
                // Inline tags inside a tight list item still count as paragraph text.
                _ => record_tight_item_inline(&mut stack, lines, range.end),
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::BlockQuote(_) => {
                    blockquote_depth = blockquote_depth.saturating_sub(1);
                    pop_container(&mut stack, None);
                }
                TagEnd::List(_) | TagEnd::Item | TagEnd::FootnoteDefinition => {
                    pop_container(&mut stack, None);
                }
                TagEnd::Paragraph => {
                    let end_line = range_end_line(masked_input, lines, range.start, range.end);
                    pop_container(&mut stack, Some(end_line));
                }
                TagEnd::Heading(_)
                | TagEnd::CodeBlock
                | TagEnd::HtmlBlock
                | TagEnd::Table
                | TagEnd::TableHead
                | TagEnd::TableRow
                | TagEnd::TableCell
                | TagEnd::MetadataBlock(_)
                | TagEnd::DefinitionList
                | TagEnd::DefinitionListTitle
                | TagEnd::DefinitionListDefinition => {
                    pop_container(&mut stack, None);
                }
                _ => record_tight_item_inline(&mut stack, lines, range.end),
            },
            Event::Rule => {
                if let Some(frame) = stack.last_mut() {
                    frame.last_para_end_line = None;
                }
            }
            Event::Text(_)
            | Event::Code(_)
            | Event::InlineMath(_)
            | Event::DisplayMath(_)
            | Event::InlineHtml(_)
            | Event::SoftBreak
            | Event::HardBreak
            | Event::TaskListMarker(_)
            | Event::FootnoteReference(_) => {
                record_tight_item_inline(&mut stack, lines, range.end);
            }
            Event::Html(_) => {}
        }
    }

    groups
}

/// Checks whether two masked standard Markdown documents produce an identical `pulldown-cmark`
/// event stream (rendering invariance guard).
pub(super) fn events_equivalent(before_masked: &str, after_masked: &str) -> bool {
    let opts = parser_options();
    Parser::new_ext(before_masked, opts).eq(Parser::new_ext(after_masked, opts))
}

fn pop_container(stack: &mut Vec<ContainerFrame>, para_end_line: Option<usize>) {
    if stack.len() > 1 {
        stack.pop();
    }
    if let Some(parent) = stack.last_mut() {
        parent.last_para_end_line = para_end_line;
    }
}

fn record_tight_item_inline(stack: &mut [ContainerFrame], lines: &[LineInfo], end_offset: usize) {
    if let Some(frame) = stack.last_mut()
        && frame.kind == ContainerKind::Item
    {
        let last_byte = end_offset.saturating_sub(1);
        frame.last_para_end_line = Some(line_index_at_offset(lines, last_byte));
    }
}

fn range_end_line(input: &str, lines: &[LineInfo], start: usize, end: usize) -> usize {
    let bytes = input.as_bytes();
    let mut pos = end.min(bytes.len());
    while pos > start && matches!(bytes[pos - 1], b'\n' | b'\r') {
        pos -= 1;
    }
    let target = pos.saturating_sub(1).max(start);
    line_index_at_offset(lines, target)
}
