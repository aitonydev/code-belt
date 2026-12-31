//! The files that Rails reaches by its conventions, with no reference in Ruby: a route names a
//! controller by a string (`resources :books` reaches `BooksController`), every helper is
//! included in every view (`config.action_controller.include_all_helpers`, on by default), an
//! Action Cable client names its channel by a string, and a mailbox route names its mailbox by a
//! symbol. Each declaration of such a file may be reached that way, but for the private and
//! protected methods outside the helpers: a route or a name calls a public method only.

use code_contract::{EvidenceSource, FrameworkUse, Origin, Provider, WorkspacePath};
use std::path::Path;

/// The folders whose files Rails reaches by convention.
const REACHED: [&str; 4] = [
    "app/controllers/",
    "app/helpers/",
    "app/channels/",
    "app/mailboxes/",
];

/// The uses that Rails makes of `files`, when the workspace is a Rails application: its
/// `Gemfile.lock` locks the gem `rails`, whose version names the convention source.
pub(super) fn uses<'a>(root: &Path, files: impl IntoIterator<Item = &'a WorkspacePath>) -> Vec<FrameworkUse> {
    // A workspace without a lock file that Code Belt can read is not judged as a Rails application.
    let lock = std::fs::read_to_string(root.join("Gemfile.lock")).unwrap_or_default();
    let Some(version) = locked_version(&lock) else {
        return Vec::new();
    };
    let origin = Origin {
        source: EvidenceSource::ConventionSource,
        program: Provider { name: "rails".to_owned(), version: version.to_owned() },
    };
    files
        .into_iter()
        .filter(|file| {
            REACHED
                .iter()
                .any(|folder| file.as_str().starts_with(folder))
        })
        .map(|file| FrameworkUse { framework: "rails".to_owned(), file: file.clone(), origin: origin.clone() })
        .collect()
}

/// Whether the use that a convention makes of a file reaches the method at `at` of its text.
pub(crate) fn reaches(used: &FrameworkUse, text: &str, at: usize) -> bool {
    // A view calls what it includes, so it reaches a private method of a helper too.
    let called_from_outside = used.framework == "rails" && !used.file.as_str().starts_with("app/helpers/");
    !(called_from_outside && crate::syntax::hidden_method(text, at))
}

/// The version of `rails` in the specs of a lock file: the line `    rails (8.1.0)`.
fn locked_version(lock: &str) -> Option<&str> {
    lock.lines()
        .find_map(|line| line.strip_prefix("    rails ("))
        .and_then(|rest| rest.strip_suffix(')'))
}

#[cfg(test)]
mod tests {
    use super::{locked_version, reaches};
    use code_contract::{EvidenceSource, FrameworkUse, Origin, Provider, WorkspacePath};

    #[test]
    fn a_route_reaches_a_public_method_and_a_view_reaches_every_method_of_a_helper() {
        let text = "class BooksController\n  def show\n  end\n\n  private\n\n  def set_book\n  end\n\n  public\n\n  def edit\n  end\n\n  private def set_leaf\n  end\n\n  def destroy\n  end\n\n  def token\n  end\n  protected :token\n\n  class Page\n    def title\n    end\n  end\nend\n";
        let reached = |path: &str, name: &str| {
            let file = WorkspacePath::parse(path).expect("a path");
            let program = Provider { name: "rails".to_owned(), version: "8.1.0".to_owned() };
            let origin = Origin { source: EvidenceSource::ConventionSource, program };
            let used = FrameworkUse { framework: "rails".to_owned(), file, origin };
            let at = text.find(&format!("def {name}\n")).expect("the method") + "def ".len();
            reaches(&used, text, at)
        };
        let controller = |name: &str| reached("app/controllers/books_controller.rb", name);
        let of = [
            "show", "edit", "destroy", "title", "set_book", "set_leaf", "token",
        ];
        assert_eq!(
            of.map(controller),
            [true, true, true, true, false, false, false]
        );
        assert!(reached("app/helpers/books_helper.rb", "set_book"));
    }

    #[test]
    fn the_version_of_rails_is_read_from_its_spec_line_and_not_from_a_gem_that_ends_in_rails() {
        let lock = "GEM\n  specs:\n    turbo-rails (2.0.11)\n      rails (>= 7.1.0)\n    rails (8.2.0.alpha)\n";
        assert_eq!(locked_version(lock), Some("8.2.0.alpha"));
        assert_eq!(
            locked_version("GEM\n  specs:\n    turbo-rails (2.0.11)\n      rails (>= 7.1.0)\n"),
            None
        );
    }
}
