use super::{Manager, native_beside};

#[test]
fn a_version_manager_is_known_by_the_file_name_its_target_has() {
    use std::path::Path;

    assert_eq!(
        Manager::of(Path::new("/home/u/.local/bin/mise")),
        Some(Manager::Mise)
    );
    assert_eq!(
        Manager::of(Path::new("/home/u/.cargo/bin/rustup")),
        Some(Manager::Rustup)
    );
    assert_eq!(Manager::of(Path::new("/usr/bin/rust-analyzer")), None);
    assert_eq!(
        Manager::of(Path::new("/")),
        None,
        "no file name, no manager"
    );
}

#[test]
fn a_manager_is_asked_where_its_copy_of_the_program_is() {
    assert_eq!(
        Manager::Rustup.question("rust-analyzer"),
        ["which", "rust-analyzer"]
    );
    assert_eq!(
        Manager::Mise.question("rust-analyzer"),
        ["where", "rust-analyzer"]
    );
}

#[cfg(unix)]
#[test]
fn a_relative_folder_of_the_search_path_means_the_folder_of_the_caller() {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};

    use super::search_folders;

    let caller = Path::new("/the/caller");
    // A relative folder, an absolute one, the empty one, and one that goes up.
    assert_eq!(
        search_folders(OsStr::new("tools:/usr/bin::../beside"), Some(caller)),
        [
            PathBuf::from("/the/caller/tools"),
            PathBuf::from("/usr/bin"),
            PathBuf::from("/the/caller"),
            PathBuf::from("/the/caller/../beside"),
        ]
    );
    // With no folder of the caller, a relative folder names nothing and is left out. It is
    // never passed on as it is: in the workspace it would name a folder of the workspace.
    assert_eq!(
        search_folders(OsStr::new("tools:/usr/bin:"), None),
        [PathBuf::from("/usr/bin")]
    );
}

#[test]
fn the_native_program_is_found_beside_the_script_only_when_it_is_the_one_installed() {
    let root = tempfile::tempdir().expect("a temporary folder");
    let modules = std::fs::canonicalize(root.path())
        .expect("the temporary folder")
        .join("node_modules");
    let file = |path: &str| {
        let file = modules.join(path);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        std::fs::write(&file, "").expect("a file");
        file
    };
    // A `tsrs` that is in no package: a program that somebody put on the search path.
    let alone = file("elsewhere/tsrs");
    assert_eq!(native_beside(&alone), None);

    // The package with its script, and the link that a package manager makes.
    file("tsrs/package.json");
    let script = file("tsrs/bin/tsrs");
    std::fs::create_dir_all(modules.join(".bin")).expect("a folder");
    let link = modules.join(".bin/tsrs");
    std::os::unix::fs::symlink("../tsrs/bin/tsrs", &link).expect("a link");
    // No platform is installed.
    assert_eq!(native_beside(&link), None);
    let native = file("@tsrs/linux-x64-gnu/tsrs");
    assert_eq!(native_beside(&link), Some(native.clone()));
    assert_eq!(native_beside(&script), Some(native));
    // Two platforms are installed: the script knows which one fits this machine.
    file("@tsrs/linux-x64-musl/tsrs");
    assert_eq!(native_beside(&link), None);
}

#[test]
fn a_group_of_children_is_reaped_only_when_each_one_is() {
    use crate::session::Settlement;

    assert_eq!(
        Settlement::all(vec![Settlement::Reaped, Settlement::Reaped]),
        Settlement::Reaped
    );
    assert_eq!(Settlement::all(Vec::new()), Settlement::Reaped);
    assert_eq!(
        Settlement::all(vec![
            Settlement::Reaped,
            Settlement::Unsettled("the first".to_owned()),
            Settlement::Unsettled("the second".to_owned()),
        ]),
        Settlement::Unsettled("the first; the second".to_owned())
    );
}

#[test]
fn only_the_cargo_analysis_session_defaults_to_raw_expansions() {
    use std::ffi::OsStr;
    use std::path::Path;
    let mut launch = super::Launch::at("server".into(), &[]);
    let key = OsStr::new("RUSTFMT");
    let inherited = std::env::var_os(key);
    let ordinary = launch.child_command(Path::new("server"), Path::new("workspace"));
    assert_eq!(ordinary.environment.get(key), inherited.as_ref());
    launch.cargo_build_folder = Some("build".into());
    let cargo = launch.child_command(Path::new("server"), Path::new("workspace"));
    assert_eq!(
        cargo.environment.get(key),
        Some(&inherited.unwrap_or_default())
    );
}

#[test]
fn ruby_lsp_alone_is_started_to_answer_without_a_sorbet_server() {
    use std::ffi::OsStr;
    use std::path::Path;
    let mut launch = super::Launch::at("server".into(), &[]);
    launch.settings = super::settings_of("ruby-lsp");
    let ruby = launch.child_command(Path::new("server"), Path::new("workspace"));
    assert_eq!(
        ruby.environment
            .get(OsStr::new("RUBY_LSP_BYPASS_TYPECHECKER")),
        Some(&"1".into())
    );
    assert_eq!(super::settings_of("rust-analyzer"), []);
}
