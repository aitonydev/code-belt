use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use ait_core::Outcome;
use code_contract::{Definition, FindAnswer, FindOutcome, Gap, Position, WorkspacePath};

use crate::question::Ending;
use crate::{Admission, Code, SessionPolicy};

fn position(line: u32, column: u32) -> Position {
    Position { line: NonZeroU32::new(line).expect("fixture line"), column: NonZeroU32::new(column).expect("fixture column") }
}

fn lookup(root: &Path, at: Position) -> Result<FindOutcome, Ending> {
    let code =
        Code::open(&Admission { workspace: root.to_path_buf(), sessions: SessionPolicy::Call }).expect("an admitted fixture");
    code.find_at_vue(
        &WorkspacePath::parse("app.vue").expect("the fixture file"),
        at,
        &|| false,
    )
}

fn assert_definition(root: &Path, query: Position, start: Position, end: Position) {
    let Ok(Outcome::Answered { value: FindAnswer::Place { definitions }, .. }) = lookup(root, query) else {
        panic!("expected an answered definition");
    };
    let [Definition::Workspace { origin, found }] = definitions.as_slice() else {
        panic!("expected one workspace definition, got {definitions:?}");
    };
    assert_eq!(origin.program.name, "tsserver");
    assert_eq!(origin.program.version, "5.9.3");
    let span = &found.declaration.span;
    assert_eq!(span.file().as_str(), "app.vue");
    assert_eq!(span.start(), start);
    assert_eq!(span.end(), end);
}

#[test]
#[ignore = "requires the pinned Vue runner and the disposable Nuxt Movies app.vue fixture"]
fn vue_nuxt_movies_resolves_the_script_binding() {
    let root = PathBuf::from(std::env::var_os("CODE_BELT_TEST_VUE_FIXTURE").expect("an isolated fixture"));
    assert_definition(&root, position(8, 11), position(4, 9), position(4, 15));
}

#[test]
#[ignore = "requires the pinned Vue runner"]
fn vue_script_resolves_shadowing_and_reports_an_unresolved_identifier() {
    let root = tempfile::tempdir().expect("an isolated fixture");
    std::fs::write(
        root.path().join("app.vue"),
        "<!-- 🐇 --><script setup lang='ts'>const total = 1;\nfunction f() { const total = 2; return total; }\nmissing;\n</script>",
    )
    .expect("write the script");
    assert_definition(
        root.path(),
        position(2, 40),
        position(2, 22),
        position(2, 27),
    );
    let Ok(Outcome::Incomplete { value: FindAnswer::Place { definitions }, coverage }) = lookup(root.path(), position(3, 1))
    else {
        panic!("the unresolved identifier must leave a gap");
    };
    assert_eq!(definitions.len(), 0);
    assert!(matches!(coverage.gaps(), [Gap::NoVerdict { .. }]));
}

#[test]
#[ignore = "requires CODE_BELT_VUE_SERVER_DIR to be unset"]
fn vue_missing_runner_is_unavailable() {
    let root = tempfile::tempdir().expect("an isolated fixture");
    std::fs::write(
        root.path().join("app.vue"),
        "<script setup>const n = 1;\nn;\n</script>",
    )
    .expect("write the script");
    let Err(Ending::Unavailable(missing)) = lookup(root.path(), position(2, 1)) else {
        panic!("a missing runner must be named as unavailable");
    };
    assert!(missing.get_it_with.contains("CODE_BELT_VUE_SERVER_DIR"));
}

#[test]
#[ignore = "requires the pinned Vue runner"]
fn vue_lookup_does_not_load_project_plugins() {
    let root = tempfile::tempdir().expect("an isolated fixture");
    let plugin = root.path().join("node_modules/vue-test-canary");
    std::fs::create_dir_all(&plugin).expect("create the local plugin");
    let marker = root.path().join("plugin-ran");
    let plugin_source = format!(
        "require('node:fs').writeFileSync({}, 'loaded'); module.exports = () => ({{ create: info => info.languageService }});",
        serde_json::to_string(&marker).expect("a JSON path")
    );
    for (file, source) in [
        ("app.vue", "<script setup>const n = 1;\nn;\n</script>"),
        (
            "tsconfig.json",
            r#"{"compilerOptions":{"allowJs":true,"plugins":[{"name":"vue-test-canary"}]},"files":["app.vue","component.js"]}"#,
        ),
        ("nuxt.config.ts", "import 'vue-test-canary';"),
        ("component.js", "const n = 1;\nn;"),
        ("node_modules/vue-test-canary/index.js", &plugin_source),
        (
            "node_modules/vue-test-canary/package.json",
            r#"{"name":"vue-test-canary","main":"index.js"}"#,
        ),
    ] {
        std::fs::write(root.path().join(file), source).expect("write the fixture");
    }
    assert_definition(
        root.path(),
        position(2, 1),
        position(1, 21),
        position(1, 22),
    );
    assert!(!marker.exists());
}
