//! How a file indents its lines, as an editor would tell the language server.

/// How one file indents its lines.
#[derive(Debug, Eq, PartialEq)]
pub(super) struct Indent {
    size: usize,
    tabs: bool,
}

impl Indent {
    /// The settings that tsrs reads.
    pub(super) fn editor(&self) -> serde_json::Value {
        serde_json::json!({ "editor": { "tabSize": self.size, "indentSize": self.size, "insertSpaces": !self.tabs } })
    }

    /// The format options of the TypeScript 6 server.
    pub(super) fn format_options(&self) -> serde_json::Value {
        serde_json::json!({ "tabSize": self.size, "indentSize": self.size, "convertTabsToSpaces": !self.tabs })
    }
}

/// The indentation of a text: tabs when a line starts with one, else the smallest indent of two
/// spaces or more. A line of a block comment starts with one space and counts for nothing.
pub(super) fn of(text: &str) -> Indent {
    let tabs = text.lines().any(|line| line.starts_with('\t'));
    let spaces = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.len() - line.trim_start_matches(' ').len())
        .filter(|indent| *indent > 1);
    let size = if tabs { 4 } else { spaces.min().unwrap_or(4) };
    Indent { size, tabs }
}

#[cfg(test)]
mod tests {
    use super::{Indent, of};

    #[test]
    fn a_file_keeps_its_own_indent() {
        assert_eq!(
            of("/**\n * a\n */\nif (a) {\n  b();\n    c();\n}\n"),
            Indent { size: 2, tabs: false }
        );
        assert_eq!(of("if (a) {\n\tb();\n}\n"), Indent { size: 4, tabs: true });
        assert_eq!(of("a();\n"), Indent { size: 4, tabs: false });
    }
}
