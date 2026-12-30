//! Target Markdown/MDX path discovery powered by `ignore` (`.gitignore` + glob overrides).

use std::{
    borrow::Cow,
    collections::BTreeSet,
    fs, io,
    path::{Component, Path, PathBuf},
};

use ignore::{
    WalkBuilder,
    overrides::{Override, OverrideBuilder},
};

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

/// Returns `true` when `path` ends with `.md` or `.mdx` (ASCII case-insensitive).
fn is_markdown_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("mdx"))
}

/// Returns `true` when `path` ends with `.mdx` (ASCII case-insensitive).
pub(super) fn is_mdx_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mdx"))
}

/// Strips `cwd` from `path`, tolerating ASCII drive-letter casing differences on Windows.
fn strip_cwd_prefix<'a>(cwd: &Path, path: &'a Path) -> Cow<'a, Path> {
    if let Ok(rel) = path.strip_prefix(cwd) {
        return Cow::Borrowed(rel);
    }

    #[cfg(windows)]
    {
        let mut cwd_comps = cwd.components();
        let mut path_comps = path.components();
        loop {
            match (cwd_comps.next(), path_comps.clone().next()) {
                (Some(Component::Prefix(a)), Some(Component::Prefix(b)))
                    if a.as_os_str()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy()) =>
                {
                    path_comps.next();
                }
                (Some(a), Some(b)) if a == b => {
                    path_comps.next();
                }
                (None, _) => {
                    return Cow::Owned(path_comps.as_path().to_path_buf());
                }
                _ => break,
            }
        }
    }

    Cow::Borrowed(path)
}

/// Normalizes a path into slash-separated relative form for diagnostics.
pub(crate) fn normalize_display_path(cwd: &Path, path: &Path) -> String {
    let rel = strip_cwd_prefix(cwd, path);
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

/// Collects target Markdown/MDX files according to explicit paths, Git ignore rules, and excludes.
pub(super) fn collect_targets(
    cwd: &Path,
    raw_paths: &[PathBuf],
    excludes: &[String],
) -> io::Result<Vec<PathBuf>> {
    let clean_cwd = clean_lexical_path(cwd.to_path_buf());
    let overrides = build_exclude_overrides(&clean_cwd, excludes)?;
    let mut collected = BTreeSet::new();

    if raw_paths.is_empty() {
        collect_directory(&clean_cwd, &clean_cwd, &overrides, &mut collected)?;
        return Ok(collected.into_iter().collect());
    }

    for raw in raw_paths {
        let full = clean_lexical_path(if raw.is_absolute() {
            raw.clone()
        } else {
            clean_cwd.join(raw)
        });
        let meta = fs::metadata(&full).map_err(|err| {
            io::Error::new(
                err.kind(),
                format!("failed to read path `{}`: {err}", raw.display()),
            )
        })?;
        if meta.is_dir() {
            collect_directory(&clean_cwd, &full, &overrides, &mut collected)?;
        } else if meta.is_file()
            && is_markdown_path(&full)
            && !is_excluded(&clean_cwd, &full, false, &overrides)
        {
            collected.insert(full);
        }
    }

    Ok(collected.into_iter().collect())
}

fn build_exclude_overrides(cwd: &Path, excludes: &[String]) -> io::Result<Override> {
    let mut builder = OverrideBuilder::new(cwd);
    for pattern in excludes {
        let normalized = pattern.replace('\\', "/");
        let trimmed = normalized.trim_start_matches("./").trim_end_matches('/');
        if trimmed.is_empty() {
            continue;
        }
        // Anchor patterns to `cwd` (`!/...`) so `*.md` matches only root-level files while
        // `**/*.md` matches across nested directories, matching standard relative-path globs.
        let anchored = trimmed.trim_start_matches('/');
        let rule = format!("!/{anchored}");
        builder.add(&rule).map_err(|err| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid --exclude pattern `{pattern}`: {err}"),
            )
        })?;
        // Directory prefix convenience: `--exclude vendor` also excludes `vendor/a.md`.
        if !anchored.contains(['*', '?', '[', '{']) {
            let dir_rule = format!("!/{anchored}/**");
            builder.add(&dir_rule).map_err(|err| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid --exclude pattern `{pattern}`: {err}"),
                )
            })?;
        } else if let Some(dir_prefix) = anchored.strip_suffix("/**")
            && !dir_prefix.is_empty()
        {
            // Prune the excluded directory itself during tree walk instead of descending into it.
            let dir_only_rule = format!("!/{dir_prefix}/");
            builder.add(&dir_only_rule).map_err(|err| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid --exclude pattern `{pattern}`: {err}"),
                )
            })?;
        }
    }
    builder.build().map_err(|err| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid --exclude patterns: {err}"),
        )
    })
}

fn is_excluded(cwd: &Path, path: &Path, is_dir: bool, overrides: &Override) -> bool {
    let rel = strip_cwd_prefix(cwd, path);
    overrides.matched(rel.as_ref(), is_dir).is_ignore()
}

fn is_in_git_repo(dir: &Path) -> bool {
    dir.ancestors()
        .any(|ancestor| ancestor.join(".git").exists())
}

fn collect_directory(
    cwd: &Path,
    dir: &Path,
    overrides: &Override,
    out: &mut BTreeSet<PathBuf>,
) -> io::Result<()> {
    let in_git = is_in_git_repo(dir);
    let filter_cwd = cwd.to_path_buf();
    let filter_overrides = overrides.clone();
    let mut builder = WalkBuilder::new(dir);
    builder
        .hidden(false)
        .ignore(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(true)
        .follow_links(false)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            let Some(ft) = entry.file_type() else {
                return true;
            };
            if ft.is_dir() {
                let name = entry.file_name().to_string_lossy();
                if name == ".git" {
                    return false;
                }
                if !in_git && DEFAULT_IGNORED_DIRS.contains(&name.as_ref()) {
                    return false;
                }
                if is_excluded(&filter_cwd, entry.path(), true, &filter_overrides) {
                    return false;
                }
            }
            true
        });

    for entry in builder.build() {
        let entry = entry.map_err(|err| {
            io::Error::other(format!("failed to walk `{}`: {err}", dir.display()))
        })?;
        if entry.file_type().is_some_and(|ft| ft.is_file()) {
            let full = clean_lexical_path(entry.into_path());
            if is_markdown_path(&full) && !is_excluded(cwd, &full, false, overrides) {
                out.insert(full);
            }
        }
    }

    Ok(())
}

/// Lexically normalizes a path by stripping `.` and folding `..` segments against preceding
/// normal components (preventing `--exclude` bypasses and duplicate entries like `docs/../README.md`).
fn clean_lexical_path(path: PathBuf) -> PathBuf {
    let mut stack: Vec<Component<'_>> = Vec::new();
    let mut has_root = false;

    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::Prefix(_) => {
                stack.push(comp);
            }
            Component::RootDir => {
                has_root = true;
                stack.push(comp);
            }
            Component::ParentDir => match stack.last() {
                Some(Component::Normal(_)) => {
                    stack.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {
                    // At filesystem root: `..` stays at root.
                }
                _ => {
                    if !has_root {
                        stack.push(comp);
                    }
                }
            },
            Component::Normal(_) => {
                stack.push(comp);
            }
        }
    }

    let mut cleaned = PathBuf::new();
    for comp in stack {
        cleaned.push(comp.as_os_str());
    }
    if cleaned.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        cleaned
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn normalize_display_path_avoids_double_slash_after_drive_prefix() {
        assert_eq!(
            normalize_display_path(Path::new(r"C:\repo"), Path::new(r"C:\other\guide.md")),
            "C:/other/guide.md"
        );
    }

    #[test]
    fn strip_cwd_prefix_tolerates_windows_drive_letter_case() {
        assert_eq!(
            normalize_display_path(Path::new(r"C:\repo"), Path::new(r"c:\repo\docs\a.md")),
            "docs/a.md"
        );
    }
}
