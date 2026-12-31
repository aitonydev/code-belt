use super::cli::*;

#[test]
fn the_options_and_a_request_reach_one_admission_and_one_handler() {
    let options = call(
        &example(),
        &[
            "example", "look", "--name", "mail", "--root", "/srv", "--json",
        ],
        b"",
    );
    let through_options = events();
    let request = call(
        &example(),
        &[
            "example",
            "look",
            "--root",
            "/srv",
            "--request",
            "-",
            "--json",
        ],
        br#"{"name":"mail"}"#,
    );
    let through_request = events();
    let expected = "{\"kind\":\"answered\",\"value\":[\"/srv/mail\"],\"coverage\":{\"population\":1}}";
    assert_eq!((options.exit, options.stdout.as_str()), (0, expected));
    assert_eq!((request.exit, request.stdout.as_str()), (0, expected));
    let order = ["admit Some(\"/srv\")", "look mail under /srv"];
    assert_eq!(through_options, order);
    assert_eq!(through_request, order);
}

#[test]
fn an_admission_refused_or_unavailable_ends_alike_on_both_paths_and_never_reaches_the_handler() {
    for (root, exit, kind) in [(Some("/forbidden"), 3, "refused"), (None, 4, "unavailable")] {
        let mut options = vec!["example", "look", "--name", "mail", "--json"];
        let mut request = vec!["example", "look", "--request", "-", "--json"];
        if let Some(root) = root {
            options.extend(["--root", root]);
            request.extend(["--root", root]);
        }
        let by_options = call(&example(), &options, b"");
        let by_options_events = events();
        let by_request = call(&example(), &request, br#"{"name":"mail"}"#);
        let by_request_events = events();
        assert_eq!(by_options.stdout, by_request.stdout, "{root:?}");
        assert_eq!((by_options.exit, by_request.exit), (exit, exit), "{root:?}");
        let value: serde_json::Value = serde_json::from_str(&by_request.stdout).unwrap();
        assert_eq!(value["kind"], kind);
        let admitted = [format!("admit {:?}", root.map(str::to_owned))];
        assert_eq!(by_options_events, admitted);
        assert_eq!(by_request_events, admitted);
    }
}

#[test]
fn a_request_mixed_with_an_option_of_the_request_ends_64_before_admission() {
    let mixed = call(
        &example(),
        &[
            "example",
            "look",
            "--name",
            "mail",
            "--root",
            "/srv",
            "--request",
            "-",
        ],
        br#"{"name":"mail"}"#,
    );
    assert_eq!((mixed.exit, mixed.stdout.as_str()), (64, ""));
    assert!(
        mixed
            .stderr
            .starts_with("error: unexpected argument '--name' found"),
        "{}",
        mixed.stderr
    );
    assert_eq!(events(), Vec::<String>::new());
    // A field of the admission in the request is an unknown field of the request.
    let smuggled = call(
        &example(),
        &["example", "look", "--request", "-", "--json"],
        br#"{"name":"mail","root":"/forbidden"}"#,
    );
    assert_eq!(smuggled.exit, 64);
    assert!(
        smuggled
            .stdout
            .contains("\"reason\":\"not_a_request_of_this_operation\""),
        "{}",
        smuggled.stdout
    );
    assert_eq!(events(), Vec::<String>::new());
}
