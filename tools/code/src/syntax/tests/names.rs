use super::file;
use crate::syntax::{Kept, name_in_file};

#[test]
fn an_occurrence_in_a_comment_or_a_string_is_not_code_and_a_property_binding_names_its_local() {
    let text = "\
// greet says hello
const label = 'greet';
import { greet } from './named';
const { greet: hello, other } = bag;
function take({ greet = fallback, deep: { greet: inner } }: Bag) {}
const {
  greet: later,
} = bag;
greet(label);
";
    let found = name_in_file(text, &file("src/case.ts"), "greet").expect("the text parses");
    let line_of = |byte: usize| text[..byte].matches('\n').count() + 1;
    let mut code: Vec<usize> = found.code.iter().map(|byte| line_of(*byte)).collect();
    code.sort_unstable();
    // Line 5 holds the name twice: a binding with a default, and the key of a nested
    // pattern. The comment of line 1 and the text of line 2 are not code.
    assert_eq!(code, [3, 4, 5, 5, 7, 9]);
    let bindings: Vec<(usize, &str)> = found
        .bindings
        .iter()
        .map(|binding| (line_of(binding.key), &text[binding.start..binding.end]))
        .collect();
    assert_eq!(
        bindings,
        [(4, "hello"), (5, "greet"), (5, "inner"), (7, "later")]
    );
}

#[test]
fn one_rust_parse_answers_every_name_the_file_spells() {
    let text = "fn alpha() { beta(); }\nfn beta() {}\n";
    let rust = file("src/lib.rs");
    let kept = Kept::default();
    let places = |name: &str| {
        let found = kept
            .name_in_file(text, &rust, name)
            .expect("the text parses");
        (found.code.len(), found.declares.len())
    };
    // `beta` is spelled by its call and by its declaration; `gamma` is not spelled at all.
    assert_eq!(
        [places("alpha"), places("beta"), places("gamma")],
        [(1, 1), (2, 1), (0, 0)]
    );
    let alone = name_in_file(text, &rust, "beta").expect("the text parses");
    assert_eq!(alone.code.len(), 2);
}

#[test]
fn one_script_parse_answers_every_name_as_a_parse_for_that_name_alone() {
    let text = "\
import { greet as hi, other } from './named';
import * as space from './space';
export { greet as shout } from './reexport';
export * as ns from './ns';
export * from './all';
const { greet: local, other: second = 1 } = bag;
interface Holder { greet(): void; other: number }
class Box { greet() {} static other = 1 }
function greet(name: string) { return hi(name) + greet(local); }
";
    let ts = file("src/case.ts");
    let kept = Kept::default();
    for name in [
        "greet", "other", "hi", "shout", "space", "ns", "bag", "missing",
    ] {
        let alone = name_in_file(text, &ts, name).expect("the text parses");
        let kept = kept.name_in_file(text, &ts, name).expect("the text parses");
        let mut code: Vec<_> = alone.code.iter().collect();
        let mut kept_code: Vec<_> = kept.code.iter().collect();
        code.sort_unstable();
        kept_code.sort_unstable();
        assert_eq!(kept_code, code, "code of {name}");
        assert_eq!(kept.bindings, alone.bindings, "bindings of {name}");
        assert_eq!(kept.declares, alone.declares, "declares of {name}");
        let shape = |imports: &[crate::syntax::NamedImport]| -> Vec<_> {
            imports
                .iter()
                .map(|i| (i.specifier.clone(), i.source, i.end, i.names, i.star))
                .collect()
        };
        assert_eq!(
            shape(&kept.imports),
            shape(&alone.imports),
            "imports of {name}"
        );
    }
}

#[test]
fn only_a_script_file_with_a_star_re_export_may_carry_a_name_it_does_not_spell() {
    let kept = |text: &str, path: &str| Kept::default().exports_all(text, &file(path));
    assert_eq!(kept("export * from './all';\n", "src/a.ts"), Some(true));
    assert_eq!(
        kept("export * as ns from './ns';\n", "src/a.ts"),
        Some(true)
    );
    assert_eq!(kept("export const a = 1;\n", "src/a.ts"), Some(false));
    assert_eq!(kept("// export * from './all'\n", "src/a.ts"), Some(false));
    assert_eq!(kept("pub use inner::*;\n", "src/lib.rs"), Some(false));
}

#[test]
fn static_member_keys_are_code_in_both_name_readers_and_other_strings_are_not() {
    let text = "box['value']; box[`value`]; const label = 'value'; box[/value/]; box['value' + key]; // value\n";
    let ts = file("src/case.ts");
    let kept = Kept::default();
    for found in [
        name_in_file(text, &ts, "value").expect("parsed names"),
        kept.name_in_file(text, &ts, "value")
            .expect("kept parsed names"),
    ] {
        let mut bytes: Vec<_> = found.code.into_iter().collect();
        bytes.sort_unstable();
        assert_eq!(bytes, [5, 19]);
        assert!(found.declares.is_empty());
    }
}
