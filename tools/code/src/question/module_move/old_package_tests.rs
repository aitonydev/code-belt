use code_contract::WorkspacePath;

use super::{Links, links_of, place, unimported};

const BESIDE: [&str; 5] = ["Point", "Region", "Hull", "Entry", "Two"];

fn read(text: &str) -> Links {
    links_of(
        text,
        &WorkspacePath::parse("a/b/Hull.java").expect("a path"),
    )
    .expect("Java parses")
}

fn with_imports(text: &str) -> String {
    let links = read(text);
    let mut added = vec![String::new()];
    added.extend(
        unimported(text, &links, |name| BESIDE.contains(&name))
            .iter()
            .map(|name| format!("import a.{name};")),
    );
    let place = place(text, &links, "a").expect("a place");
    let (head, rest) = text.split_at(place.at);
    [head, place.gap, &added.join("\n"), rest].concat()
}

#[test]
fn a_type_of_the_old_package_that_the_server_left_out_is_imported_beside_the_others() {
    let text = "package a.b;\n\nimport java.util.List;\n\nimport a.Point;\n\ninterface Hull<P extends Point<P>> {\n    List<P> all();\n    Region<P> region();\n}\n";
    let import = "import a.Point;\n";
    let both = "import a.Point;\nimport a.Region;\n";
    assert_eq!(with_imports(text), text.replace(import, both));
}

#[test]
fn a_file_with_no_import_of_the_old_package_gets_a_group_of_its_own() {
    let text = "package a.b;\n\nclass Hull { Region at; }\n";
    let after = "package a.b;\n\nimport a.Region;\n\nclass Hull { Region at; }\n";
    assert_eq!(with_imports(text), after);
}

#[test]
fn a_name_that_is_declared_imported_from_elsewhere_qualified_or_only_in_a_comment_is_left_out() {
    let text = "package a.b;\n\nimport c.Two;\n\n// Point\nclass Hull { Two two; java.util.Map.Entry<Hull, Hull> entry; }\n";
    let links = read(text);
    assert_eq!(
        unimported(text, &links, |name| BESIDE.contains(&name)),
        Vec::<&str>::new()
    );
}
