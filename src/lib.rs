#[doc(hidden)]
pub mod cli;
#[doc(hidden)]
pub mod files;
mod format;
mod mask;

/// Options controlling how a Markdown or MDX document is formatted.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
    /// Treat input as MDX (enables native MDX parsing with byte-preserving mask fallback).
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
