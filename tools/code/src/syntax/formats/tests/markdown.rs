use super::{Destination, Format, Kind};
use super::{links, named};

#[test]
fn markdown_key() {
    let source = "# Install\n[Next](#install-1) and [manual][guide].\n\nInstall\n-------\n\n[guide]: manual.md#start\n\n```css\n.card { color: var(--theme) }\n```\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(
        named(&document.items),
        [
            ("install", Kind::Heading),
            ("install-1", Kind::Heading),
            (".card", Kind::Selector)
        ]
    );
    assert_eq!(
        links(&document, source),
        [
            ("#install-1", &Destination::Link("#install-1".into())),
            (
                "[manual][guide]",
                &Destination::Link("manual.md#start".into())
            ),
            (
                "manual.md#start",
                &Destination::Link("manual.md#start".into())
            ),
            ("--theme", &Destination::CustomProperty("--theme".into())),
        ]
    );
}

#[test]
fn markdown_preserves_escaped_link_paths_and_inline_html_anchors() {
    let source = "A [link](guide\\(draft\\).md) and <a id=\"here\"></a>.\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(
        links(&document, source),
        [(
            "guide\\(draft\\).md",
            &Destination::Link("guide(draft).md".into())
        ),]
    );
    assert_eq!(document.unread, []);
    let anchor = &document.items[0].members[0];
    assert_eq!(
        (
            anchor.name.as_str(),
            anchor.kind,
            &source[anchor.at.clone()]
        ),
        ("here", Kind::Anchor, "here")
    );
}

#[test]
fn fenced_code_uses_its_named_grammar_and_marks_unknown_languages() {
    let source = "```ts\nconst size: number = 3;\nfunction read() { return size }\n```\n\n```rust\nfn sample() {}\n```\n\n```unknown\nx\n```\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(
        named(&document.items),
        [
            ("size", Kind::Variable),
            ("read", Kind::Function),
            ("sample", Kind::Function)
        ]
    );
    let [unread] = document.unparsed_injections.as_slice() else {
        panic!("{document:?}")
    };
    assert_eq!(unread.language, "unknown");
    assert!(!unread.hides_declarations(), "the outline lacks nothing");
    assert_eq!(&source[unread.at.clone()], "x\n");
}

#[test]
fn a_fence_that_shows_what_a_program_printed_is_no_code_that_was_left_unread() {
    let source = "```snapshot\nerror: Checker\n```\n\n```pyi\nclass Checker: ...\n```\n\n```kotlin\nclass Checker\n```\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(named(&document.items), [("Checker", Kind::Class)]);
    let read: Vec<_> = document
        .unparsed_injections
        .iter()
        .map(|gap| (gap.language.as_str(), gap.is_transcript()))
        .collect();
    assert_eq!(read, [("snapshot", true), ("kotlin", false)]);
}

#[test]
fn a_block_that_the_grammar_misreads_leaves_the_rest_of_the_file_read() {
    let source = "# Before\n\n- item\n    <summary>Renamed</summary>\n\n    | Code       | \n\n# After\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    let headings = named(&document.items);
    assert_eq!(
        headings,
        [("before", Kind::Heading), ("after", Kind::Heading)]
    );
    let misread: Vec<_> = document
        .unread
        .iter()
        .filter(|part| part.reason.contains("grammar"))
        .map(|part| source[part.at.clone()].contains("Code"))
        .collect();
    assert_eq!(misread, [true]);
}

#[test]
fn shell_fences_distinguish_arguments_from_declarations_and_keep_broken_input() {
    let source = "```sh\nrun add package\nMODE=on\n```\n\n```bash\nstart() { echo hi; }\n```\n\n```sh\nif true; then\n```\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(
        named(&document.items),
        [("MODE", Kind::Variable), ("start", Kind::Function)]
    );
    assert_eq!(&source[document.items[1].at.clone()], "start");
    assert_eq!(document.unparsed_injections.len(), 1);
    assert_eq!(document.unparsed_injections[0].language, "sh");
    assert_eq!(
        &source[document.unparsed_injections[0].at.clone()],
        "if true; then\n"
    );
}

#[test]
fn a_fragment_keeps_the_declarations_that_parse_and_names_only_the_part_that_does_not() {
    let source = "```go\nfunc NewMux() *Mux { return nil }\n```\n\n```python\n>>> make_pass_decorator(Repo)\n```\n\n```java\nclass Reader { void setNestingLimit(int limit) {} }\n```\n\n```ruby\ndef clean_path_info(path)\nend\n```\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(
        named(&document.items),
        [
            ("NewMux", Kind::Function),
            ("Reader", Kind::Class),
            ("clean_path_info", Kind::Method)
        ]
    );
    let failed: Vec<&str> = document
        .unread
        .iter()
        .map(|unread| &source[unread.at.clone()])
        .collect();
    assert!(
        failed
            .iter()
            .all(|part| !part.contains("make_pass_decorator")),
        "the doctest prompt fails to parse, not the call that follows it: {failed:?}"
    );
}

#[test]
fn a_restructured_text_block_reads_the_code_its_directives_hold_and_names_what_it_cannot_read() {
    let source = "```{eval-rst}\n.. autofunction:: make_pass_decorator\n\n.. tabs::\n\n   .. group-tab:: Python\n\n      .. click:example::\n\n          pass_ns = click.make_pass_decorator(dict)\n\n          def cli(ns):\n              pass\n\n.. code-block:: ruby\n   :caption: x\n\n   def greet\n   end\n\n.. mermaid::\n\n   graph TD\n```\n";
    let document = Format::MARKDOWN.parse(source).expect("Markdown");
    assert_eq!(
        named(&document.items),
        [("cli", Kind::Function), ("greet", Kind::Method)]
    );
    let cli = document
        .items
        .iter()
        .find(|item| item.name == "cli")
        .expect("cli");
    assert_eq!(
        &source[cli.at.clone()],
        "cli",
        "a declaration keeps its place in the document"
    );
    let unread: Vec<&str> = document
        .unread
        .iter()
        .map(|unread| unread.reason.as_str())
        .collect();
    assert_eq!(
        unread,
        ["Code Belt cannot read a directive it does not know of reStructuredText"]
    );
}
