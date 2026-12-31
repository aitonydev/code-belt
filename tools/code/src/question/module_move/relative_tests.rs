use code_contract::WorkspacePath;

fn repaired(file: &str, text: &str, (from, to): (&str, &str)) -> Vec<(u32, u32, String)> {
    let path = |text: &str| WorkspacePath::parse(text).expect("a path");
    let file = path(file);
    let Ok(edits) = super::edits([(&file, text)].into_iter(), (&path(from), &path(to))) else {
        panic!("the text gives edits");
    };
    let places = edits.into_values().flatten();
    places
        .map(|edit| {
            let start = edit.span.start();
            (start.line.get(), start.column.get(), edit.new_text)
        })
        .collect()
}

#[test]
fn a_relative_import_that_leads_through_the_package_takes_its_new_name() {
    let text = "from ._net.base import A\nfrom ._net import B\nfrom ._nets.base import C\nfrom .x._net import D\nfrom web._net.base import E\nfrom . import _net\n";
    assert_eq!(
        repaired("web/client.py", text, ("web/_net", "web/_wire")),
        [(1, 7, "_wire".to_owned()), (2, 7, "_wire".to_owned())],
        "only what leads to the folder, and never an absolute import, which the server repairs"
    );
}

#[test]
fn a_module_is_found_through_its_package_and_from_a_package_above() {
    let text = "from ..web._net.base import A\nfrom .._net.base import B\n";
    assert_eq!(
        repaired(
            "tests/unit/a.py",
            text,
            ("tests/web/_net/base.py", "tests/web/_net/core.py")
        ),
        [(1, 17, "core".to_owned())]
    );
    assert_eq!(
        repaired(
            "web/_net/base.py",
            "from .base import A\n",
            ("web/_net", "web/_wire")
        ),
        [],
        "an import inside the package does not name it"
    );
}
