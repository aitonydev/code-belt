use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::Duration;

use code_contract::WorkspacePath;
use tempfile::TempDir;

use super::MavenFormat;
use crate::Ending;
use crate::change::{Edited, Formatter};

const LAID_OUT: &str = "class A {\n\tint a;\n}\n";
const NOT_LAID_OUT: &str = "class B {\n    int b;\n}\n";
/// What a language server writes: the new member is indented with spaces.
const WRITTEN: &str = "class A {\n\tint a;\n    int added;\n}\n";

fn file(name: &str) -> WorkspacePath {
    WorkspacePath::parse(name).expect("a workspace file")
}

fn pom(artifact: &str) -> String {
    format!("<project><build><plugins><plugin><artifactId>{artifact}</artifactId></plugin></plugins></build></project>\n")
}

fn write(root: &Path, name: &str, text: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().expect("a folder")).expect("the folders");
    fs::write(path, text).expect("a file of the project");
}

/// A project with a module, a build folder and a link out of it, whose wrapper is a stand-in for
/// Maven: it keeps what it was asked and what it saw, turns four spaces into a tab in every Java
/// file of the folder it runs in, and ends with `status`.
fn project(artifact: &str, status: u8) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("a temporary project");
    let root = folder.path().join("project");
    write(&root, "pom.xml", &pom(artifact));
    write(&root, "module/pom.xml", "<project/>\n");
    write(&root, "target/pom.xml", "<project/>\n");
    write(&root, ".mvn/jvm.config", "-Xmx1g\n");
    write(&root, ".editorconfig", "root = true\n");
    write(&root, "src/A.java", LAID_OUT);
    write(&root, "src/B.java", NOT_LAID_OUT);
    write(folder.path(), "outside/pom.xml", "<project/>\n");
    fs::create_dir(root.join("linked")).expect("a folder");
    symlink(
        folder.path().join("outside/pom.xml"),
        root.join("linked/pom.xml"),
    )
    .expect("a link out");
    let seen = folder.path().join("seen").display().to_string();
    let script = format!(
        "#!/bin/sh\n{{ echo \"$@\"; pwd; find . -type f | sort; }} > '{seen}'\nfind . -name '*.java' -exec sed -i.bak 's/^    /\t/' {{}} +\nexit {status}\n"
    );
    write(&root, "mvnw", &script);
    fs::set_permissions(root.join("mvnw"), fs::Permissions::from_mode(0o755)).expect("a program");
    let root = root.canonicalize().expect("the root");
    (folder, root)
}

fn edited() -> Vec<Edited> {
    [
        ("src/A.java", LAID_OUT, WRITTEN),
        ("src/B.java", NOT_LAID_OUT, "class B {\n    int c;\n}\n"),
    ]
    .map(|(name, before, after)| Edited { file: file(name), before: before.to_owned(), after: after.to_owned() })
    .into()
}

/// The answer of a run that was not cancelled.
fn answered<T>(run: Result<T, Ending>) -> T {
    match run {
        Ok(answer) => answer,
        Err(Ending::Cancelled | Ending::Refused(_) | Ending::Unavailable(_)) => {
            panic!("the run of the formatter ended the question")
        }
    }
}

/// The texts that the formatter of `root` gives, with their files.
fn kept(root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<(String, String)>, Ending> {
    let formatter = Formatter::of_java(root).expect("a formatter");
    let kept = formatter.kept(root, edited(), stop)?;
    Ok(kept
        .into_iter()
        .map(|(edited, text)| (edited.file.to_string(), text))
        .collect())
}

/// What the stand-in was asked, the folder it ran in and the files that it saw there.
fn seen(folder: &TempDir) -> (String, PathBuf, Vec<String>) {
    let seen = fs::read_to_string(folder.path().join("seen")).expect("the stand-in ran");
    let mut lines = seen.lines().map(str::to_owned);
    let asked = lines.next().expect("its arguments");
    let ran_in = PathBuf::from(lines.next().expect("its folder"));
    (asked, ran_in, lines.collect())
}

fn text(root: &Path, name: &str) -> String {
    fs::read_to_string(root.join(name)).expect("a file of the project")
}

#[test]
fn spring_javaformat_lays_out_only_a_file_it_had_laid_out_and_on_a_copy() {
    let (folder, root) = project("spring-javaformat-maven-plugin", 0);
    let laid_out = answered(kept(&root, &|| false));
    assert_eq!(
        laid_out,
        [(
            "src/A.java".to_owned(),
            "class A {\n\tint a;\n\tint added;\n}\n".to_owned()
        )]
    );
    let (asked, ran_in, files) = seen(&folder);
    assert_eq!(
        asked,
        "--offline --quiet --batch-mode io.spring.javaformat:spring-javaformat-maven-plugin:apply"
    );
    assert_eq!(
        files,
        [
            "./.editorconfig",
            "./.mvn/jvm.config",
            "./module/pom.xml",
            "./pom.xml",
            "./src/A.java",
            "./src/B.java",
            "./src/CodeBefore0.java",
            "./src/CodeBefore1.java",
        ]
    );
    assert!(
        !ran_in.starts_with(&root) && !ran_in.exists(),
        "{}",
        ran_in.display()
    );
    assert_eq!(
        (text(&root, "src/A.java"), text(&root, "src/B.java")),
        (LAID_OUT.to_owned(), NOT_LAID_OUT.to_owned())
    );
}

#[test]
fn spotless_is_asked_for_by_its_own_goal() {
    let (folder, root) = project("spotless-maven-plugin", 0);
    assert_eq!(answered(kept(&root, &|| false)).len(), 1);
    assert!(
        seen(&folder)
            .0
            .ends_with(" com.diffplug.spotless:spotless-maven-plugin:apply")
    );
}

#[test]
fn a_formatter_that_fails_gives_no_layout_and_leaves_no_folder() {
    let (folder, root) = project("spring-javaformat-maven-plugin", 1);
    assert_eq!(answered(kept(&root, &|| false)), Vec::new());
    let ran_in = seen(&folder).1;
    assert!(!ran_in.exists(), "{}", ran_in.display());
}

#[test]
fn a_cancelled_run_of_the_formatter_ends_the_question() {
    let (_folder, root) = project("spring-javaformat-maven-plugin", 0);
    assert!(matches!(kept(&root, &|| true), Err(Ending::Cancelled)));
}

/// A project whose wrapper starts a child that sleeps, says where it runs and who the child is, and
/// waits for it.
fn hanging() -> (TempDir, PathBuf) {
    let (folder, root) = project("spring-javaformat-maven-plugin", 0);
    let seen = folder.path().join("seen").display().to_string();
    let script = format!("#!/bin/sh\nsleep 30 &\n{{ echo $!; pwd; }} > '{seen}.new'\nmv '{seen}.new' '{seen}'\nwait\n");
    fs::write(root.join("mvnw"), script).expect("the wrapper");
    (folder, root)
}

/// Whether the stand-in's child and its copy are both gone.
fn nothing_left(folder: &TempDir) -> bool {
    let (child, ran_in, _) = seen(folder);
    // A killed child that its parent did not reap stays as a zombie until init takes it.
    let running = fs::read_to_string(format!("/proc/{child}/stat")).is_ok_and(|stat| !stat.contains(") Z "));
    !running && !ran_in.exists()
}

#[test]
fn a_cancel_while_the_formatter_runs_ends_its_processes_and_removes_the_copy() {
    let (folder, root) = hanging();
    let started = folder.path().join("seen");
    assert!(matches!(
        kept(&root, &|| started.exists()),
        Err(Ending::Cancelled)
    ));
    assert!(nothing_left(&folder));
}

#[test]
fn a_formatter_that_passes_its_limit_is_ended_and_gives_no_layout() {
    let (folder, root) = hanging();
    let mut formatter = MavenFormat::of(&root).expect("a formatter");
    formatter.limit = Duration::from_secs(1);
    let laid_out = answered(Formatter::Maven(formatter).kept(&root, edited(), &|| false));
    assert!(laid_out.is_empty() && nothing_left(&folder));
}

#[test]
fn a_project_whose_pom_names_no_formatter_has_none() {
    let (_folder, root) = project("maven-surefire-plugin", 0);
    assert!(MavenFormat::of(&root).is_none());
}
