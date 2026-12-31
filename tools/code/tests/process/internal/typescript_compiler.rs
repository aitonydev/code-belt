use super::{Compiler, released};

/// A project that installs its own compiler needs none on the PATH.
#[test]
fn the_compiler_that_the_project_installs_is_the_released_one() {
    let project = tempfile::tempdir().expect("a folder");
    let bin = project.path().join("node_modules/.bin");
    std::fs::create_dir_all(&bin).expect("the folder of programs");
    std::fs::write(bin.join("tsc"), "").expect("the program");
    let released = released(project.path());
    let compiler = Compiler::from_availability(false, released.clone());
    assert_eq!(released.as_deref(), bin.join("tsc").to_str());
    assert_eq!(Some(compiler.program()), released.as_deref());
}
