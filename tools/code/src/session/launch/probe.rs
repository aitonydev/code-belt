//! Looks for a program without starting it, and reads the version that a program prints.

use serde::Deserialize;

use super::Launch;
use crate::session::NotStarted;

/// Whether `program` is installed: a regular file of that name in a folder of `PATH`, found as
/// a server would be started.
pub(crate) fn installed(program: &str) -> bool {
    !matches!(look(program), Err(NotStarted::Missing))
}

/// Why `program` could not be started, as far as a look at the disk can say.
pub(crate) fn look(program: &str) -> Result<(), NotStarted> {
    let workspace = std::env::current_dir().map_err(|error| NotStarted::Failed(error.to_string()))?;
    Launch::resolve(&workspace, program, &[]).map(drop)
}

/// The version in what a program reports of itself: bare, after a label, or in the build
/// information of a Go program, which gopls sends as JSON.
pub(crate) fn version_token(report: &str) -> Option<String> {
    let built = serde_json::from_str::<GoBuild>(report).ok();
    let report = built
        .as_ref()
        .map_or(report, |build| build.main.version.as_str());
    // A banner names the program, a label or a module path first: `golang.org/x/tools/gopls v0.25.0`,
    // or `go version go1.27.2 linux/amd64`.
    report
        .split_whitespace()
        .map(|word| {
            word.strip_prefix('v')
                .or_else(|| word.strip_prefix("go"))
                .unwrap_or(word)
        })
        .find(|word| word.as_bytes().first().is_some_and(u8::is_ascii_digit))
        .map(|token| ait_core::redact::redact(token).text().to_owned())
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoBuild {
    main: GoModule,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct GoModule {
    version: String,
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_version_token_is_read_from_a_label_or_a_go_release_name() {
        assert_eq!(
            super::version_token("golang.org/x/tools/gopls v0.25.0").as_deref(),
            Some("0.25.0")
        );
        assert_eq!(
            super::version_token("go version go1.27.2 linux/amd64").as_deref(),
            Some("1.27.2")
        );
        assert_eq!(super::version_token("go version unknown"), None);
        let built = r#"{"GoVersion":"go1.27.5","Main":{"Path":"golang.org/x/tools/gopls","Version":"v0.25.0"}}"#;
        assert_eq!(super::version_token(built).as_deref(), Some("0.25.0"));
    }
}
