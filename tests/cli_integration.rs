use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

use md_ol_pad::cli::{self, EXIT_ERROR, EXIT_OK, EXIT_UNFORMATTED};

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

fn run_cli(args: &[&str], cwd: &Path) -> (u8, String, String) {
    let os_args: Vec<OsString> = std::iter::once("md-ol-pad")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = cli::run(os_args, cwd, &mut stdout, &mut stderr);
    (
        code,
        String::from_utf8(stdout).expect("utf8 stdout"),
        String::from_utf8(stderr).expect("utf8 stderr"),
    )
}

#[test]
fn cli_exclude_globs_respect_segment_boundaries_and_reject_invalid_patterns() {
    let tmp = TempDir::new("excludes");
    let root = tmp.path();

    fs::create_dir_all(root.join("docs/sub")).unwrap();
    fs::create_dir_all(root.join(".agents/skills/modern-web-guidance")).unwrap();

    let unpadded = "1. a\n10. b\n";
    for rel in [
        "README.md",
        "foo.md",
        "barfoo.md",
        "docs/foo.md",
        "docs/barfoo.md",
        "docs/b1.md",
        "docs/z1.md",
        "docs/sub/foo.md",
        ".agents/skills/modern-web-guidance/SKILL.md",
    ] {
        fs::write(root.join(rel), unpadded).unwrap();
    }

    // `*.md` only excludes root-level files, not nested files.
    let (code, _, err) = run_cli(&["check", "--exclude", "*.md"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("README.md"));
    assert!(err.contains("docs/foo.md"));

    // `**/foo.md` excludes `foo.md` at any depth without matching `barfoo.md`.
    let (code, _, err) = run_cli(&["check", "--exclude", "**/foo.md"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("\nfoo.md:"));
    assert!(!err.starts_with("foo.md:"));
    assert!(!err.contains("docs/foo.md"));
    assert!(!err.contains("docs/sub/foo.md"));
    assert!(err.contains("barfoo.md"));
    assert!(err.contains("docs/barfoo.md"));

    // Character classes and directory subtrees work as expected, including dotfiles under `.agents/`.
    let (code, _, err) = run_cli(
        &[
            "check",
            "--exclude",
            "docs/[a-c]?.md",
            "--exclude",
            ".agents/skills/modern-web-guidance/**",
        ],
        root,
    );
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("docs/b1.md"));
    assert!(err.contains("docs/z1.md"));
    assert!(!err.contains("SKILL.md"));

    // Malformed glob exits with `EXIT_ERROR`.
    let (code, _, _) = run_cli(&["check", "--exclude", "[unclosed"], root);
    assert_eq!(code, EXIT_ERROR);
}

#[test]
fn cli_prints_help_and_version_and_rejects_invalid_commands_or_flags() {
    let tmp = TempDir::new("errors");

    let (code, out, err) = run_cli(&[], tmp.path());
    assert_eq!(code, EXIT_OK);
    assert!(out.contains("COMMANDS:"));
    assert!(err.is_empty());

    let (code, out, _) = run_cli(&["check", "--help"], tmp.path());
    assert_eq!(code, EXIT_OK);
    assert!(out.contains("md-ol-pad check"));

    let (code, out, _) = run_cli(&["format", "--help"], tmp.path());
    assert_eq!(code, EXIT_OK);
    assert!(out.contains("md-ol-pad format"));

    let (code, out, _) = run_cli(&["--version"], tmp.path());
    assert_eq!(code, EXIT_OK);
    assert!(out.starts_with("md-ol-pad "));

    for invalid in [
        &["fmt"][..],
        &["unknown"][..],
        &["--unknown"][..],
        &["--exclude", "vendor"][..],
        &["check", "--unknown"][..],
        &["check", "does-not-exist.md"][..],
    ] {
        let (code, _, _) = run_cli(invalid, tmp.path());
        assert_eq!(code, EXIT_ERROR, "expected error for args {invalid:?}");
    }
}

#[test]
fn cli_check_and_format_respect_default_ignores_excludes_and_mdx_detection() {
    let tmp = TempDir::new("plain-dir");
    let root = tmp.path();

    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join("dist")).unwrap();
    fs::create_dir_all(root.join("vendor")).unwrap();

    let doc = root.join("docs/guide.md");
    let mdx_doc = root.join("docs/post.mdx");
    let dist_doc = root.join("dist/generated.md");
    let vendor_doc = root.join("vendor/third-party.md");
    let unpadded = "1. a\n10. b\n";
    let mdx_input = "export const s = `\n1. skip\n10. skip\n`\n\n1. keep\n10. keep\n";

    fs::write(&doc, unpadded).unwrap();
    fs::write(&mdx_doc, mdx_input).unwrap();
    fs::write(&dist_doc, unpadded).unwrap();
    fs::write(&vendor_doc, unpadded).unwrap();

    // `check` skips default ignored `dist/` and explicit `--exclude vendor`.
    let (code, _, err) = run_cli(&["check", "--exclude", "vendor"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("docs/guide.md"));
    assert!(err.contains("docs/post.mdx"));
    assert!(!err.contains("dist/generated.md"));
    assert!(!err.contains("vendor/third-party.md"));

    // `format` rewrites matched files (auto-detecting `.mdx`) and exits 0.
    let (code, out, err) = run_cli(&["format", "--exclude", "vendor"], root);
    assert_eq!(code, EXIT_OK);
    assert!(out.contains("formatted 2 file(s)"));
    assert!(err.is_empty());
    assert_eq!(fs::read_to_string(&doc).unwrap(), "01. a\n10. b\n");
    assert_eq!(
        fs::read_to_string(&mdx_doc).unwrap(),
        mdx_input.replace("1. keep", "01. keep")
    );
    assert_eq!(fs::read_to_string(&dist_doc).unwrap(), unpadded);
    assert_eq!(fs::read_to_string(&vendor_doc).unwrap(), unpadded);

    // Subsequent `check` passes.
    let (code, _, _) = run_cli(&["check", "--exclude", "vendor"], root);
    assert_eq!(code, EXIT_OK);
}

#[test]
fn git_repo_respects_gitignore_excludes_and_explicit_paths() {
    let tmp = TempDir::new("git-repo");
    let root = tmp.path();

    let git_ok = Command::new("git")
        .args(["init", "-q"])
        .current_dir(root)
        .status()
        .is_ok_and(|s| s.success());
    assert!(git_ok, "git must be available for integration test");

    fs::create_dir_all(root.join("notes/ignored-sub")).unwrap();
    fs::create_dir_all(root.join("docs/sub")).unwrap();
    fs::write(root.join(".gitignore"), "ignored.md\nnotes/ignored-sub/\n").unwrap();

    let tracked = root.join("tracked.md");
    let cjk = root.join("中文笔记.md");
    let untracked = root.join("untracked.md");
    let nested_doc = root.join("docs/sub/guide.md");
    let ignored_root = root.join("ignored.md");
    let ignored_nested = root.join("notes/ignored-sub/sub.md");
    let unpadded = "1. a\n10. b\n";

    fs::write(&tracked, unpadded).unwrap();
    fs::write(&cjk, unpadded).unwrap();
    fs::write(&untracked, unpadded).unwrap();
    fs::write(&nested_doc, unpadded).unwrap();
    fs::write(&ignored_root, unpadded).unwrap();
    fs::write(&ignored_nested, unpadded).unwrap();

    let (code, _, err) = run_cli(&["check"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("tracked.md"));
    assert!(err.contains("中文笔记.md"));
    assert!(err.contains("untracked.md"));
    assert!(err.contains("docs/sub/guide.md"));
    assert!(!err.contains("ignored.md"));
    assert!(!err.contains("sub.md"));

    // Backslash directory excludes (Windows-style) also filter relative paths.
    let (code, _, err) = run_cli(&["check", "--exclude", r"docs\sub"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("docs/sub/guide.md"));

    let (code, _, err) = run_cli(&["check", "--exclude", r".\docs\sub\"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(!err.contains("docs/sub/guide.md"));

    // Duplicate lexical forms of the same path are deduplicated, including `..` traversal.
    let (code, _, err) = run_cli(
        &["check", "tracked.md", "./tracked.md", "docs/../tracked.md"],
        root,
    );
    assert_eq!(code, EXIT_UNFORMATTED);
    assert_eq!(err.matches("tracked.md").count(), 1);

    // `..` segments cannot bypass `--exclude`.
    let (code, _, _) = run_cli(
        &["check", "--exclude", "tracked.md", "docs/../tracked.md"],
        root,
    );
    assert_eq!(code, EXIT_OK);

    // Explicit file argument bypasses `.gitignore` (matches pre-commit/prek convention).
    let (code, _, err) = run_cli(&["check", "ignored.md"], root);
    assert_eq!(code, EXIT_UNFORMATTED);
    assert!(err.contains("ignored.md"));

    // Explicit `--exclude` still filters even explicit file arguments.
    let (code, _, _) = run_cli(&["check", "--exclude", "ignored.md", "ignored.md"], root);
    assert_eq!(code, EXIT_OK);
}

#[test]
fn cli_format_preflights_batch_atomically_and_formats_parallel_batches_deterministically() {
    let tmp = TempDir::new("batch-preflight");
    let root = tmp.path();

    let good = root.join("01-good.md");
    let bad_utf8 = root.join("02-bad.md");
    let unpadded = "1. a\n10. b\n";
    fs::write(&good, unpadded).unwrap();
    fs::write(&bad_utf8, [0xFFu8, 0xFE, 0xFD]).unwrap();

    // A read error in the batch aborts before any earlier file is rewritten.
    let (code, _, err) = run_cli(&["format"], root);
    assert_eq!(code, EXIT_ERROR);
    assert!(err.contains("02-bad.md"));
    assert_eq!(fs::read_to_string(&good).unwrap(), unpadded);
    fs::remove_file(&bad_utf8).unwrap();

    // A read-only target aborts before any writable sibling is modified and leaves no temp files.
    let readonly = root.join("02-readonly.md");
    fs::write(&readonly, unpadded).unwrap();
    let mut perms = fs::metadata(&readonly).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&readonly, perms).unwrap();

    let (code, _, err) = run_cli(&["format"], root);
    assert_eq!(code, EXIT_ERROR);
    assert!(err.contains("02-readonly.md"));
    assert_eq!(fs::read_to_string(&good).unwrap(), unpadded);
    assert_eq!(fs::read_to_string(&readonly).unwrap(), unpadded);
    assert_eq!(fs::read_dir(root).unwrap().count(), 2);

    // Restore write bit and test multi-file parallel batch (>= 4 files).
    let mut writable = fs::metadata(&readonly).unwrap().permissions();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        writable.set_mode(0o644);
    }
    #[cfg(not(unix))]
    {
        #[allow(clippy::permissions_set_readonly_false)]
        writable.set_readonly(false);
    }
    fs::set_permissions(&readonly, writable).unwrap();

    for i in 3..=8 {
        fs::write(root.join(format!("{i:02}-doc.md")), unpadded).unwrap();
    }

    let (code, out, err) = run_cli(&["format"], root);
    assert_eq!(code, EXIT_OK);
    assert!(err.is_empty());
    assert!(out.contains("formatted 8 file(s)"));
    assert_eq!(fs::read_dir(root).unwrap().count(), 8);
    for i in 3..=8 {
        assert_eq!(
            fs::read_to_string(root.join(format!("{i:02}-doc.md"))).unwrap(),
            "01. a\n10. b\n"
        );
    }
}

#[test]
fn compiled_binary_smoke_check() {
    let tmp = TempDir::new("smoke");
    let doc = tmp.path().join("demo.md");
    fs::write(&doc, "1. first\n10. tenth\n").unwrap();

    let bin = env!("CARGO_BIN_EXE_md-ol-pad");
    let check_before = Command::new(bin)
        .args(["check"])
        .arg(&doc)
        .output()
        .expect("run compiled md-ol-pad check");
    assert_eq!(
        check_before.status.code(),
        Some(i32::from(EXIT_UNFORMATTED))
    );

    let format_out = Command::new(bin)
        .args(["format"])
        .arg(&doc)
        .output()
        .expect("run compiled md-ol-pad format");
    assert!(format_out.status.success());
    assert_eq!(fs::read_to_string(&doc).unwrap(), "01. first\n10. tenth\n");

    let check_after = Command::new(bin)
        .args(["check"])
        .arg(&doc)
        .output()
        .expect("run compiled md-ol-pad check after format");
    assert!(check_after.status.success());
}

#[test]
fn readme_documents_every_cli_long_flag_from_help_output() {
    let tmp = TempDir::new("readme-sync");
    let mut help_flags = BTreeSet::new();
    for args in [
        &["--help"][..],
        &["check", "--help"][..],
        &["format", "--help"][..],
    ] {
        let (code, help, _) = run_cli(args, tmp.path());
        assert_eq!(code, EXIT_OK);
        help_flags.extend(
            help.split(|c: char| c.is_whitespace() || matches!(c, ',' | '`' | '|' | '[' | ']'))
                .filter(|tok| tok.starts_with("--") && tok.len() > 2)
                .map(str::to_string),
        );
    }
    assert!(!help_flags.is_empty());

    let readme = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("README.md"))
        .expect("read README.md");
    let cli_section = readme
        .split("## CLI 用法")
        .nth(1)
        .expect("README.md must contain `## CLI 用法` section");
    let readme_flags: BTreeSet<String> = cli_section
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '`' | '|' | '[' | ']' | '<' | '>'))
        .filter(|tok| tok.starts_with("--") && tok.len() > 2)
        .map(str::to_string)
        .collect();

    assert_eq!(
        help_flags, readme_flags,
        "CLI flags in `src/cli/args.rs` help text and `README.md` drifted"
    );
    assert!(cli_section.contains("`check`"));
    assert!(cli_section.contains("`format`"));
}
