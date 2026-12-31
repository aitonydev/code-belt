//! Optional installs for a standalone Code Belt source release. The tool itself
//! never downloads providers while answering questions.

use ait_core::program::{Platform, ToolPin, pins};
use ait_process::program::Store;
use ait_release::{BASEDPYRIGHT, Https, install_package};
use std::process::ExitCode;

const HELP: &str = "Usage: code-belt-setup [python] [fallow] [code-node]\n  python     the Python language server basedpyright and the Node that runs it\n  fallow     what says that nothing uses a JavaScript or TypeScript declaration\n  code-node  the Node that runs the optional servers\nNo selection downloads nothing.";

#[derive(Debug, Default, PartialEq)]
struct Selection {
    programs: Vec<&'static ToolPin>,
    python: bool,
}

fn selection(arguments: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Selection, String> {
    let mut selected = Selection::default();
    for name in arguments {
        let name = name.to_str().ok_or(HELP)?;
        selected.python |= name == "python";
        let program = match name {
            "python" => "code-node",
            "fallow" | "code-node" => name,
            _ => return Err(HELP.to_owned()),
        };
        let pin = pins()
            .iter()
            .find(|pin| pin.name().as_str() == program)
            .ok_or_else(|| format!("the release catalogue has no {program} pin"))?;
        if !selected.programs.contains(&pin) {
            selected.programs.push(pin);
        }
    }
    Ok(selected)
}

fn install(selected: &Selection) -> Result<(), String> {
    let platform = Platform::current().ok_or("no verified program release for this platform")?;
    let store = Store::default_location().ok_or("set HOME or XDG_DATA_HOME to select the program store")?;
    for pin in &selected.programs {
        let program = ait_release::install(&store, pin, platform, &Https)
            .map_err(|error| format!("installation failed for {}: {error:?}", pin.name().as_str()))?;
        report(
            program.fetched,
            program.name.as_str(),
            &program.version,
            &program.path,
        );
    }
    if selected.python {
        let (place, fetched) = install_package(&store, &BASEDPYRIGHT, &Https)
            .map_err(|error| format!("installation failed for {}: {error}", BASEDPYRIGHT.name))?;
        report(
            fetched,
            BASEDPYRIGHT.name,
            BASEDPYRIGHT.version,
            &place.to_string_lossy(),
        );
    }
    Ok(())
}

fn report(fetched: bool, name: &str, version: &str, place: &str) {
    let action = if fetched { "installed" } else { "found" };
    println!("{action} {name} {version} at {place}");
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match selection(args).and_then(|selected| install(&selected)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_explicit_deduplicated_and_validated_before_fetching() {
        assert_eq!(selection([]), Ok(Selection::default()));
        let chosen = |names: &[&str]| selection(names.iter().map(std::ffi::OsString::from));
        let named = |chosen: &Selection| -> Vec<_> {
            chosen
                .programs
                .iter()
                .map(|pin| pin.name().as_str().to_owned())
                .collect()
        };
        let both = chosen(&["code-node", "fallow", "code-node"]).expect("two programs");
        assert_eq!(named(&both), ["code-node", "fallow"]);
        assert!(!both.python);
        let python = chosen(&["python"]).expect("the Python server and its runtime");
        assert_eq!(named(&python), ["code-node"]);
        assert!(python.python);
        assert!(chosen(&["fallow", "cargo-nextest"]).is_err());
    }
}
