//! The declaration of one operation, as data.
//!
//! A request type implements [`Operation`] once. Help, the contract files, `describe`, the exit
//! table, the MCP hints and the TypeScript SDK are made from that one declaration, so no surface
//! repeats a sentence or a property of it.
//!
//! The four properties ([`Properties`]) are independent. An effect does not tell whether earlier state can be
//! lost, whether a repeat is safe, or whether the world beyond the admitted roots is touched, so
//! each is declared. [`declaration_faults`] refuses a declaration that contradicts itself.
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::OutcomeKind;

/// What an operation may change.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Type, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Effect {
    /// It changes nothing.
    Read,
    /// It writes only inside the roots its caller admitted.
    LocalWrite,
    /// It changes something outside this machine's admitted roots: a service, another account.
    External,
    /// It costs money or a metered allowance.
    Spend,
}

impl Effect {
    /// The word that the operation list and `describe` write for it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::LocalWrite => "local-write",
            Self::External => "external",
            Self::Spend => "spend",
        }
    }
}

/// What an operation may change, and the three properties that its effect does not tell: whether
/// earlier state can be lost, whether a repeat is safe, and whether it reaches beyond the roots
/// its caller admitted. Also whether it plans before it applies.
///
/// Built from a preset or from [`Properties::of`], then the methods that add a property:
/// `Properties::of(Effect::LocalWrite).destructive().previewed()`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Properties {
    effect: Effect,
    flags: u8,
}

const DESTRUCTIVE: u8 = 1;
const IDEMPOTENT: u8 = 1 << 1;
const OPEN_WORLD: u8 = 1 << 2;
const PREVIEWED: u8 = 1 << 3;

impl Properties {
    /// It reads only, within its admitted roots, and a repeat changes nothing more.
    pub const READ: Self = Self::of(Effect::Read).idempotent();

    /// The given effect, with none of the four properties.
    #[must_use]
    pub const fn of(effect: Effect) -> Self {
        Self { effect, flags: 0 }
    }

    /// It can remove or overwrite what was there before.
    #[must_use]
    pub const fn destructive(self) -> Self {
        self.with(DESTRUCTIVE)
    }

    /// A repeat with the same request changes nothing more.
    #[must_use]
    pub const fn idempotent(self) -> Self {
        self.with(IDEMPOTENT)
    }

    /// It reaches beyond the roots its caller admitted: the network, another service.
    #[must_use]
    pub const fn open_world(self) -> Self {
        self.with(OPEN_WORLD)
    }

    /// It answers with a plan unless it is called with `--apply`. Needs a named consumer.
    #[must_use]
    pub const fn previewed(self) -> Self {
        self.with(PREVIEWED)
    }

    /// What it may change.
    #[must_use]
    pub const fn effect(self) -> Effect {
        self.effect
    }

    /// Whether it can remove or overwrite what was there before.
    #[must_use]
    pub const fn is_destructive(self) -> bool {
        self.flags & DESTRUCTIVE != 0
    }

    /// Whether a repeat with the same request changes nothing more.
    #[must_use]
    pub const fn is_idempotent(self) -> bool {
        self.flags & IDEMPOTENT != 0
    }

    /// Whether it reaches beyond the roots its caller admitted.
    #[must_use]
    pub const fn is_open_world(self) -> bool {
        self.flags & OPEN_WORLD != 0
    }

    /// Whether it answers with a plan unless called with `--apply`.
    #[must_use]
    pub const fn is_previewed(self) -> bool {
        self.flags & PREVIEWED != 0
    }

    const fn with(self, flag: u8) -> Self {
        Self { effect: self.effect, flags: self.flags | flag }
    }
}

/// An option of the command line that is not a field of the request, such as `--sessions kept`. It
/// travels beside `--request -`. The contract declares it so that a generated caller can type it,
/// and the surface checks of the executable hold that the command has it with exactly this kind
/// of value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostOption {
    /// The long name of the option without its dashes: `sessions`.
    pub name: &'static str,
    /// What the option takes.
    pub value: HostValue,
}

/// What a [`HostOption`] takes. The kind says how a caller types the value; it admits nothing:
/// the executable still admits the value it is given, and a request carries none of these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostValue {
    /// One of these words, as the command line spells them.
    Choice(&'static [&'static str]),
    /// A whole number, such as a count of milliseconds.
    Integer,
    /// The path of a file.
    Path,
}

impl HostOption {
    /// An option that takes one of `values`.
    pub const fn choice(name: &'static str, values: &'static [&'static str]) -> Self {
        Self { name, value: HostValue::Choice(values) }
    }

    /// An option that takes a whole number.
    pub const fn integer(name: &'static str) -> Self {
        Self { name, value: HostValue::Integer }
    }

    /// An option that takes the path of a file.
    pub const fn path(name: &'static str) -> Self {
        Self { name, value: HostValue::Path }
    }

    /// The text of `value` as the command line takes it, or why it does not.
    pub fn admits(&self, value: &str) -> bool {
        match self.value {
            HostValue::Choice(values) => values.contains(&value),
            HostValue::Integer => value.parse::<u64>().is_ok(),
            HostValue::Path => !value.is_empty(),
        }
    }
}

/// A choice keeps the form it always had, `{"name", "values"}`; the other kinds name theirs.
impl Serialize for HostOption {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(2))?;
        map.serialize_entry("name", self.name)?;
        match self.value {
            HostValue::Choice(values) => map.serialize_entry("values", values)?,
            HostValue::Integer => map.serialize_entry("kind", "integer")?,
            HostValue::Path => map.serialize_entry("kind", "path")?,
        }
        map.end()
    }
}

/// One operation of a tool, implemented on its request type.
///
/// `ENDINGS` lists the endings that a real call of this operation can reach. `settle` checks, in
/// debug builds, that an outcome stays within them. A batch may also report the exit status
/// of a part, as declared by `INCOMPLETE_PART_ENDINGS`.
pub trait Operation: Type + DeserializeOwned {
    /// Attaches the portable rules declared by the owner of this operation's Rust values.
    /// The host and generator obtain them through the same operation declaration.
    fn refine(contract: crate::ContractBuilder) -> crate::ContractBuilder {
        contract
    }
    /// Its key in the schema and in a TypeScript caller: `refs`.
    const KEY: &'static str;
    /// How a person calls it: `code-belt refs`.
    const COMMAND: &'static str;
    /// The one sentence that the contract, the help and `describe` all show.
    const QUESTION: &'static str;
    /// What it may change, and the three properties its effect does not tell. Most operations
    /// read only: `const PROPERTIES: Properties = Properties::READ;`.
    const PROPERTIES: Properties;
    /// The options of the command line that sit beside the request. Most operations have none.
    const HOST_OPTIONS: &'static [HostOption] = &[];
    /// The endings this operation can reach.
    const ENDINGS: &'static [OutcomeKind];
    /// Part endings whose exit codes an incomplete batch can report in addition to its own.
    const INCOMPLETE_PART_ENDINGS: &'static [OutcomeKind] = &[];
    /// What it answers. [`Effected`] when its properties say it plans first.
    type Answer: Type + Serialize;
    /// One thing it could not judge.
    type Gap: Type + Serialize;
    /// Why it refused.
    type Refusal: Type + Serialize;
}

/// The answer of an operation that plans before it applies.
#[derive(Clone, Debug, Deserialize, Eq, Type, PartialEq, Serialize)]
#[serde(tag = "effected", rename_all = "kebab-case")]
#[specta(inline)]
pub enum Effected<P, D> {
    /// Nothing was changed; this is what `--apply` would do.
    Planned {
        /// The changes that `--apply` would make.
        plan: P,
    },
    /// The changes were made.
    Applied {
        /// What was changed.
        done: D,
    },
}

/// Each way in which the declaration of `O` contradicts itself, in words. Empty when it is sound.
#[must_use]
pub fn declaration_faults<O: Operation>() -> Vec<String> {
    let name = O::COMMAND;
    let mut faults: Vec<String> = property_faults::<O>()
        .into_iter()
        .map(|fault| format!("{name} {fault}"))
        .collect();
    faults.extend(ending_faults::<O>());
    if !ends_with_key(O::COMMAND, O::KEY) {
        faults.push(format!("{name} does not end with its key {}", O::KEY));
    }
    if O::QUESTION.trim().is_empty() {
        faults.push(format!("{name} has no question"));
    }
    faults
}

/// Whether `command` ends with `key`: its last words after the tool's name, joined with `-`, are
/// the key. So a flat kebab command (`code-belt can-delete-many`) and a nested one (`code-belt change rename`)
/// both end with their key, and a key that is only part of a word (`name` of `code-belt change rename`)
/// does not.
fn ends_with_key(command: &str, key: &str) -> bool {
    let words: Vec<&str> = command.split(' ').skip(1).collect();
    !key.is_empty()
        && (0..words.len()).any(|first| {
            words
                .iter()
                .skip(first)
                .copied()
                .collect::<Vec<_>>()
                .join("-")
                == key
        })
}

/// The properties that its effect rules out, or that its effect requires and it lacks.
fn property_faults<O: Operation>() -> Vec<&'static str> {
    let properties = O::PROPERTIES;
    let reads = properties.effect() == Effect::Read;
    [
        (
            reads && properties.is_destructive(),
            "reads only, so it cannot be destructive",
        ),
        (
            reads && properties.is_previewed(),
            "reads only, so it has nothing to plan before applying",
        ),
        (
            properties.effect() == Effect::Spend && !properties.is_open_world(),
            "spends, so it reaches beyond its admitted roots",
        ),
    ]
    .into_iter()
    .filter_map(|(contradicts, fault)| contradicts.then_some(fault))
    .collect()
}

/// No ending, or an ending declared twice.
fn ending_faults<O: Operation>() -> Vec<String> {
    let name = O::COMMAND;
    if O::ENDINGS.is_empty() {
        return vec![format!("{name} declares no ending")];
    }
    O::ENDINGS
        .iter()
        .enumerate()
        .filter(|(index, ending)| {
            O::ENDINGS
                .iter()
                .take(*index)
                .any(|earlier| earlier == *ending)
        })
        .map(|(_, ending)| format!("{name} declares the ending {} twice", ending.as_str()))
        .collect()
}

/// Declares the [`Operation`] of a request type: its key, command, question, properties, the
/// endings it can reach, and the types of its answer, gap and refusal. The request type keeps
/// its own derives and its own docs, and this writes only the implementation of the trait.
///
/// ```ignore
/// declare_operation!(
///     Probe,
///     key: "probe",
///     command: "tool probe",
///     question: "Is the probe answered?",
///     properties: Properties::READ,
///     endings: &[OutcomeKind::Answered, OutcomeKind::Refused],
///     answer: String,
///     gap: String,
///     refusal: String,
/// );
/// ```
#[macro_export]
macro_rules! declare_operation {
    (
        $request:ty,
        key: $key:literal,
        command: $command:literal,
        question: $question:literal,
        properties: $properties:expr,
        endings: $endings:expr,
        answer: $answer:ty,
        gap: $gap:ty,
        refusal: $refusal:ty $(,)?
    ) => {
        impl $crate::Operation for $request {
            const KEY: &'static str = $key;
            const COMMAND: &'static str = $command;
            const QUESTION: &'static str = $question;
            const PROPERTIES: $crate::Properties = $properties;
            const ENDINGS: &'static [$crate::OutcomeKind] = $endings;
            type Answer = $answer;
            type Gap = $gap;
            type Refusal = $refusal;
        }
    };
}

#[cfg(test)]
mod tests {
    use super::{Effect, Operation, Properties};
    use crate::OutcomeKind;
    use serde::Deserialize;
    use specta::Type;

    #[derive(Deserialize, Type)]
    struct Probe {
        #[allow(
            dead_code,
            reason = "the declaration test reads the consts, not the field"
        )]
        name: String,
    }

    declare_operation!(
        Probe,
        key: "probe",
        command: "tool probe",
        question: "Is the probe answered?",
        properties: Properties::of(Effect::LocalWrite).destructive(),
        endings: &[OutcomeKind::Answered, OutcomeKind::Refused],
        answer: String,
        gap: String,
        refusal: String,
    );

    #[test]
    fn declare_operation_writes_each_const_of_the_declaration() {
        assert_eq!(Probe::KEY, "probe");
        assert_eq!(Probe::COMMAND, "tool probe");
        assert_eq!(Probe::QUESTION, "Is the probe answered?");
        assert_eq!(
            Probe::PROPERTIES,
            Properties::of(Effect::LocalWrite).destructive()
        );
        assert_eq!(
            Probe::ENDINGS,
            [OutcomeKind::Answered, OutcomeKind::Refused]
        );
        assert_eq!(super::declaration_faults::<Probe>(), Vec::<String>::new());
    }
}
