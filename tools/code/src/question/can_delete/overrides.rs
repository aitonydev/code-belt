//! Ruby calls a method by its name through channels that no reference shows, so a method with no
//! reference may still run:
//! - a gem of the bundle, or Ruby's own library, defines the name, and the project's method may
//!   override it and be called from there (Action View calls a helper's `token_tag`, `URI` calls
//!   `check_host`, Active Record reads `table_name_prefix`);
//! - Ruby's core defines the name as a protocol that Ruby calls implicitly (`to_s`, `each`,
//!   `deconstruct_keys` for pattern matching, `as_json` once `json` is loaded);
//! - another file, or the method's own file, spells the name in a symbol, a string or a pattern
//!   (`send(:name)`, `before_action :name`, a `RuboCop` `NodePattern`), or in a view no provider reads.
//!
//! ruby-lsp leaves dependencies out of its workspace symbols, so the bundle names its gems, Ruby
//! names its library folder and core methods, and their sources say what they define.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;

use code_contract::{Gap, WorkspacePath};

use super::by_name::{self, Input};
use crate::graph::process;
use crate::session::NoAnswer;
use crate::{Code, workspace};

/// The variables that Ruby and Bundler read to find the project's Ruby and gems.
const RUBY_ENVIRONMENT: [&str; 4] = ["PATH", "HOME", "GEM_HOME", "GEM_PATH"];

/// Prints Ruby's library folder, then the name of every method that its loaded modules define.
const RUBY_METHODS: &str = r#"puts RbConfig::CONFIG["rubylibdir"]
names = {}
ObjectSpace.each_object(Module) { |m| (m.instance_methods(false) + m.private_instance_methods(false)).each { |n| names[n] = true } rescue nil }
puts names.keys"#;

/// Why a file that spells a Ruby method's name may call it.
const RUBY_CALLS: &str = "the name by which Ruby may call the method from a symbol, a string or a file that no provider reads";

impl Code {
    /// A gap for each channel by which Ruby may call the target with no reference.
    pub(super) fn overridden(
        &self,
        value: &super::ImplicitUses<'_>,
        file: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Vec<Gap> {
        let Some(name) = value.name.parts().last().cloned() else {
            return Vec::new();
        };
        let at = super::declared_in(value, file);
        let gap = |reason: String| crate::answer::no_verdict(file.clone(), at.clone(), reason);
        let again = workspace::text(&self.workspace, file);
        let mut gaps: Vec<Gap> = callers(&self.workspace, &name, stop)
            .into_iter()
            .map(gap)
            .collect();
        gaps.extend(own_file(again, &name).map(gap));
        gaps.extend(by_name::spelled_elsewhere(
            &self.workspace,
            file,
            &[name],
            |_| false,
            RUBY_CALLS,
        ));
        gaps
    }
}

fn own_file(text: Result<String, String>, name: &str) -> Option<String> {
    match text {
        Ok(text) if by_name::occurrences(&crate::syntax::ruby_code(&text), name) > 1 => Some(format!(
            "its own file spells {name} again, where a symbol or a string may call it"
        )),
        Ok(_) => None,
        Err(error) => Some(format!("its own file could not be read: {error}")),
    }
}

/// Why code outside the project may call a method of this name, each as the reason of a gap.
fn callers(root: &Path, name: &str, stop: &dyn Fn() -> bool) -> Vec<String> {
    let (library, core) = match ruby_methods(root, stop) {
        Ok(found) => found,
        Err(reason) => {
            return vec![format!(
                "Ruby's own methods could not be listed, so Ruby or a gem may call a method named {name}: {reason}"
            )];
        }
    };
    let mut reasons: Vec<String> = core
        .contains(name)
        .then(|| format!("Ruby's core defines a method named {name}, which Ruby may call implicitly"))
        .into_iter()
        .collect();
    let mut folders = vec![library];
    match gem_folders(root, stop) {
        Ok(gems) => folders.extend(gems),
        Err(reason) => reasons.push(format!(
            "the project's gems could not be listed, so a gem may define a method named {name}: {reason}"
        )),
    }
    for folder in folders {
        reasons.extend(definitions(Path::new(&folder), name));
    }
    reasons
}

/// The output lines of a program that Ruby's environment runs in the project.
fn run(program: &str, args: &[&str], root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
    let environment: BTreeMap<OsString, OsString> = RUBY_ENVIRONMENT
        .iter()
        .filter_map(|key| Some((OsString::from(key), std::env::var_os(key)?)))
        .chain(std::env::vars_os().filter(|(key, _)| key.to_string_lossy().starts_with("BUNDLE_")))
        .collect();
    let args = args.iter().map(OsString::from).collect();
    match process::run(program, args, root, environment, stop) {
        Ok(stdout) => Ok(String::from_utf8_lossy(&stdout)
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()),
        Err(NoAnswer::Stopped) => Err("the question was stopped".to_owned()),
        Err(NoAnswer::Failed(_, detail)) => Err(format!("{program} failed: {}", detail.trim())),
    }
}

/// Ruby's library folder and the names of the methods its core defines.
fn ruby_methods(root: &Path, stop: &dyn Fn() -> bool) -> Result<(String, BTreeSet<String>), String> {
    let mut lines = run("ruby", &["-e", RUBY_METHODS], root, stop)?.into_iter();
    let library = lines.next().ok_or("Ruby printed no library folder")?;
    Ok((library, lines.collect()))
}

/// The folder of each gem of the project's bundle; none without a `Gemfile`.
fn gem_folders(root: &Path, stop: &dyn Fn() -> bool) -> Result<Vec<String>, String> {
    if !root.join("Gemfile").is_file() {
        return Ok(Vec::new());
    }
    let own = root.canonicalize().ok();
    let mut folders = run("bundle", &["list", "--paths"], root, stop)?;
    // A project that is itself a gem lists its own folder: its methods are the target, not callers.
    folders.retain(|folder| Path::new(folder).canonicalize().ok() != own);
    Ok(folders)
}

/// The first definition in this folder, and any inputs that could not be read before it.
fn definitions(folder: &Path, name: &str) -> Vec<String> {
    let mut reasons = Vec::new();
    let ruby = |file: &WorkspacePath| {
        Path::new(file.as_str())
            .extension()
            .is_some_and(|extension| extension == "rb")
    };
    for entry in workspace::entries(folder) {
        match by_name::read_entry(folder, entry, ruby) {
            Input::Text { file, text } => {
                if let Some(line) = text.lines().position(|line| defines(line, name)) {
                    let path = folder.join(file.as_str());
                    reasons.push(format!(
                        "{}:{} defines a method named {name}; this one may override it, and that code may call it by name",
                        path.display(),
                        line + 1
                    ));
                    break;
                }
            }
            Input::NotRead(unread) => reasons.push(unread.in_folder(folder)),
            Input::OutsidePopulation => {}
        }
    }
    reasons
}

/// Whether a line of Ruby defines a method of this name, on the instance or on `self`.
fn defines(line: &str, name: &str) -> bool {
    let Some(rest) = line.trim_start().strip_prefix("def ") else {
        return false;
    };
    let rest = rest.trim_start();
    let rest = rest.strip_prefix("self.").unwrap_or(rest);
    rest.strip_prefix(name)
        .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | '?' | '!' | '=')))
}

#[cfg(test)]
mod tests {
    use super::super::by_name::occurrences;
    use super::defines;

    #[test]
    fn a_line_defines_a_method_only_by_its_whole_name() {
        assert!(defines(
            "      def token_tag(token = nil, form_options: {})",
            "token_tag"
        ));
        assert!(defines("def self.token_tag", "token_tag"));
        assert!(!defines("  def token_tags(x)", "token_tag"));
        assert!(!defines("  def token_tag?", "token_tag"));
        assert!(!defines("  token_tag(x)", "token_tag"));
        assert!(!defines("  # def token_tag", "token_tag"));
    }

    #[test]
    fn a_name_is_counted_only_where_it_is_spelled_whole() {
        let text = "def valid_event_name?(n)\nend\nPATTERN = '(send nil? #valid_event_name? ...)'\n";
        assert_eq!(occurrences(text, "valid_event_name?"), 2);
        assert_eq!(
            occurrences("def keep_node?; keep_node_x; end", "keep_node?"),
            1
        );
        assert_eq!(
            occurrences("before_action :set_book, :set_book_leaf", "set_book"),
            1
        );
    }
}
