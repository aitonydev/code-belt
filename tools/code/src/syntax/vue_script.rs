//! The single inline script admitted for Vue definition lookup, and the styles of a component
//! file, which the HTML grammar reads for Vue, Svelte and Astro alike.

use std::borrow::Cow;
use std::ops::Range;
use std::path::Path;

use tree_sitter::Node;

use super::tree::{child, children, nodes, parse_tree};

pub(crate) struct Script {
    pub(crate) text: String,
    pub(crate) file_name: &'static str,
}

pub(crate) fn projection(source: &str) -> Result<Script, &'static str> {
    html_root(source, |root| {
        let mut scripts = children(root)
            .into_iter()
            .filter(|node| node.kind() == "script_element");
        let script = scripts
            .next()
            .ok_or("the Vue document has no inline script")?;
        if script.has_error() || scripts.next().is_some() {
            return Err("Vue definition lookup expects one complete script");
        }
        let file_name = script_language(script, source)?;
        let span = child(script, "raw_text")
            .ok_or("the Vue script has no source text")?
            .byte_range();
        Ok(Script { text: mask(source, span).ok_or("the Vue script has invalid source offsets")?, file_name })
    })
    .ok_or("the Vue document could not be parsed")?
}

/// What `read` makes of the root of the document as the HTML grammar parses it.
fn html_root<T>(source: &str, read: impl FnOnce(Node<'_>) -> T) -> Option<T> {
    parse_tree(source, &tree_sitter_html::LANGUAGE.into()).map(|tree| read(tree.root_node()))
}

/// The text of a Vue, Svelte or Astro file with the bodies of its `<style>` elements blanked, at
/// the same byte offsets: CSS names no script declaration, so `transform: translate(…)` is no use
/// of a function `translate`. Vue's `v-bind()` reads a script binding, so a body that calls it is
/// kept. Any other file, or one the HTML grammar cannot read, is kept whole.
pub(crate) fn without_styles<'t>(path: &Path, source: &'t str) -> Cow<'t, str> {
    let component = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| ["vue", "svelte", "astro"].contains(&extension));
    if !component {
        return Cow::Borrowed(source);
    }
    let blanked = html_root(source, |root| {
        let mut text = source.to_owned();
        for body in nodes(root)
            .filter(|node| node.kind() == "style_element")
            .filter_map(|style| child(style, "raw_text"))
            .map(|body| body.byte_range())
            .filter(|body| {
                source
                    .get(body.clone())
                    .is_some_and(|css| !css.contains("v-bind("))
            })
        {
            let blank: String = source[body.clone()]
                .chars()
                .map(|character| {
                    if character == '\n' {
                        "\n".to_owned()
                    } else {
                        " ".repeat(character.len_utf8())
                    }
                })
                .collect();
            text.replace_range(body, &blank);
        }
        text
    });
    blanked.map_or(Cow::Borrowed(source), Cow::Owned)
}

fn script_language(script: Node<'_>, source: &str) -> Result<&'static str, &'static str> {
    let tag = child(script, "start_tag").ok_or("the Vue script has no opening tag")?;
    let mut language = None;
    let mut setup = false;
    for attribute in children(tag)
        .into_iter()
        .filter(|node| node.kind() == "attribute")
    {
        let nodes = children(attribute);
        match nodes.as_slice() {
            [name] if !setup && &source[name.byte_range()] == "setup" => setup = true,
            [name, value] if language.is_none() && &source[name.byte_range()] == "lang" => {
                language = Some(source[value.byte_range()].trim_matches(['"', '\'']));
            }
            _ => {
                return Err("Vue definition lookup expects an inline JavaScript or TypeScript script");
            }
        }
    }
    Ok(match language {
        None | Some("js") => "component.js",
        Some("ts") => "component.ts",
        _ => return Err("Vue definition lookup expects JavaScript or TypeScript"),
    })
}

// Keep parser byte offsets aligned with the full source, including a non-ASCII prefix.
fn mask(source: &str, span: Range<usize>) -> Option<String> {
    let mut text = String::with_capacity(span.end);
    text.extend(
        source
            .get(..span.start)?
            .as_bytes()
            .iter()
            .map(|&byte| match byte {
                b'\r' | b'\n' => char::from(byte),
                _ => ' ',
            }),
    );
    text.push_str(source.get(span)?);
    Some(text)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{projection, without_styles};

    #[test]
    fn styles_are_blanked_at_their_offsets_and_a_vue_binding_is_kept() {
        let astro = "<p>{translate(1)}</p>\n<style>\n.é { transform: translate(1px); }\n</style>\n";
        let blanked = without_styles(Path::new("Star.astro"), astro);
        assert_eq!(blanked.len(), astro.len());
        assert_eq!(blanked.matches("translate").count(), 1);
        assert_eq!(blanked.find("</style>"), astro.find("</style>"));
        let vue = "<style>.a { color: v-bind(translate); }</style>";
        assert_eq!(without_styles(Path::new("Card.vue"), vue), vue);
        let html = "<style>.a { transform: translate(1px); }</style>";
        assert_eq!(without_styles(Path::new("page.html"), html), html);
    }

    #[test]
    fn projection_keeps_inline_script_bytes_at_their_source_offsets() {
        let source = "<!-- 🐇 --><script setup lang='ts'>const x: number = 1;</script><template>{{x}}</template>";
        let script = projection(source).expect("an inline TypeScript script");
        assert_eq!(script.file_name, "component.ts");
        assert_eq!(script.text.find("const x"), source.find("const x"));
        assert!(script.text.ends_with("const x: number = 1;"));
    }

    #[test]
    fn projection_refuses_unqualified_scripts() {
        for source in [
            "<template><script>const x = 1;</script></template>",
            "<script src='external.js'>const x = 1;</script>",
            "<script lang='coffee'>const x = 1;</script>",
            "<script>const x = 1;</script><script setup>const y = 2;</script>",
        ] {
            assert!(projection(source).is_err(), "{source}");
        }
    }
}
