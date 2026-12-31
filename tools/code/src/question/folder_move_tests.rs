use std::path::Path;

use code_contract::WorkspacePath;

use super::super::module_move::Edits;
use super::{Folder, Texts, dotted, go, joined, merge, paths};
use crate::Ending;

fn path(text: &str) -> WorkspacePath {
    WorkspacePath::parse(text).expect("a path")
}

fn texts(files: &[(&str, &str)]) -> Texts {
    files
        .iter()
        .map(|(file, text)| (path(file), (*text).to_owned()))
        .collect()
}

/// The new text of each edit of `find`, by the file and line it edits, after the folder moves.
fn repaired(
    (from, to): (&str, &str),
    files: &[(&str, &str)],
    find: impl FnOnce(&Folder<'_>, &Texts) -> Result<Edits, Ending>,
) -> Vec<(String, u32, String)> {
    let texts = texts(files);
    let (from, to) = (path(from), path(to));
    let files = texts
        .keys()
        .filter(|file| Path::new(file.as_str()).starts_with(from.as_str()))
        .cloned()
        .collect();
    let folder = Folder { root: Path::new("/no such folder"), from: &from, to: &to, files };
    let edits = find(&folder, &texts).unwrap_or_else(|_| panic!("the texts give edits"));
    edits
        .into_iter()
        .flat_map(|(file, edits)| {
            edits.into_iter().map(move |edit| {
                (
                    file.to_string(),
                    edit.span.start().line.get(),
                    edit.new_text,
                )
            })
        })
        .collect()
}

fn found(edits: &[(String, u32, String)]) -> Vec<(&str, u32, &str)> {
    edits
        .iter()
        .map(|(file, line, text)| (file.as_str(), *line, text.as_str()))
        .collect()
}

#[test]
fn a_path_that_resolves_to_the_folder_is_repaired_and_a_word_or_another_path_is_not() {
    let files = [
        ("src/shop/a.py", ""),
        (
            "pyproject.toml",
            "packages = [\"src/shop\"]\nurl = \"https://x.org/src/shop\"\nother = \"src/shops/a\"\nshop = 1\n",
        ),
        (
            "docs/guide.md",
            "See [the code](../src/shop/a.py) and ./src/shop.\n",
        ),
    ];
    let edits = repaired(("src/shop", "src/store"), &files, |folder, texts| {
        paths::edits(folder, texts).map(|(edits, _)| edits)
    });
    assert_eq!(
        found(&edits),
        [
            ("docs/guide.md", 1, "../src/store/a.py"),
            ("pyproject.toml", 1, "src/store"),
        ]
    );
}

#[test]
fn a_component_file_that_names_the_folder_through_an_alias_is_a_gap() {
    let texts = texts(&[
        ("src/ui/a.ts", ""),
        ("src/App.vue", "import a from '@/ui/a'\n"),
    ]);
    let (from, to) = (path("src/ui"), path("src/parts"));
    let files = [path("src/ui/a.ts")].into();
    let folder = Folder { root: Path::new("/no such folder"), from: &from, to: &to, files };
    let (edits, gaps) = paths::edits(&folder, &texts).unwrap_or_else(|_| panic!("the texts give edits"));
    assert_eq!((edits.len(), gaps.len()), (0, 1));
}

#[test]
fn a_string_of_code_that_holds_the_name_of_a_route_folder_is_a_gap_and_a_text_or_a_plain_word_is_not() {
    let open = |from: &str, to: &str, name: &str| {
        let texts = texts(&[
            (&format!("{from}/+page.svelte"), ""),
            (
                "src/lib/item.svelte",
                &format!("  const inside = page.route.id?.includes(\"{name}\");\n<p>{name}</p>\n"),
            ),
            (
                "src/hooks.ts",
                &format!("// {name}\nif (route.id === '/{name}/embed') go();\n"),
            ),
            ("docs/a.md", &format!("| `{name}/` | widgets |\n")),
        ]);
        let (from, to) = (path(from), path(to));
        let files = [path(&format!("{from}/+page.svelte"))].into();
        let folder = Folder { root: Path::new("/no such folder"), from: &from, to: &to, files };
        let (_, gaps) = paths::edits(&folder, &texts).unwrap_or_else(|_| panic!("the texts give edits"));
        gaps.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    let gaps = open("src/routes/(embed)", "src/routes/(embedded)", "(embed)");
    assert_eq!(gaps.len(), 2, "{gaps:?}");
    assert!(
        gaps[0].contains("src/hooks.ts") && gaps[0].contains("2:"),
        "{gaps:?}"
    );
    assert!(
        gaps[1].contains("src/lib/item.svelte") && gaps[1].contains("1:"),
        "{gaps:?}"
    );
    assert_eq!(
        open("src/routes/embed", "src/routes/embedded", "embed"),
        Vec::<String>::new()
    );
}

#[test]
fn an_escaped_route_expression_is_a_gap_but_the_same_text_in_a_comment_is_not() {
    let old = "src/routes/(embed)";
    let texts = texts(&[
        (
            "src/routes/(embed)/example/+page.js",
            "export const load = () => ({});",
        ),
        (
            "src/lib/embed.mjs",
            r"export const isEmbedded = (id) => /\/\(embed\)\//.test(id);",
        ),
        (
            "src/lib/example.mjs",
            r"// An example of the route regular expression /\/\(embed\)\//.",
        ),
    ]);
    let from = path(old);
    let to = path("src/routes/(embedded)");
    let files = [path("src/routes/(embed)/example/+page.js")].into();
    let folder = Folder { root: Path::new("/no such folder"), from: &from, to: &to, files };
    let (edits, gaps) = paths::edits(&folder, &texts).unwrap_or_else(|_| panic!("the texts give edits"));

    assert!(edits.is_empty());
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!(
        gaps[0].to_string().contains("src/lib/embed.mjs"),
        "{gaps:?}"
    );
}

#[test]
fn a_go_import_of_the_folder_or_a_package_in_it_takes_the_new_path() {
    let files = [
        ("go.mod", "module example.com/app\n\ngo 1.24\n"),
        ("doc/doc.go", "package doc\n"),
        (
            "main.go",
            "package main\n\nimport (\n\t\"example.com/app/doc\"\n\td \"example.com/app/doc/deep\"\n\t\"example.com/app/docs\"\n)\n",
        ),
    ];
    let edits = repaired(("doc", "internal/text"), &files, go::edits);
    assert_eq!(
        found(&edits),
        [
            ("main.go", 4, "example.com/app/internal/text"),
            ("main.go", 5, "example.com/app/internal/text/deep"),
        ]
    );
    let nested = [
        ("go.mod", "module example.com/app\n"),
        ("doc/go.mod", "module example.com/app/doc\n"),
        (
            "main.go",
            "package main\n\nimport \"example.com/app/doc\"\n",
        ),
    ];
    assert_eq!(
        repaired(("doc", "text"), &nested, go::edits),
        [],
        "a module keeps its path"
    );
}

#[test]
fn a_full_dotted_name_of_a_package_is_repaired_in_strings_and_a_longer_or_shorter_one_is_not() {
    let python = [
        ("shop/__init__.py", ""),
        ("shop/cart/__init__.py", ""),
        (
            "site/settings.py",
            "APPS = ['shop.cart', 'shop.cart.apps.Cart', 'my.shop.cart', 'shop.carton']\n",
        ),
    ];
    let edits = repaired(("shop/cart", "shop/basket"), &python, dotted::edits);
    assert_eq!(
        found(&edits),
        [
            ("site/settings.py", 1, "shop.basket"),
            ("site/settings.py", 1, "shop.basket")
        ]
    );
    let java = [
        (
            "src/org/shop/Cart.java",
            "package org.shop;\nclass Cart {}\n",
        ),
        ("beans.xml", "<bean class=\"org.shop.Cart\"/>\n"),
        (
            "test/org/shop/CartTest.java",
            "package org.shop;\nclass CartTest { String name = \"org.shop.Cart\"; }\n",
        ),
    ];
    let edits = repaired(("src/org/shop", "src/org/store"), &java, dotted::edits);
    assert_eq!(
        found(&edits),
        [
            ("beans.xml", 1, "org.store"),
            ("test/org/shop/CartTest.java", 2, "org.store"),
        ],
        "the package line of a test that stays keeps its name"
    );
}

#[test]
fn a_package_of_one_word_is_repaired_only_before_one_of_its_modules_or_as_an_entry_point() {
    let files = [
        ("src/shop/__init__.py", ""),
        ("src/shop/cart.py", ""),
        ("src/shop/deep/__init__.py", ""),
        (
            "tests/test_shop.py",
            "patch('shop.cart.total')\npatch(r'shop\\.deep')\nname = 'shop'\nsite = 'shop.example.org'\nother = 'my.shop.cart'\n",
        ),
        (
            "pyproject.toml",
            "name = \"shop\"\n[project.scripts]\nshop = \"shop:main\"\ntotal = \"shop.cart:total\"\n",
        ),
        ("docs/guide.md", "The shop: `shop.cart` holds the total.\n"),
    ];
    let edits = repaired(("src/shop", "src/store"), &files, dotted::edits);
    assert_eq!(
        found(&edits),
        [
            ("docs/guide.md", 1, "store"),
            ("pyproject.toml", 3, "store"),
            ("pyproject.toml", 4, "store"),
            ("tests/test_shop.py", 1, "store"),
            ("tests/test_shop.py", 2, "store"),
        ]
    );
}

#[test]
fn an_edit_that_an_earlier_owner_made_is_kept_and_not_made_twice() {
    let files = [
        ("a/x.go", "package a\n"),
        ("go.mod", "module m/a\n"),
        ("b.txt", "a/x.go\n"),
    ];
    let twice = repaired(("a", "c"), &files, |folder, texts| {
        let (mut edits, _) = paths::edits(folder, texts)?;
        let (again, _) = paths::edits(folder, texts)?;
        merge(&mut edits, again);
        Ok(edits)
    });
    assert_eq!(found(&twice), [("b.txt", 1, "c/x.go")]);
}

#[test]
fn a_path_joined_from_parts_beside_its_file_takes_the_new_name_of_the_folder() {
    let files = [
        (
            "test/render.js",
            "a(path.join(__dirname, 'data', 'user'))\nb(path.join(__dirname, \"..\", 'data'))\nc(path.join(root, 'data'))\nd(['x', 'data'])\ne(path.join(__dirname, '/data'))\nf(path.resolve(__dirname, '/data'))\n",
        ),
        (
            "tools/read.py",
            "HERE = Path(__file__).resolve().parent.parent / \"test\" / \"data\" / \"a\"\n",
        ),
    ];
    let mut left = Vec::new();
    let edits = repaired(("test/data", "test/samples"), &files, |folder, texts| {
        let (edits, not_followed) = joined::edits(folder, texts)?;
        left = not_followed;
        Ok(edits)
    });
    assert_eq!(
        found(&edits),
        [
            ("test/render.js", 1, "samples"),
            ("test/render.js", 5, "samples"),
            ("tools/read.py", 1, "samples")
        ]
    );
    let [code_contract::Gap::NoVerdict { at, .. }] = &left[..] else {
        panic!("one file holds a path that is not followed: {left:?}");
    };
    assert_eq!(at.iter().map(|at| at.line.get()).collect::<Vec<_>>(), [3]);
}
