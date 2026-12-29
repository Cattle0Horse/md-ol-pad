use std::{
    collections::BTreeSet,
    fs, io,
    path::{Component, Path, PathBuf},
    process::Command,
};

use crate::{FormatOptions, format_ordered_lists};

const DEFAULT_IGNORED_DIRS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    ".worktree",
    ".astro",
    ".astro-cache",
    ".cache",
    ".rumdl_cache",
    ".venv",
    "__pycache__",
    "build",
    "coverage",
    "dist",
    "node_modules",
    "target",
    "temp",
    "tmp",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    Write,
    Check,
    FailOnChange,
}

#[derive(Debug, Clone)]
pub struct FileRunOptions {
    pub mode: WriteMode,
    pub force_mdx: bool,
    pub no_ignore: bool,
    pub excludes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRunSummary {
    pub checked_count: usize,
    pub changed_files: Vec<PathBuf>,
}

impl FileRunSummary {
    #[must_use]
    pub fn has_changes(&self) -> bool {
        !self.changed_files.is_empty()
    }
}

/// Returns `true` when `path` ends with `.md` or `.mdx` (ASCII case-insensitive).
#[must_use]
pub fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("mdx"))
}

/// Returns `true` when `path` ends with `.mdx` (ASCII case-insensitive).
#[must_use]
pub fn is_mdx_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mdx"))
}

/// Normalizes a path into slash-separated relative form for glob matching and diagnostics.
#[must_use]
pub fn normalize_display_path(cwd: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(cwd).unwrap_or(path);
    let mut parts = Vec::new();
    let mut has_prefix = false;
    for comp in rel.components() {
        match comp {
            Component::CurDir => {}
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
            Component::ParentDir => parts.push("..".to_string()),
            Component::RootDir => {
                if !has_prefix {
                    parts.push(String::new());
                }
            }
            Component::Prefix(prefix) => {
                has_prefix = true;
                parts.push(prefix.as_os_str().to_string_lossy().into_owned());
            }
        }
    }
    parts.join("/")
}

/// Matches a POSIX-style path against a glob pattern supporting `*`, `?`, `**`, and `[abc]`/`[!abc]`.
///
/// Uses bounded dynamic programming over pattern and text positions so adversarial patterns like
/// `**/**/**` execute in polynomial time without backtracking blowup.
#[must_use]
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.replace('\\', "/").chars().collect();
    let txt: Vec<char> = text.replace('\\', "/").chars().collect();
    let p_len = pat.len();
    let t_len = txt.len();

    let mut memo = vec![vec![None; t_len + 1]; p_len + 1];
    glob_match_dp(&pat, &txt, 0, 0, &mut memo)
}

fn glob_match_dp(
    pat: &[char],
    txt: &[char],
    pi: usize,
    ti: usize,
    memo: &mut [Vec<Option<bool>>],
) -> bool {
    if let Some(cached) = memo[pi][ti] {
        return cached;
    }

    let matched = if pi == pat.len() {
        ti == txt.len()
    } else if pat[pi] == '*' {
        if pi + 1 < pat.len() && pat[pi + 1] == '*' {
            let mut next_pi = pi + 2;
            while next_pi < pat.len() && pat[next_pi] == '*' {
                next_pi += 1;
            }
            // Allow `**/` to match zero directory segments (e.g. `**/foo.md` matches `foo.md`)
            // only at path start or immediately after `/`, never mid-segment.
            let skip_slash = next_pi < pat.len() && pat[next_pi] == '/';
            let can_skip_slash = skip_slash && (ti == 0 || txt[ti - 1] == '/');
            let zero_match = (can_skip_slash && glob_match_dp(pat, txt, next_pi + 1, ti, memo))
                || glob_match_dp(pat, txt, next_pi, ti, memo);
            zero_match || (ti < txt.len() && glob_match_dp(pat, txt, pi, ti + 1, memo))
        } else {
            // Single `*` matches anything except `/`.
            glob_match_dp(pat, txt, pi + 1, ti, memo)
                || (ti < txt.len() && txt[ti] != '/' && glob_match_dp(pat, txt, pi, ti + 1, memo))
        }
    } else if pat[pi] == '?' {
        ti < txt.len() && txt[ti] != '/' && glob_match_dp(pat, txt, pi + 1, ti + 1, memo)
    } else if pat[pi] == '[' {
        if let Some((class_end, class_matched)) = match_char_class(pat, pi, txt.get(ti).copied()) {
            ti < txt.len()
                && txt[ti] != '/'
                && class_matched
                && glob_match_dp(pat, txt, class_end + 1, ti + 1, memo)
        } else {
            ti < txt.len() && txt[ti] == '[' && glob_match_dp(pat, txt, pi + 1, ti + 1, memo)
        }
    } else {
        ti < txt.len() && pat[pi] == txt[ti] && glob_match_dp(pat, txt, pi + 1, ti + 1, memo)
    };

    memo[pi][ti] = Some(matched);
    matched
}

fn match_char_class(
    pat: &[char],
    open_idx: usize,
    candidate: Option<char>,
) -> Option<(usize, bool)> {
    let mut i = open_idx + 1;
    if i >= pat.len() {
        return None;
    }
    let negated = pat[i] == '!' || pat[i] == '^';
    if negated {
        i += 1;
    }

    let mut found = false;
    let mut first = true;
    while i < pat.len() {
        if pat[i] == ']' && !first {
            let matched = candidate.is_some() && if negated { !found } else { found };
            return Some((i, matched));
        }
        first = false;
        if i + 2 < pat.len() && pat[i + 1] == '-' && pat[i + 2] != ']' {
            let start = pat[i];
            let end = pat[i + 2];
            if let Some(ch) = candidate
                && ch >= start
                && ch <= end
            {
                found = true;
            }
            i += 3;
        } else {
            if candidate == Some(pat[i]) {
                found = true;
            }
            i += 1;
        }
    }

    None
}

fn is_excluded(rel_posix: &str, excludes: &[String]) -> bool {
    excludes.iter().any(|pattern| {
        let normalized = pattern.replace('\\', "/");
        let trimmed = normalized.trim_start_matches("./").trim_end_matches('/');
        if trimmed.is_empty() {
            return false;
        }
        if glob_match(trimmed, rel_posix) {
            return true;
        }
        // Directory prefix convenience: `--exclude vendor` excludes `vendor/a.md`.
        if !trimmed.contains(['*', '?', '[']) {
            return rel_posix == trimmed || rel_posix.starts_with(&format!("{trimmed}/"));
        }
        false
    })
}

/// Collects target Markdown/MDX files according to explicit paths, Git ignore rules, and excludes.
pub fn collect_targets(
    cwd: &Path,
    raw_paths: &[PathBuf],
    excludes: &[String],
    no_ignore: bool,
) -> io::Result<Vec<PathBuf>> {
    let mut collected = BTreeSet::new();

    if raw_paths.is_empty() {
        collect_directory(cwd, cwd, excludes, no_ignore, &mut collected)?;
        return Ok(collected.into_iter().collect());
    }

    for raw in raw_paths {
        let full = clean_lexical_path(if raw.is_absolute() {
            raw.clone()
        } else {
            cwd.join(raw)
        });
        let meta = fs::metadata(&full).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("failed to read path `{}`: {err}", raw.display()),
            )
        })?;
        if meta.is_dir() {
            collect_directory(cwd, &full, excludes, no_ignore, &mut collected)?;
        } else if meta.is_file() && is_markdown_path(&full) {
            let rel = normalize_display_path(cwd, &full);
            if !is_excluded(&rel, excludes) {
                collected.insert(full);
            }
        }
    }

    Ok(collected.into_iter().collect())
}

fn clean_lexical_path(path: PathBuf) -> PathBuf {
    let mut cleaned = PathBuf::new();
    for comp in path.components() {
        if comp != Component::CurDir {
            cleaned.push(comp.as_os_str());
        }
    }
    if cleaned.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        cleaned
    }
}

fn collect_directory(
    cwd: &Path,
    dir: &Path,
    excludes: &[String],
    no_ignore: bool,
    out: &mut BTreeSet<PathBuf>,
) -> io::Result<()> {
    if !no_ignore && let Some(git_files) = try_git_ls_files(dir) {
        for rel_in_dir in git_files {
            let full = clean_lexical_path(dir.join(rel_in_dir));
            if !is_markdown_path(&full) || !full.is_file() {
                continue;
            }
            let rel_posix = normalize_display_path(cwd, &full);
            if !is_excluded(&rel_posix, excludes) {
                out.insert(full);
            }
        }
        return Ok(());
    }

    walk_fs(cwd, dir, excludes, no_ignore, out)
}

/// Uses `git ls-files` inside Git repositories so nested `.gitignore` and global ignore rules
/// are respected without pulling in `ignore`/`regex-automata`.
fn try_git_ls_files(dir: &Path) -> Option<Vec<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "ls-files",
            "--cached",
            "--others",
            "--exclude-standard",
            "-z",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let mut files = Vec::new();
    for chunk in output.stdout.split(|b| *b == 0) {
        if chunk.is_empty() {
            continue;
        }
        let Ok(rel_str) = std::str::from_utf8(chunk) else {
            continue;
        };
        files.push(PathBuf::from(rel_str));
    }
    Some(files)
}

fn walk_fs(
    cwd: &Path,
    dir: &Path,
    excludes: &[String],
    no_ignore: bool,
    out: &mut BTreeSet<PathBuf>,
) -> io::Result<()> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?);
    }
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();

        if file_type.is_dir() {
            if name_str == ".git" {
                continue;
            }
            if !no_ignore && DEFAULT_IGNORED_DIRS.contains(&name_str.as_ref()) {
                continue;
            }
            let rel_posix = normalize_display_path(cwd, &path);
            if is_excluded(&rel_posix, excludes) {
                continue;
            }
            walk_fs(cwd, &path, excludes, no_ignore, out)?;
        } else if file_type.is_file() && is_markdown_path(&path) {
            let rel_posix = normalize_display_path(cwd, &path);
            if !is_excluded(&rel_posix, excludes) {
                out.insert(path);
            }
        }
    }

    Ok(())
}

/// Formats or checks all matched files under `cwd`.
pub fn process_files(
    cwd: &Path,
    raw_paths: &[PathBuf],
    options: &FileRunOptions,
) -> io::Result<FileRunSummary> {
    let targets = collect_targets(cwd, raw_paths, &options.excludes, options.no_ignore)?;
    let mut changed_files = Vec::new();

    for path in &targets {
        let raw = fs::read_to_string(path).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!(
                    "failed to read `{}`: {err}",
                    normalize_display_path(cwd, path)
                ),
            )
        })?;
        let mdx = options.force_mdx || is_mdx_path(path);
        let result = format_ordered_lists(&raw, FormatOptions { mdx });
        if !result.changed {
            continue;
        }

        changed_files.push(path.clone());
        if options.mode != WriteMode::Check {
            fs::write(path, result.content).map_err(|err| {
                io::Error::new(
                    err.kind(),
                    format!(
                        "failed to write `{}`: {err}",
                        normalize_display_path(cwd, path)
                    ),
                )
            })?;
        }
    }

    Ok(FileRunSummary {
        checked_count: targets.len(),
        changed_files,
    })
}
