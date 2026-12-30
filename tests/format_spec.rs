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
fn handles_native_mdx_with_multibyte_utf8_and_skips_invalid_mdx() {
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

    // Invalid MDX (e.g. HTML comments disallowed in MDX 2) fails native parsing and is skipped
    // safely without modifying the file.
    let invalid_mdx = [
        "<!-- HTML 注释在 MDX 2 中非法 -->",
        "",
        "1. 第一项",
        "10. 第十项",
        "",
    ]
    .join("\n");

    assert_eq!(fmt_mdx(&invalid_mdx), (invalid_mdx, false));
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
fn handles_upstream_parser_crash_shapes_deep_nesting_and_mdx_budget_without_panicking() {
    for md in [
        "<![C&#;\n\n1. a\n10. b\n",
        "[](a (a \n))\n\n1. a\n10. b\n",
        "[x](/x \"> \n\")\n\n1. a\n10. b\n",
        "[][a \n]\n\n[a ]:\0\n\n1. a\n10. b\n",
        "=\n=\n=\na\n=\n\n1. a\n10. b\n",
    ] {
        let (out, changed) = fmt_md(md);
        assert!(changed, "standard .md input should format safely: {md:?}");
        assert!(out.contains("01. a\n10. b\n"));
        assert!(!fmt_md(&out).1);
    }

    // Deep nesting must not overflow the stack.
    let deep_bq = format!("{}1. a\n{}10. b\n", "> ".repeat(2_000), "> ".repeat(2_000));
    let (deep_out, deep_changed) = fmt_md(&deep_bq);
    assert!(deep_changed);
    assert!(deep_out.ends_with("> 01. a\n".to_owned().as_str()) || deep_out.contains("> 01. a\n"));
    assert!(!fmt_md(&deep_out).1);

    // Known malformed MDX inputs that trigger assertions in `markdown-rs` 1.0 must skip safely.
    for broken_mdx in [
        "<span>\\</span>\ntext\n---\n\n1. a\n10. b\n",
        "<b>[x</b>](/y)\n\n1. a\n10. b\n",
        "<a b='&amp' />.\n\n1. a\n10. b\n",
    ] {
        assert_eq!(fmt_mdx(broken_mdx), (broken_mdx.to_string(), false));
    }

    // Pathological O(n^2) MDX inputs trip the parse budget and skip cleanly without hanging.
    let brace_flood = format!("a {{\"{}\"}}\n\n1. a\n10. b\n", "}".repeat(3_000));
    assert_eq!(fmt_mdx(&brace_flood), (brace_flood, false));

    let esm_blank_flood = format!(
        "export const a = [\n{}]\n\n1. a\n10. b\n",
        "b,\n\n".repeat(2_000)
    );
    assert_eq!(fmt_mdx(&esm_blank_flood), (esm_blank_flood, false));
}

#[test]
fn structure_guard_declines_semantics_changing_edits_and_preserves_safe_siblings() {
    // Shrinking `02. child` -> `2. child` would capture the parent's 6-space paragraph.
    let capture = "1. one\n\n   01. a\n   02. child\n\n      Parent paragraph.\n";
    assert_eq!(fmt_md(capture), (capture.to_string(), false));

    // When combined with a safe outer list, bisection keeps the outer edit and skips only the
    // unsafe inner shrink.
    let nested_mixed = "1. one\n\n   01. a\n   02. child\n\n      Parent paragraph.\n\n10. ten\n";
    let expected_mixed =
        "01. one\n\n    01. a\n    02. child\n\n       Parent paragraph.\n\n10. ten\n";
    let (out, changed) = fmt_md(nested_mixed);
    assert!(changed);
    assert_eq!(out, expected_mixed);
    assert!(!fmt_md(&out).1);

    // Marker-adjacent space+tab crossing CommonMark's 5-column indented code threshold must not
    // turn prose into a code block (or vice versa), while sibling safe lists still format.
    let tab_to_code = "1. \tfirst\n10. second\n\n---\n\n1. safe 1\n10. safe 10\n";
    let expected_tab = "1. \tfirst\n10. second\n\n---\n\n01. safe 1\n10. safe 10\n";
    let (tab_out, tab_changed) = fmt_md(tab_to_code);
    assert!(tab_changed);
    assert_eq!(tab_out, expected_tab);
    assert!(!fmt_md(&tab_out).1);

    let code_to_prose = "01. \tfirst\n02. second\n";
    assert_eq!(fmt_md(code_to_prose), (code_to_prose.to_string(), false));

    // Shrinking `001.` -> `1.` must not pull an under-indented line back into a code fence, while
    // the separate `002. item 2` list below still normalizes safely to `2. item 2`.
    let fence_pull = "001. item 1\n     ```text\n    code line\n     ```\n002. item 2\n";
    let expected_fence_pull = "001. item 1\n     ```text\n    code line\n     ```\n2. item 2\n";
    let (fp_out, fp_changed) = fmt_md(fence_pull);
    assert!(fp_changed);
    assert_eq!(fp_out, expected_fence_pull);
    assert!(!fmt_md(&fp_out).1);
}

#[test]
fn handles_same_line_footnote_lists_and_blockquote_optional_space_reversibly() {
    let fn_list = "[^1]: 1. a\n       - nested bullet\n    10. b\n";
    let expected_fn = "[^1]: 01. a\n        - nested bullet\n    10. b\n";
    let (out, changed) = fmt_md(fn_list);
    assert!(changed);
    assert_eq!(out, expected_fn);
    assert!(!fmt_md(&out).1);

    // Shrinking back restores the original 7-space nested bullet indentation.
    let shrunk_fn = expected_fn.replace("10. b", "02. b");
    assert_eq!(
        fmt_md(&shrunk_fn).0,
        "[^1]: 1. a\n       - nested bullet\n    2. b\n"
    );

    // `>1.` has no optional space after `>`, whereas `>   lazy` consumes 1 optional space and
    // leaves only 2 spaces inside the blockquote (< 3), so lazy continuation stays untouched.
    let bq_lazy = ">1. item 1\n>   lazy line\n>10. item 10\n";
    let expected_bq_lazy = ">01. item 1\n>   lazy line\n>10. item 10\n";
    let (out_bq, changed_bq) = fmt_md(bq_lazy);
    assert!(changed_bq);
    assert_eq!(out_bq, expected_bq_lazy);
    assert!(!fmt_md(&out_bq).1);

    // Standalone CR line endings are preserved.
    let cr_only = "1. a\r10. b\r";
    assert_eq!(fmt_md(cr_only), ("01. a\r10. b\r".to_string(), true));
}

#[test]
fn handles_masking_and_mdx_lexer_edge_cases() {
    // 4-space indented code block containing ``` must not poison later ::: directive masking.
    let indented_fence = "    ```md\n\n:::note\n2. starts at two\n10. ends at ten\n:::\n";
    assert_eq!(
        fmt_md(indented_fence).0,
        indented_fence.replace("2. starts at two", "02. starts at two")
    );

    // Fence opened on a list-marker line must close normally without inverting fence state, and
    // `:::note` must separate lists before/inside/after the directive rather than merging them.
    let marker_fence = "1. ```md\n   hello\n   ```\n\n:::note\n2. starts at two\n10. ends at ten\n:::\n\n3. outside\n";
    assert_eq!(
        fmt_md(marker_fence).0,
        marker_fence.replace("2. starts at two", "02. starts at two")
    );

    // Closing fence with trailing tab still closes the fence in CommonMark / pulldown-cmark.
    let tab_close = "```\n1. in code\n10. in code\n```\t\n\n1. real 1\n10. real 10\n";
    assert_eq!(
        fmt_md(tab_close).0,
        tab_close.replace("1. real 1", "01. real 1")
    );

    // HTML comment closing on a `:::` line must not mask out `-->`.
    let comment_dir = "<!--\n::: -->\n1. real 1\n10. real 10\n";
    assert_eq!(
        fmt_md(comment_dir).0,
        comment_dir.replace("1. real 1", "01. real 1")
    );

    // Indented $$ math block inside an ordered list keeps math untouched and shifts with outer item,
    // while a top-level $$ math block separates lists before and after it.
    let list_math = "1. item 1\n   $$\n   1. math\n   10. math\n   $$\n10. item 10\n";
    let expected_math = "01. item 1\n    $$\n    1. math\n    10. math\n    $$\n10. item 10\n";
    let (math_out, math_changed) = fmt_md(list_math);
    assert!(math_changed);
    assert_eq!(math_out, expected_math);
    assert!(!fmt_md(&math_out).1);

    let sep_math = "1. before\n\n$$\nx = 1\n$$\n\n10. after\n";
    assert_eq!(fmt_md(sep_math), (sep_math.to_string(), false));

    // MDX regex literals, nested template expressions, CRLF string continuations, and `:::` inside
    // template literals must all parse cleanly and format the real list below.
    for mdx in [
        "export const re = /\"/;\n\n1. a\n10. b\n",
        "<div>{/}/.test('}')}</div>\n\n1. a\n10. b\n",
        "export const msg = `hello ${\"`\"} world`;\n\n1. a\n10. b\n",
        "export const s = \"hello \\\r\nworld\";\r\n\r\n1. a\r\n10. b\r\n",
        "export const x = `\n:::`;\n\n1. a\n10. b\n",
    ] {
        let (out, changed) = fmt_mdx(mdx);
        assert!(changed, "valid MDX should format cleanly: {mdx:?}");
        assert_eq!(out, mdx.replace("1. a", "01. a"));
        assert!(!fmt_mdx(&out).1);
    }
}
