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

#[test]
fn skips_paragraph_interrupting_lists_while_padding_blank_line_separated_ones() {
    let top_level = "Steps:\n1. first\n10. tenth\n";
    assert_eq!(fmt_md(top_level), (top_level.to_string(), false));

    let tight_under_bullet = "- parent\n  1. child 1\n  10. child 10\n";
    assert_eq!(
        fmt_md(tight_under_bullet),
        (tight_under_bullet.to_string(), false)
    );

    // Outer list is not interrupting a paragraph and still pads + shifts the nested block,
    // while the tight inner list keeps literal `1.` so it stays a nested list in CommonMark.
    let tight_nested_ordered = [
        "1. outer 1",
        "   1. inner 1",
        "   10. inner 10",
        "10. outer 10",
        "",
    ]
    .join("\n");
    let expected_tight = [
        "01. outer 1",
        "    1. inner 1",
        "    10. inner 10",
        "10. outer 10",
        "",
    ]
    .join("\n");
    let (formatted, changed) = fmt_md(&tight_nested_ordered);
    assert!(changed);
    assert_eq!(formatted, expected_tight);
    assert!(!fmt_md(&formatted).1);

    // Separating the inner list with a blank line lets both levels pad safely.
    let separated_nested = [
        "1. outer 1",
        "",
        "   1. inner 1",
        "   10. inner 10",
        "10. outer 10",
        "",
    ]
    .join("\n");
    let expected_separated = [
        "01. outer 1",
        "",
        "    01. inner 1",
        "    10. inner 10",
        "10. outer 10",
        "",
    ]
    .join("\n");
    let (sep_out, sep_changed) = fmt_md(&separated_nested);
    assert!(sep_changed);
    assert_eq!(sep_out, expected_separated);
    assert!(!fmt_md(&sep_out).1);

    // Trimming redundant zeros on subsequent items keeps literal `1.` intact.
    let trim_later = "Steps:\n1. first\n02. second\n";
    assert_eq!(
        fmt_md(trim_later),
        ("Steps:\n1. first\n2. second\n".to_string(), true)
    );
}

#[test]
fn handles_tab_indented_continuations_and_post_marker_tabs_reversibly() {
    let tab_nested = "1. outer 1\n\n\t01. inner 1\n\t02. inner 2\n100. outer 100\n";
    let expected = "001. outer 1\n\n\t  1. inner 1\n\t  2. inner 2\n100. outer 100\n";

    let (formatted, changed) = fmt_md(tab_nested);
    assert!(changed);
    assert_eq!(formatted, expected);
    assert!(!fmt_md(&formatted).1);

    // Shrinking outer list back below 10 removes the added spaces after `\t`.
    let shrunk = expected.replace("100. outer 100", "002. outer 2");
    assert_eq!(
        fmt_md(&shrunk).0,
        "1. outer 1\n\n\t1. inner 1\n\t2. inner 2\n2. outer 2\n"
    );

    // `1.\t` -> `01.\t` lands on the same 4-column tab stop, so continuation stays at 4 spaces.
    let same_stop = "1.\tfirst\n    cont\n10.\ttenth\n";
    assert_eq!(fmt_md(same_stop).0, "01.\tfirst\n    cont\n10.\ttenth\n");

    // `1.\t` -> `001.\t` crosses column 4 to tab stop 8, shifting continuation by +4 spaces.
    let next_stop = "1.\tfirst\n    cont\n100.\thundredth\n";
    let expected_next = "001.\tfirst\n        cont\n100.\thundredth\n";
    let (next_out, next_changed) = fmt_md(next_stop);
    assert!(next_changed);
    assert_eq!(next_out, expected_next);
    assert!(!fmt_md(&next_out).1);
}

#[test]
fn adjusts_continuations_for_same_line_list_and_blockquote() {
    let bullet_bq = ["- > 1. nested", "  >    - sub", "  > 10. nested 10", ""].join("\n");
    let expected_bullet_bq =
        ["- > 01. nested", "  >     - sub", "  > 10. nested 10", ""].join("\n");
    let (out, changed) = fmt_md(&bullet_bq);
    assert!(changed);
    assert_eq!(out, expected_bullet_bq);
    assert!(!fmt_md(&out).1);

    let ordered_bq = [
        "1. > 1. nested",
        "   >    cont",
        "   > 10. nested 10",
        "10. outer 10",
        "",
    ]
    .join("\n");
    let expected_ordered_bq = [
        "01. > 01. nested",
        "    >     cont",
        "    > 10. nested 10",
        "10. outer 10",
        "",
    ]
    .join("\n");
    let (out2, changed2) = fmt_md(&ordered_bq);
    assert!(changed2);
    assert_eq!(out2, expected_ordered_bq);
    assert!(!fmt_md(&out2).1);

    let restored_input = expected_ordered_bq
        .replace("10. nested 10", "02. nested 2")
        .replace("10. outer 10", "02. outer 2");
    let expected_restored = ordered_bq
        .replace("10. nested 10", "2. nested 2")
        .replace("10. outer 10", "2. outer 2");
    assert_eq!(fmt_md(&restored_input).0, expected_restored);
}

#[test]
fn mdx_fallback_does_not_pair_stray_backtick_across_paragraphs_into_export() {
    let mdx = [
        "<!-- HTML comment triggers fallback masker -->",
        "",
        "A stray ` in prose.",
        "",
        "export const sample = `",
        "1. inside export",
        "10. inside export",
        "`",
        "",
        "1. real first",
        "10. real tenth",
        "",
    ]
    .join("\n");

    let expected = mdx.replace("1. real first", "01. real first");
    let (formatted, changed) = fmt_mdx(&mdx);
    assert!(changed);
    assert_eq!(formatted, expected);
    assert!(!fmt_mdx(&formatted).1);
}
