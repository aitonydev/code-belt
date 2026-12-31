//! The script bytes of a Svelte component at their original offsets.
use std::path::Path;

use code_contract::WorkspacePath;
use tree_sitter::Node;

use super::tree::{children, parse_tree};

pub(crate) fn is_svelte(file: &WorkspacePath) -> bool {
    Path::new(file.as_str())
        .extension()
        .and_then(|suffix| suffix.to_str())
        == Some("svelte")
}

pub(crate) fn projection(text: &str) -> Result<String, String> {
    let tree = parse_tree(text, &tree_sitter_html::LANGUAGE.into()).ok_or("the Svelte document could not be parsed")?;
    let mut scripts = children(tree.root_node())
        .into_iter()
        .filter(|node| node.kind() == "script_element");
    let script = scripts
        .next()
        .ok_or("the Svelte document has no supported script")?;
    if script.has_error() || scripts.next().is_some() {
        return Err("Svelte definition lookup expects one complete script".to_owned());
    }
    let tag = children(script)
        .into_iter()
        .find(|node| node.kind() == "start_tag")
        .ok_or("the Svelte script has no opening tag")?;
    if !children(tag)
        .into_iter()
        .filter(|node| node.kind() == "attribute")
        .all(|attribute| supported_attribute(attribute, text))
    {
        return Err("Svelte definition lookup expects inline JavaScript or TypeScript".to_owned());
    }
    let script = children(script)
        .into_iter()
        .find(|node| node.kind() == "raw_text")
        .ok_or("the Svelte script has no source text")?;
    let span = script.byte_range();
    let mut projected: Vec<u8> = text
        .bytes()
        .map(|byte| {
            if byte == b'\n' || byte == b'\r' {
                byte
            } else {
                b' '
            }
        })
        .collect();
    let source = text
        .as_bytes()
        .get(span.clone())
        .ok_or("invalid Svelte script span")?;
    projected
        .get_mut(span)
        .ok_or("invalid Svelte script span")?
        .copy_from_slice(source);
    String::from_utf8(projected).map_err(|error| error.to_string())
}

fn supported_attribute(attribute: Node<'_>, text: &str) -> bool {
    let nodes = children(attribute);
    let Some((name, values)) = nodes.split_first() else {
        return false;
    };
    match name.utf8_text(text.as_bytes()).ok() {
        Some("src") | None => false,
        Some("lang") => {
            let [value] = values else {
                return false;
            };
            matches!(
                value
                    .utf8_text(text.as_bytes())
                    .ok()
                    .map(|value| value.trim_matches(['"', '\''])),
                Some("js" | "ts")
            )
        }
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::projection;

    #[test]
    fn script_projection_preserves_byte_positions_and_masks_the_template() {
        let source = "<p>é</p>\n<script lang='ts'>\nconst x: number = 1;\n</script>\n<p>{x}</p>\n";
        let projected = projection(source).expect("a complete inline script");
        assert_eq!(projected.len(), source.len());
        assert_eq!(projected.find("const x"), source.find("const x"));
        assert_eq!(
            projected.matches('\n').count(),
            source.matches('\n').count()
        );
        assert!(!projected.contains("{x}"));
    }

    #[test]
    fn only_one_complete_inline_javascript_or_typescript_script_is_admitted() {
        for source in [
            "<script src='external.js'>const x = 1</script>",
            "<script lang='coffee'>const x = 1</script>",
            "<script>const x = 1</script><script>const y = 1</script>",
        ] {
            assert!(projection(source).is_err(), "{source}");
        }
    }
}
