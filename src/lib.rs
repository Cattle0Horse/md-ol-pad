//! Align Markdown and MDX ordered list markers with dynamic leading zeros.
//!
//! Architecture layers (strictly acyclic, top-down only):
//! - `cli`: process/CLI entrypoint, argument parsing, diagnostics, exit codes
//! - `files`: `.gitignore`-aware file discovery (`ignore`), `--exclude` filtering, parallel batching, atomic writes
//! - `format` + `mask`: pure in-memory pre-scan, masking, `pulldown-cmark` (`.md`) / `markdown-rs` (`.mdx`) parsing, planning, O(N) patching, and structure guard

#[doc(hidden)]
pub mod cli;
mod files;
mod format;
mod mask;

/// Options controlling how a Markdown or MDX document is formatted.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    /// Treat input as MDX (uses native MDX parsing; leaves document unchanged if parsing fails).
    pub mdx: bool,
}

/// Result of formatting a single document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormatResult {
    pub content: String,
    pub changed: bool,
}

/// Align consecutive ordered list markers in a Markdown/MDX document with dynamic leading zeros.
///
/// Preserves original line endings (LF/CRLF/CR), UTF-8 BOM, frontmatter, marker delimiters
/// (`.` or `)`), and numeric values while adjusting continuation and nested indentation
/// reversibly when marker widths change.
#[must_use]
pub fn format_ordered_lists(content: &str, options: FormatOptions) -> FormatResult {
    format::format_ordered_lists(content, options)
}
