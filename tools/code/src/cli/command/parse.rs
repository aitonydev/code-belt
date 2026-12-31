//! Reads the words of the command line as values of the contract: a path, a symbol, a name and
//! the target of a reference. Each reader refuses a word that is not well formed.

use std::path::Path;

use std::num::NonZeroU32;

use code_contract::{
    CaptureName, CaptureRequirement, LanguageName, ModulePath, Position, Selector, Span, SymbolName, WorkspacePath,
};

use super::grammar::Symbol;

/// Reads a path inside the workspace: a file or a folder below its root.
pub(crate) fn scope(text: &str) -> Result<WorkspacePath, String> {
    WorkspacePath::parse(text).map_err(|error| error.to_string())
}

#[derive(Clone, Debug)]
pub(crate) enum ScopeTarget {
    Workspace,
    Path(WorkspacePath),
}

impl ScopeTarget {
    pub(crate) fn path(self) -> Option<WorkspacePath> {
        match self {
            Self::Workspace => None,
            Self::Path(path) => Some(path),
        }
    }
}

pub(crate) fn scope_target(text: &str) -> Result<ScopeTarget, String> {
    if text == "." {
        Ok(ScopeTarget::Workspace)
    } else {
        scope(text).map(ScopeTarget::Path)
    }
}

/// Reads `path#Name`. The path ends at the first `#`, so a path that holds one cannot be asked
/// about from the command line.
pub(crate) fn symbol(text: &str) -> Result<Symbol, String> {
    let (path, name) = text
        .split_once('#')
        .ok_or("write a symbol as path#Name or path#Class.member")?;
    Ok(Symbol {
        file: WorkspacePath::parse(path).map_err(|error| error.to_string())?,
        name: SymbolName::new(name.split('.').map(str::to_owned).collect())?,
    })
}

/// Reads `FILE:LINE:COLUMN`, the place of an identifier. The line and the column count from 1.
pub(crate) fn place(text: &str) -> Result<(WorkspacePath, Position), String> {
    let mut parts = text.rsplitn(3, ':');
    let (Some(column), Some(line), Some(file)) = (parts.next(), parts.next(), parts.next()) else {
        return Err("write a place as FILE:LINE:COLUMN, for example src/mail.ts:12:9".to_owned());
    };
    Ok((
        scope(file)?,
        Position { line: counted(line, "line")?, column: counted(column, "column")? },
    ))
}

/// Reads `PATH:LINE:COLUMN[-LINE:COLUMN]`, with inclusive coordinates.
pub(crate) fn span(text: &str) -> Result<Span, String> {
    let second_colon = text
        .match_indices(':')
        .nth(1)
        .map(|(at, _)| at)
        .ok_or("write a span as PATH:LINE:COLUMN[-LINE:COLUMN]")?;
    let head = &text[..second_colon];
    let columns = &text[second_colon + 1..];
    let (path, first_line) = head
        .rsplit_once(':')
        .ok_or("write a span as PATH:LINE:COLUMN[-LINE:COLUMN]")?;
    let file = scope(path)?;
    let start_line = counted(first_line, "line")?;
    let (first_column, end) = columns
        .split_once('-')
        .map_or((columns, None), |(first, last)| (first, Some(last)));
    let start_column = counted(first_column, "column")?;
    let start = Position { line: start_line, column: start_column };
    let end = match end {
        Some(last) => {
            let (line, column) = last
                .split_once(':')
                .map_or((first_line, last), |(line, column)| (line, column));
            Position {
                line: counted(line, "end line")?,
                column: counted(column, "end column")?
                    .get()
                    .checked_add(1)
                    .and_then(NonZeroU32::new)
                    .ok_or("the end column is too large")?,
            }
        }
        None => Position {
            line: start.line,
            column: start_column
                .get()
                .checked_add(1)
                .and_then(NonZeroU32::new)
                .ok_or("the column is too large")?,
        },
    };
    Span::new(file, start, end)
}

/// Reads a line or a column of a place, which counts from 1.
fn counted(text: &str, what: &str) -> Result<NonZeroU32, String> {
    text.parse()
        .map_err(|_| format!("the {what} of a place counts from 1, and {text:?} does not"))
}

/// Reads `Name` or `Holder.Name`.
pub(crate) fn name(text: &str) -> Result<SymbolName, String> {
    SymbolName::new(text.split('.').map(str::to_owned).collect())
}

/// Reads `path` or `path#Name`.
pub(crate) fn file_or_symbol(text: &str) -> Result<(WorkspacePath, Option<SymbolName>), String> {
    if text.contains('#') {
        return symbol(text).map(|symbol| (symbol.file, Some(symbol.name)));
    }
    Ok((
        WorkspacePath::parse(text).map_err(|error| error.to_string())?,
        None,
    ))
}

pub(crate) fn reference_target(text: &str) -> Result<Selector, String> {
    let Some((path, fragment)) = text.split_once('#') else {
        return Ok(Selector::File { file: scope(text)? });
    };
    let extension = Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str);
    if extension.is_some_and(|extension| {
        ["html", "htm", "md", "markdown"]
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    }) {
        if fragment.trim().is_empty() {
            return Err("write a document anchor after the #".to_owned());
        }
        return Ok(Selector::Anchor { file: scope(path)?, anchor: fragment.to_owned() });
    }
    symbol(text).map(|symbol| symbol.at(None))
}

/// Reads the language of a pattern, one that `match` searches. Another name is
/// refused here, with the names it may take.
pub(crate) fn language(text: &str) -> Result<LanguageName, String> {
    // The contract's own wire form names each language in lower case, so the words are read once.
    serde_json::from_value(serde_json::Value::String(text.to_owned())).map_err(|_| {
        format!(
            "{text:?} is not a language of match: write rust, typescript, javascript, python, go, java, ruby, bash, html, css, sql, json, yaml or markdown"
        )
    })
}

/// Reads `CAPTURE=MODULE`, for example `FUNC=crate::cli::store`.
pub(crate) fn requirement(text: &str) -> Result<CaptureRequirement, String> {
    let (capture, module) = text
        .split_once('=')
        .ok_or("write a requirement as CAPTURE=MODULE, for example FUNC=crate::cli::store")?;
    Ok(CaptureRequirement {
        capture: CaptureName::parse(capture).map_err(|error| error.to_string())?,
        module: ModulePath::parse(module).map_err(|error| error.to_string())?,
        declaration: false,
    })
}

/// Reads CAPTURE=FILE for a workspace declaration-file requirement.
pub(crate) fn declaration_requirement(text: &str) -> Result<CaptureRequirement, String> {
    let mut required = requirement(text)?;
    WorkspacePath::parse(required.module.as_str()).map_err(|error| error.to_string())?;
    required.declaration = true;
    Ok(required)
}
