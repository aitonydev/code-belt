//! The words of a check as an answer shows them.

use super::shown;

fn words(check: &str) -> Vec<String> {
    check.split(' ').map(str::to_owned).collect()
}

#[test]
fn a_check_of_a_few_files_is_shown_whole() {
    let check = "tsrs --strict ./a.js ./b.js ./c.js";
    assert_eq!(shown(&words(check)), check);
}

#[test]
fn a_check_of_many_files_names_three_and_counts_the_rest() {
    assert_eq!(
        shown(&words("tsrs --strict ./a.js ./b.js ./c.js ./d.js")),
        "tsrs --strict ./a.js ./b.js ./c.js and 1 more file"
    );
    assert_eq!(
        shown(&words("tsrs ./a.js ./b.js ./c.js ./d.js ./e.js")),
        "tsrs ./a.js ./b.js ./c.js and 2 more files"
    );
}

#[test]
fn a_workspace_gets_as_long_to_load_as_a_check_of_it_gets_to_run() {
    assert_eq!(crate::provider::LOAD_BOUND, super::LIMIT);
}
