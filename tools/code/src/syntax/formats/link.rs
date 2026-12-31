use code_contract::WorkspacePath;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum DocumentTarget {
    Local {
        file: WorkspacePath,
        anchor: Option<String>,
    },
    External,
    Unresolved,
}

pub(crate) fn document_target(source: &WorkspacePath, link: &str) -> DocumentTarget {
    let link = link.trim();
    if external(link) {
        return DocumentTarget::External;
    }
    let (path, anchor) = link
        .split_once('#')
        .map_or((link, None), |(path, anchor)| (path, Some(anchor)));
    let path = path.split_once('?').map_or(path, |(path, _)| path);
    let Some(file) = linked_file(source, path) else {
        return DocumentTarget::Unresolved;
    };
    let anchor = anchor.filter(|anchor| !anchor.is_empty()).map(decode);
    match anchor {
        Some(None) => DocumentTarget::Unresolved,
        anchor => DocumentTarget::Local { file, anchor: anchor.flatten() },
    }
}

pub(super) fn external(link: &str) -> bool {
    let link = link.trim_start();
    link.starts_with("//") || has_scheme(link)
}

fn has_scheme(link: &str) -> bool {
    let Some((scheme, _)) = link.split_once(':') else {
        return false;
    };
    let mut bytes = scheme.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"+-.".contains(&byte))
}

fn linked_file(source: &WorkspacePath, relative: &str) -> Option<WorkspacePath> {
    if relative.is_empty() {
        return Some(source.clone());
    }
    if relative.trim_matches('/') != relative {
        return None;
    }
    let mut components = source
        .as_str()
        .split('/')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    components.pop();
    for part in relative.split('/') {
        let part = path_component(part)?;
        match part.as_str() {
            "" | "." => {}
            ".." => {
                components.pop()?;
            }
            _ => components.push(part),
        }
    }
    WorkspacePath::parse(&components.join("/")).ok()
}

fn path_component(part: &str) -> Option<String> {
    decode(part).filter(|decoded| !decoded.contains(['/', '\\', '\0']))
}

fn decode(encoded: &str) -> Option<String> {
    percent_encoding::percent_decode_str(encoded)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}
