use md_ol_pad::{FormatOptions, format_ordered_lists};

fn fmt_md(input: &str) -> (String, bool) {
    let res = format_ordered_lists(input, FormatOptions::default());
    (res.content, res.changed)
}

fn fmt_mdx(input: &str) -> (String, bool) {
    let res = format_ordered_lists(input, FormatOptions { mdx: true });
    (res.content, res.changed)
}

#[test]
fn keeps_single_digit_lists_unchanged_and_pads_multi_digit_lists_idempotently() {
    let single = "1. one\n2. two\n9. nine\n";
    assert_eq!(fmt_md(single), (single.to_string(), false));

    let eleven: String = (1..=11).map(|i| format!("{i}. item {i}\n")).collect();
    let expected: String = (1..=11).map(|i| format!("{i:02}. item {i}\n")).collect();

    let (formatted, changed) = fmt_md(&eleven);
    assert!(changed);
    assert_eq!(formatted, expected);
    assert_eq!(fmt_md(&formatted), (expected, false));
}

#[test]
fn pads_three_digit_lists_zero_starts_and_trims_redundant_zeros() {
    let hundred = "1. first\n9. ninth\n10. tenth\n100. hundredth\n";
    let expected_hundred = "001. first\n009. ninth\n010. tenth\n100. hundredth\n";
    assert_eq!(fmt_md(hundred).0, expected_hundred);

    let zero_based = "0. zero\n1. one\n10. ten\n";
    assert_eq!(fmt_md(zero_based).0, "00. zero\n01. one\n10. ten\n");

    let shrunk = "01. a\n02. b\n05. c\n";
    assert_eq!(fmt_md(shrunk).0, "1. a\n2. b\n5. c\n");

    let over_padded = "001. a\n010. b\n";
    assert_eq!(fmt_md(over_padded).0, "01. a\n10. b\n");
}

#[test]
fn aligns_independent_lists_separately_and_preserves_delimiters() {
    let md = [
        "1. a",
        "2. b",
        "",
        "## Next",
        "",
        "1) x",
        "10) y",
        "",
        "1. single",
        "2. list",
        "",
    ]
    .join("\n");
    let expected = [
        "1. a",
        "2. b",
        "",
        "## Next",
        "",
        "01) x",
        "10) y",
        "",
        "1. single",
        "2. list",
        "",
    ]
    .join("\n");

    assert_eq!(fmt_md(&md).0, expected);
}

#[test]
fn treats_loose_lists_as_one_list_without_polluting_blank_lines() {
    let md = "1. first\n\n2. second\n\n10. tenth\n";
    let expected = "01. first\n\n02. second\n\n10. tenth\n";
    assert_eq!(fmt_md(md).0, expected);
}

#[test]
fn adjusts_nested_lists_continuations_and_code_blocks_reversibly() {
    let md = [
        "1. outer 1",
        "   continuation line",
        "lazy continuation",
        "   - nested bullet",
        "     bullet cont",
        "   1. inner 1",
        "      inner cont",
        "   10. inner 10",
        "",
        "   ```js",
        "   const x = 1",
        "   ```",
        "10. outer 10",
        "",
    ]
    .join("\n");

    let expected = [
        "01. outer 1",
        "    continuation line",
        "lazy continuation",
        "    - nested bullet",
        "      bullet cont",
        "    01. inner 1",
        "        inner cont",
        "    10. inner 10",
        "",
        "    ```js",
        "    const x = 1",
        "    ```",
        "10. outer 10",
        "",
    ]
    .join("\n");

    let (padded, changed) = fmt_md(&md);
    assert!(changed);
    assert_eq!(padded, expected);
    assert!(!fmt_md(&padded).1);

    // Shrinking both outer and inner lists back below 10 should restore original indentation.
    let trimmed = expected
        .replace("    10. inner 10\n", "    02. inner 2\n")
        .replace("10. outer 10\n", "02. outer 2\n");
    let expected_restored = md
        .replace("   10. inner 10\n", "   2. inner 2\n")
        .replace("10. outer 10\n", "2. outer 2\n");
    assert_eq!(fmt_md(&trimmed).0, expected_restored);
}

#[test]
fn handles_blockquotes_and_container_directives_including_nested_ones() {
    let md = [
        "> 1. quote 1",
        ">    quote cont",
        "> 10. quote 10",
        "",
        "1. outer 1",
        "   > 1. inner q1",
        "   >    inner q cont",
        "   > 10. inner q10",
        "10. outer 10",
        "",
        ":::sidenote{#demo}",
        "1. side 1",
        "10. side 10",
        ":::",
        "",
        ":::note",
        "2. starts at two",
        "10. ends at ten",
        ":::",
        "",
        "1. with directive",
        "   :::tip",
        "   1. nested dir 1",
        "   10. nested dir 10",
        "   :::",
        "10. end",
        "",
    ]
    .join("\n");

    let expected = [
        "> 01. quote 1",
        ">     quote cont",
        "> 10. quote 10",
        "",
        "01. outer 1",
        "    > 01. inner q1",
        "    >     inner q cont",
        "    > 10. inner q10",
        "10. outer 10",
        "",
        ":::sidenote{#demo}",
        "01. side 1",
        "10. side 10",
        ":::",
        "",
        ":::note",
        "02. starts at two",
        "10. ends at ten",
        ":::",
        "",
        "01. with directive",
        "    :::tip",
        "    01. nested dir 1",
        "    10. nested dir 10",
        "    :::",
        "10. end",
        "",
    ]
    .join("\n");

    let (formatted, changed) = fmt_md(&md);
    assert!(changed);
    assert_eq!(formatted, expected);
    assert!(!fmt_md(&formatted).1);
}

#[test]
fn skips_frontmatter_code_blocks_math_blocks_and_html_comments() {
    let md = [
        "---",
        "title: |",
        "  1. frontmatter",
        "  10. frontmatter",
        "---",
        "",
        "```markdown",
        "1. fenced",
        ":::note",
        "10. fenced",
        "```",
        "",
        "~~~md",
        "1. tilde fenced",
        "10. tilde fenced",
        "~~~",
        "",
        "    1. indented code",
        "    10. indented code",
        "",
        "$$",
        "1. math",
        "10. math",
        "$$",
        "",
        "<!--",
        "1. comment",
        "10. comment",
        "-->",
        "",
        "1. real 1",
        "10. real 10",
        "",
    ]
    .join("\n");

    let expected = md.replace("1. real 1", "01. real 1");
    assert_eq!(fmt_md(&md).0, expected);

    let toml_fm = "+++\ntitle = \"\"\"\n1. toml\n10. toml\n\"\"\"\n+++\n\n1. a\n10. b\n";
    let expected_toml = "+++\ntitle = \"\"\"\n1. toml\n10. toml\n\"\"\"\n+++\n\n01. a\n10. b\n";
    assert_eq!(fmt_md(toml_fm).0, expected_toml);
}

#[test]
fn handles_native_mdx_with_multibyte_utf8_and_fallback_for_non_standard_mdx() {
    let mdx = [
        "---",
        "title: 中文标题",
        "---",
        "",
        "import { Demo } from \"./Demo\"",
        "export const raw = `",
        "1. js template 中文",
        "10. js template",
        "`",
        "",
        "{/*",
        "1. 中文 jsx comment",
        "10. jsx comment",
        "*/}",
        "",
        "<Demo",
        "  label=\"中文标签\"",
        "  text={`",
        "1. prop {",
        "10. prop",
        "`}",
        "/>",
        "",
        "<Sidenote id=\"s1\">",
        "",
        "1. 正文第一项",
        "10. 正文第十项",
        "",
        "</Sidenote>",
        "",
    ]
    .join("\n");

    let expected_mdx = mdx.replace("1. 正文第一项", "01. 正文第一项");
    let (formatted, changed) = fmt_mdx(&mdx);
    assert!(changed);
    assert_eq!(formatted, expected_mdx);
    assert!(!fmt_mdx(&formatted).1);

    // Non-standard MDX containing HTML comments and bare `<` triggers the byte-preserving
    // mask fallback without failing or corrupting multibyte offsets.
    let non_standard_mdx = [
        "import { Box } from \"./Box\"",
        "export const sample = `",
        "1. 示例",
        "10. 示例",
        "`",
        "",
        "<!-- HTML 注释 1. 跳过 10. 跳过 -->",
        "",
        "当 x < 10 时：",
        "",
        "{/* 中文注释 1. a 10. b */}",
        "",
        "<Box title=\"中文标题\" />",
        "",
        "1. 真实列表项一",
        "10. 真实列表项十",
        "",
    ]
    .join("\n");

    let expected_fallback = non_standard_mdx.replace("1. 真实列表项一", "01. 真实列表项一");
    let (fallback_out, fallback_changed) = fmt_mdx(&non_standard_mdx);
    assert!(fallback_changed);
    assert_eq!(fallback_out, expected_fallback);
    assert!(!fmt_mdx(&fallback_out).1);
}

#[test]
fn handles_gfm_footnotes_and_task_lists() {
    let md = [
        "1. [x] done",
        "10. [ ] todo",
        "",
        "Ref[^1]",
        "",
        "[^1]:",
        "    1. footnote item 1",
        "    10. footnote item 10",
        "",
    ]
    .join("\n");

    let expected = [
        "01. [x] done",
        "10. [ ] todo",
        "",
        "Ref[^1]",
        "",
        "[^1]:",
        "    01. footnote item 1",
        "    10. footnote item 10",
        "",
    ]
    .join("\n");

    assert_eq!(fmt_md(&md).0, expected);
}

#[test]
fn preserves_crlf_line_endings_and_utf8_bom() {
    let crlf = "\u{FEFF}---\r\ntitle: x\r\n---\r\n\r\n1. a\r\n10. b\r\n";
    let expected = "\u{FEFF}---\r\ntitle: x\r\n---\r\n\r\n01. a\r\n10. b\r\n";
    let (formatted, changed) = fmt_md(crlf);
    assert!(changed);
    assert_eq!(formatted, expected);
    assert!(!fmt_md(&formatted).1);
}

#[test]
fn handles_indented_top_level_lists_and_blank_first_line_items() {
    let md = [
        "  1. indented",
        "     cont",
        "  10. tenth",
        "",
        "---",
        "",
        "1.",
        "   body on next line",
        "10. tenth",
        "",
    ]
    .join("\n");

    let expected = [
        "  01. indented",
        "      cont",
        "  10. tenth",
        "",
        "---",
        "",
        "01.",
        "    body on next line",
        "10. tenth",
        "",
    ]
    .join("\n");

    let (formatted, changed) = fmt_md(&md);
    assert!(changed);
    assert_eq!(formatted, expected);
    assert!(!fmt_md(&formatted).1);
}
