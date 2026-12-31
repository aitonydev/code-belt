use std::any::TypeId;
use std::panic::{AssertUnwindSafe, catch_unwind};

use clap::Command;

use super::binding::{Binding, RESERVED_WORDS, alike, shares_a_name};
use super::definition::Executable;
use crate::Tool;

impl Executable<'_> {
    /// Every fault of this definition, sorted. The command line is built only when its pieces
    /// cannot collide, so clap's own checks never stop the check.
    pub(super) fn faults_of(&self, tool: &Tool, requests: Option<&[(&str, TypeId)]>) -> Vec<String> {
        let mut faults = self.binding_faults(tool);
        faults.extend(
            requests
                .into_iter()
                .flat_map(|declared| self.type_faults(declared)),
        );
        faults.extend(self.word_faults(tool.name()));
        faults.extend(self.option_faults());
        if self.limit.is_none() {
            faults.push("no request limit is set: name the most bytes of a request with request_limit".to_owned());
        }
        if faults.is_empty() {
            let built = catch_unwind(AssertUnwindSafe(|| {
                let mut command = self.command_line(tool);
                command.build();
                crate::grammar::command_faults(&command)
            }));
            faults.extend(built.unwrap_or_else(|payload| {
                vec![format!(
                    "the command line cannot be built: {}",
                    crate::call::panic_message(payload.as_ref())
                )]
            }));
        }
        faults.sort();
        faults.dedup();
        faults
    }

    /// The operations of the contract against the bindings: each bound once, by its key.
    fn binding_faults(&self, tool: &Tool) -> Vec<String> {
        let bound = &self.bindings;
        let mut faults: Vec<String> = tool
            .keys()
            .filter_map(|key| match bound.iter().filter(|b| b.key == key).count() {
                0 => Some(format!("the operation {key} of the contract is not bound")),
                1 => None,
                count => Some(format!("the operation {key} is bound {count} times")),
            })
            .collect();
        faults.extend(
            bound
                .iter()
                .filter(|b| !tool.keys().any(|key| key == b.key))
                .map(|b| {
                    format!(
                        "{} is bound, and the contract has no operation {}",
                        b.command, b.key
                    )
                }),
        );
        faults
    }

    /// The operations of the contract against the bindings by the Rust type of the request: each
    /// bound once, to its own type. Only the types that the contract was built from say it.
    fn type_faults(&self, declared: &[(&str, TypeId)]) -> Vec<String> {
        let bound = &self.bindings;
        let mut faults: Vec<String> = declared
            .iter()
            .filter(|(_, request)| bound.iter().filter(|b| b.request == *request).count() == 0)
            .map(|(key, _)| format!("the operation {key} of the contract is not bound"))
            .collect();
        faults.extend(bound.iter().filter_map(|b| {
            let same_type = declared.iter().any(|(_, request)| *request == b.request);
            let same_key = declared.iter().any(|(key, _)| *key == b.key);
            (!same_type && same_key).then(|| {
                format!(
                    "{} is bound with the request type {}, and the contract declares another for {}",
                    b.command, b.request_name, b.key
                )
            })
        }));
        faults
    }

    /// The words of the commands: each under the name of the tool, none the host's own, none
    /// taken twice, and none both an operation and the noun of another.
    fn word_faults(&self, name: &str) -> Vec<String> {
        let commands: Vec<&str> = self.bindings.iter().map(|bound| bound.command).collect();
        let mut faults = Vec::new();
        for (index, command) in commands.iter().enumerate() {
            let words: Vec<&str> = command.split(' ').collect();
            if words.first() != Some(&name) || words.len() < 2 {
                faults.push(format!(
                    "{command} is not a command of {name}: it starts with the name of the tool and an operation"
                ));
            }
            faults.extend(
                words
                    .iter()
                    .skip(1)
                    .filter(|word| RESERVED_WORDS.contains(word))
                    .map(|word| format!("{command}: the word {word} is the host's own")),
            );
            faults.extend(commands.iter().skip(index + 1).filter_map(|other| {
                let nested = |inner: &str, outer: &str| outer.starts_with(&format!("{inner} "));
                if other == command {
                    Some(format!("{command} is bound twice"))
                } else if nested(command, other) || nested(other, command) {
                    Some(format!(
                        "{command} and {other}: an operation cannot be the noun of another"
                    ))
                } else {
                    None
                }
            }));
        }
        faults
    }

    /// The options of each binding, and the admissions that `serve` takes together: a name that
    /// two kinds of admission both declare is one option, so both declare it alike.
    fn option_faults(&self) -> Vec<String> {
        let kinds: Vec<(&str, Command)> = self
            .admissions()
            .map(|bound| (bound.command, (bound.admission)(Command::new("admission"))))
            .collect();
        let kinds = &kinds;
        let clashes = kinds
            .iter()
            .enumerate()
            .flat_map(|(index, (command, declared))| {
                kinds.iter().take(index).flat_map(move |(earlier, before)| {
                    declared
                        .get_arguments()
                        .filter(move |arg| {
                            before
                                .get_arguments()
                                .any(|other| shares_a_name(arg, other) && !alike(arg, other))
                        })
                        .map(move |arg| {
                            format!(
                                "serve: {} is an admission of {earlier} and of {command}, declared two ways",
                                arg.get_id()
                            )
                        })
                })
            });
        self.bindings
            .iter()
            .flat_map(Binding::option_faults)
            .chain(clashes)
            .collect()
    }
}
