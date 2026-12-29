use std::{
    ffi::OsString,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

use md_ol_pad::{
    cli::{self, EXIT_ERROR, EXIT_OK, EXIT_UNFORMATTED},
    files::glob_match,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "md-ol-pad-test-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_cli(args: &[&str], cwd: &Path, stdin: &str) -> (u8, String, String) {
    let os_args: Vec<OsString> = std::iter::once("md-ol-pad")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = cli::run(os_args, cwd, Cursor::new(stdin), &mut stdout, &mut stderr);
    (
        code,
        String::from_utf8(stdout).expect("utf8 stdout"),
        String::from_utf8(stderr).expect("utf8 stderr"),
    )
}

#[test]
fn glob_matcher_covers_segments_wildcards_and_bounded_backtracking() {
    assert!(glob_match("*.md", "README.md"));
    assert!(!glob_match("*.md", "docs/README.md"));
    assert!(glob_match("**/*.md", "README.md"));
    assert!(glob_match("**/*.md", "a/b/c.md"));
    assert!(glob_match("**/foo.md", "foo.md"));
    assert!(glob_match("**/foo.md", "a/b/foo.md"));
    assert!(!glob_match("**/foo.md", "barfoo.md"));
    assert!(!glob_match("**/foo.md", "a/barfoo.md"));
    assert!(glob_match("docs/**/foo.md", "docs/foo.md"));
    assert!(!glob_match("docs/**/foo.md", "docs/barfoo.md"));
    assert!(glob_match(
        ".agents/skills/modern-web-guidance/**",
        ".agents/skills/modern-web-guidance/SKILL.md"
    ));
    assert!(glob_match("docs/[a-c]?.md", "docs/b1.md"));
    assert!(!glob_match("docs/[!a-c]?.md", "docs/b1.md"));
    assert!(glob_match("docs/[!a-c]?.md", "docs/z1.md"));

    // Adversarial nested globstars must finish immediately without exponential blowup.
    let adversarial_pat = "**/**/**/**/**/**/**/x.md";
    let adversarial_txt = "a/b/c/d/e/f/g/h/i/j/k/l/m/n/o/p/q/r/s/t/y.md";
    assert!(!glob_match(adversarial_pat, adversarial_txt));
}

#[test]
fn cli_supports_stdin_modes_and_mdx_detection() {
    let tmp = TempDir::new("stdin");

    let (code, out, err) = run_cli(&["--stdin"], tmp.path(), "1. a\n10. b\n");
    assert_eq!(code, EXIT_OK);
    assert_eq!(out, "01. a\n10. b\n");
    assert!(err.is_empty());

    let (code, out, _) = run_cli(&["--stdin", "--check"], tmp.path(), "1. a\n10. b\n");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(out.is_empty());

    let (code, out, _) = run_cli(&["--stdin", "--check"], tmp.path(), "01. a\n10. b\n");
    assert_eq!(code, EXIT_OK);
    assert!(out.is_empty());

    let (code, out, _) = run_cli(
        &["--stdin", "--fail-on-change"],
        tmp.path(),
        "1. a\n10. b\n",
    );
    assert_eq!(code, EXIT_UNFORMATTED);
    assert_eq!(out, "01. a\n10. b\n");

    let mdx_input = "export const s = `\n1. skip\n10. skip\n`\n\n1. keep\n10. keep\n";
    let expected = mdx_input.replace("1. keep", "01. keep");
    let (code, out, _) = run_cli(
        &["--stdin", "--stdin-filename", "post.mdx"],
        tmp.path(),
        mdx_input,
    );
    assert_eq!(code, EXIT_OK);
    assert_eq!(out, expected);
}

#[test]
fn cli_rejects_invalid_option_combinations_and_missing_paths() {
    let tmp = TempDir::new("errors");

    let (code, _, _) = run_cli(&["--check", "--fail-on-change"], tmp.path(), "");
    assert_eq!(code, EXIT_ERROR);

    let (code, _, _) = run_cli(&["--stdin", "file.md"], tmp.path(), "");
    assert_eq!(code, EXIT_ERROR);

    let (code, _, _) = run_cli(&["--stdin-filename", "a.mdx"], tmp.path(), "");
    assert_eq!(code, EXIT_ERROR);

    let (code, _, _) = run_cli(&["--unknown-flag"], tmp.path(), "");
    assert_eq!(code, EXIT_ERROR);

    let (code, _, _) = run_cli(&["does-not-exist.md"], tmp.path(), "");
    assert_eq!(code, EXIT_ERROR);
}

#[test]
fn cli_modes_default_ignores_and_excludes_in_plain_directory() {
    let tmp = TempDir::new("plain-dir");
    let root = tmp.path();

    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::create_dir_all(root.join("vendor")).unwrap();

    let doc = root.join("docs/guide.md");
    let dist_doc = root.join("dist/generated.md");
    let vendor_doc = root.join("vendor/third-party.md");
    let unpadded = "1. a\n10. b\n";

    fs::write(&doc, unpadded).unwrap();
    fs::write(&dist_doc, unpadded).unwrap();
    fs::write(&vendor_doc, unpadded).unwrap();

    // Check mode skips default ignored `dist/` and explicit `--exclude vendor`.
    let (code, _, err) = run_cli(&["--check", "--exclude", "vendor"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("docs/guide.md"));
    assert!(!err.contains("dist/generated.md"));
    assert!(!err.contains("vendor/third-party.md"));

    // Fail-on-change rewrites matched files and exits with 1.
    let (code, _, _) = run_cli(&["--fail-on-change", "--exclude", "vendor"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert_eq!(fs::read_to_string(&doc).unwrap(), "01. a\n10. b\n");
    assert_eq!(fs::read_to_string(&dist_doc).unwrap(), unpadded);
    assert_eq!(fs::read_to_string(&vendor_doc).unwrap(), unpadded);

    // Subsequent check passes.
    let (code, _, _) = run_cli(&["--check", "--exclude", "vendor"], root, "");
    assert_eq!(code, EXIT_OK);

    // `--no-ignore` includes `dist/`.
    let (code, _, err) = run_cli(&["--check", "--no-ignore", "--exclude", "vendor"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("dist/generated.md"));
}

#[test]
fn git_repo_respects_gitignore_handles_deleted_tracked_files_and_explicit_paths() {
    let tmp = TempDir::new("git-repo");
    let root = tmp.path();

    let git_ok = Command::new("git")
        .args(["init", "-q"])
        .current_dir(root)
        .status()
        .is_ok_and(|s| s.success());
    assert!(git_ok, "git must be available for integration test");

    let cfg_ok = Command::new("git")
        .args(["config", "core.autocrlf", "false"])
        .current_dir(root)
        .status()
        .is_ok_and(|s| s.success());
    assert!(cfg_ok);

    fs::create_dir_all(root.join("notes/ignored-sub")).unwrap();
    fs::create_dir_all(root.join("docs/sub")).unwrap();
    fs::write(root.join(".gitignore"), "ignored.md\nnotes/ignored-sub/\n").unwrap();

    let tracked = root.join("tracked.md");
    let cjk = root.join("中文笔记.md");
    let untracked = root.join("untracked.md");
    let nested_doc = root.join("docs/sub/guide.md");
    let ignored_root = root.join("ignored.md");
    let ignored_nested = root.join("notes/ignored-sub/sub.md");
    let deleted_later = root.join("deleted.md");
    let unpadded = "1. a\n10. b\n";

    fs::write(&tracked, unpadded).unwrap();
    fs::write(&cjk, unpadded).unwrap();
    fs::write(&untracked, unpadded).unwrap();
    fs::write(&nested_doc, unpadded).unwrap();
    fs::write(&ignored_root, unpadded).unwrap();
    fs::write(&ignored_nested, unpadded).unwrap();
    fs::write(&deleted_later, unpadded).unwrap();

    let status = Command::new("git")
        .args([
            "add",
            "tracked.md",
            "中文笔记.md",
            "docs/sub/guide.md",
            "deleted.md",
            ".gitignore",
        ])
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success());

    // Delete a tracked file without staging deletion to verify `git ls-files --cached` doesn't error.
    fs::remove_file(&deleted_later).unwrap();

    let (code, _, err) = run_cli(&["--check"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("tracked.md"));
    assert!(err.contains("中文笔记.md"));
    assert!(err.contains("untracked.md"));
    assert!(err.contains("docs/sub/guide.md"));
    assert!(!err.contains("ignored.md"));
    assert!(!err.contains("sub.md"));

    // Backslash directory excludes (Windows-style) also filter Git-listed POSIX paths.
    let (code, _, err) = run_cli(&["--check", "--exclude", r"docs\sub"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("docs/sub/guide.md"));

    let (code, _, err) = run_cli(&["--check", "--exclude", r".\docs\sub\"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("docs/sub/guide.md"));

    // Duplicate lexical forms of the same path are deduplicated.
    let (code, _, err) = run_cli(&["--check", "tracked.md", "./tracked.md"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert_eq!(err.matches("tracked.md").count(), 1);

    // Explicit file argument bypasses `.gitignore` (matches pre-commit/prek convention).
    let (code, _, err) = run_cli(&["--check", "ignored.md"], root, "");
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("ignored.md"));

    // Explicit `--exclude` still filters even explicit file arguments.
    let (code, _, _) = run_cli(
        &["--check", "--exclude", "ignored.md", "ignored.md"],
        root,
        "",
    );
    assert_eq!(code, EXIT_OK);
}

#[test]
fn compiled_binary_smoke_check() {
    let bin = env!("CARGO_BIN_EXE_md-ol-pad");
    let output = Command::new(bin)
        .args(["--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .take()
                .unwrap()
                .write_all(b"1. first\n10. tenth\n")?;
            child.wait_with_output()
        })
        .expect("run compiled md-ol-pad binary");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "01. first\n10. tenth\n"
    );
}

#[test]
fn readme_documents_every_cli_long_flag_from_help_output() {
    let tmp = TempDir::new("readme-sync");
    let (code, help, _) = run_cli(&["--help"], tmp.path(), "");
    assert_eq!(code, EXIT_OK);

    let help_flags: std::collections::BTreeSet<String> = help
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '`' | '|' | '[' | ']'))
        .filter(|tok| tok.starts_with("--") && tok.len() > 2)
        .map(str::to_string)
        .collect();
    assert!(!help_flags.is_empty());

    let readme = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"))
        .expect("read README.md");
    let cli_section = readme
        .split("## CLI 用法")
        .nth(1)
        .expect("README.md must contain `## CLI 用法` section");
    let readme_flags: std::collections::BTreeSet<String> = cli_section
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '`' | '|' | '[' | ']' | '<' | '>'))
        .filter(|tok| tok.starts_with("--") && tok.len() > 2)
        .map(str::to_string)
        .collect();

    assert_eq!(
        help_flags, readme_flags,
        "CLI flags in `src/cli.rs` HELP_TEXT and `README.md` drifted"
    );
}

#[cfg(windows)]
#[test]
fn normalize_display_path_avoids_double_slash_after_drive_prefix() {
    assert_eq!(
        md_ol_pad::files::normalize_display_path(
            Path::new(r"C:\repo"),
            Path::new(r"C:\other\guide.md")
        ),
        "C:/other/guide.md"
    );
}
