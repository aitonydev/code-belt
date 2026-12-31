//! The programs that Code Belt starts, and for each one what it is and the command that installs it.

use ait_core::Missing;

/// The program of the TypeScript language server that Code Belt starts.
pub(crate) const TSRS: &str = crate::provider::TSRS.name;

/// The program of the Rust language server that Code Belt starts.
pub(super) const RUST_ANALYZER: &str = crate::provider::RUST_ANALYZER.name;
pub(crate) const TSC: &str = "tsc";
pub(super) const CARGO: &str = "cargo";

/// The version of `tsrs` that this repository pins in its `package.json`.
const TSRS_PINNED: &str = "7.1.0";

fn tsrs_missing() -> Missing {
    Missing {
        what: "the tsrs TypeScript language server".to_owned(),
        get_it_with: format!("npm install -g {TSRS}@{TSRS_PINNED}, then check it with `tsrs --version`"),
    }
}

/// What a missing program is. Every program of `NEEDS` has a sentence here.
pub(crate) fn missing_program(program: &str) -> Missing {
    if program == TSRS {
        return tsrs_missing();
    }
    INSTALLATIONS
        .iter()
        .find(|(names, _, _)| names.contains(&program))
        .map_or_else(
            || Missing { what: format!("the program {program}"), get_it_with: format!("install {program} and put it on PATH") },
            |(_, what, install)| Missing { what: (*what).to_owned(), get_it_with: (*install).to_owned() },
        )
}

const INSTALLATIONS: [(&[&str], &str, &str); 14] = [
    (
        &[TSC],
        "the tsc TypeScript compiler",
        "npm install --save-dev typescript in the project",
    ),
    (
        &[CARGO],
        "the cargo Rust compiler driver",
        "install rustup from https://rustup.rs, then check it with `cargo --version`",
    ),
    (
        &[RUST_ANALYZER],
        "the rust-analyzer Rust language server",
        "rustup component add rust-analyzer rust-src, then check it with `rust-analyzer --version`",
    ),
    (
        &[
            crate::provider::basedpyright::VERSION_PROGRAM,
            crate::provider::basedpyright::LANGUAGE_SERVER,
        ],
        "the pinned basedpyright 1.40.3 Python language server and Node runtime",
        "Run `./code-belt-setup python` in the folder of the binary release, or `cargo run --locked -p ait-release --example code-belt-setup -- python` in a source checkout. Another copy of that release works too: name its package folder in CODE_BELT_BASEDPYRIGHT_DIR",
    ),
    (
        &[crate::provider::RUFF.name],
        "Ruff, which organizes the imports of Python",
        "uv tool install ruff, or pip install ruff, then check it with `ruff --version`",
    ),
    (
        &["gopls"],
        "the gopls Go language server",
        "go install golang.org/x/tools/gopls@latest, put its folder on PATH, then check it with `gopls version`",
    ),
    (
        &["jdtls"],
        "the Eclipse JDT Java language server",
        "download jdt-language-server-latest.tar.gz from download.eclipse.org/jdtls/snapshots, extract it, put its bin folder on PATH and give it Java 25 through JAVA_HOME",
    ),
    (
        &["ruby-lsp"],
        "the Ruby LSP language server",
        "gem install ruby-lsp, put the gem bin folder on PATH, then check it with `ruby-lsp --version`",
    ),
    (
        &[crate::provider::angular::LANGUAGE_SERVER],
        "the pinned Angular language server and Node runtime",
        "Follow tools/code/config/README.md in the Code Belt source distribution, install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then set CODE_BELT_ANGULAR_SERVER_DIR to the verified bundle's absolute directory",
    ),
    (
        &[crate::provider::svelte::LANGUAGE_SERVER],
        "the pinned Svelte definition server and Node runtime",
        "Follow tools/code/config/README.md in the Code Belt source distribution, install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then set CODE_BELT_SVELTE_SERVER_DIR to the verified bundle's absolute directory",
    ),
    (
        &[crate::provider::vue::LANGUAGE_SERVER],
        "the pinned TypeScript 5.9.3 server and Node runtime for Vue",
        "Install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then set CODE_BELT_VUE_SERVER_DIR to the verified TypeScript 5.9.3 package directory",
    ),
    (
        &[crate::provider::components::LANGUAGE_SERVER],
        "the pinned TypeScript 6.0.3 server with the Vue, Astro and MDX plugins, and the Node runtime",
        "Follow tools/code/config/README.md in the Code Belt source distribution, install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then set CODE_BELT_COMPONENTS_DIR to the verified bundle's absolute directory",
    ),
    (
        &[crate::provider::json::LANGUAGE_SERVER],
        "the pinned vscode-langservers-extracted JSON language server and Node runtime",
        "Install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then npm install --prefix \"$HOME/.cache/code-belt/json\" --ignore-scripts --omit=dev --bin-links=false --save-exact vscode-langservers-extracted@4.10.0, then set CODE_BELT_JSON_SERVER_DIR to that absolute directory",
    ),
    (
        &[crate::provider::yaml::LANGUAGE_SERVER],
        "the pinned YAML language server and Node runtime",
        "Install the Code Belt Node runtime from the binary release directory with `./code-belt-setup code-node`, or from the Code Belt source root with `cargo run --locked -p ait-release --example code-belt-setup -- code-node`, then npm install --prefix \"$HOME/.cache/code-belt/yaml\" --ignore-scripts --omit=dev --bin-links=false --save-exact yaml-language-server@2.0.0, then set CODE_BELT_YAML_SERVER_DIR to that absolute directory",
    ),
];
