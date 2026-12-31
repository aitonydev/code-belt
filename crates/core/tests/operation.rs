//! The declaration of an operation is refused when it contradicts itself.
use ait_core::{Effect, Effected, Operation, OutcomeKind, Properties, declaration_faults};
use serde::Deserialize;
use specta::Type;

/// Declares a request type with the given properties, so each case below differs from a sound
/// declaration in exactly one property.
macro_rules! declare {
    ($name:ident, $key:literal, $command:literal, $properties:expr, $endings:expr) => {
        #[derive(Deserialize, Type)]
        struct $name;
        impl Operation for $name {
            const KEY: &'static str = $key;
            const COMMAND: &'static str = $command;
            const QUESTION: &'static str = "Which places name this symbol?";
            const PROPERTIES: Properties = $properties;
            const ENDINGS: &'static [OutcomeKind] = $endings;
            type Answer = u32;
            type Gap = String;
            type Refusal = String;
        }
    };
}

const ANSWERED_OR_REFUSED: &[OutcomeKind] = &[OutcomeKind::Answered, OutcomeKind::Refused];
const SPENDS: Properties = Properties::of(Effect::Spend).idempotent();

declare!(
    Sound,
    "refs",
    "code-belt refs",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    SoundTwoWords,
    "query-sessions",
    "transcript query sessions",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    SoundFlatKebab,
    "adopt-legacy",
    "tool adopt-legacy",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    SoundLastWord,
    "rename",
    "code-belt change rename",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    KeyInsideAWord,
    "install",
    "gates reinstall",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    KeyPartOfAKebabWord,
    "legacy",
    "tool adopt-legacy",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    KeyWithAnUnderscore,
    "adopt_legacy",
    "tool adopt-legacy",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    ReadDestroys,
    "refs",
    "code-belt refs",
    Properties::READ.destructive(),
    ANSWERED_OR_REFUSED
);
declare!(
    ReadPlans,
    "refs",
    "code-belt refs",
    Properties::READ.previewed(),
    ANSWERED_OR_REFUSED
);
declare!(
    SpendsAtHome,
    "ask",
    "system-one ask",
    SPENDS,
    ANSWERED_OR_REFUSED
);
declare!(NoEnding, "refs", "code-belt refs", Properties::READ, &[]);
declare!(
    EndingTwice,
    "refs",
    "code-belt refs",
    Properties::READ,
    &[OutcomeKind::Answered, OutcomeKind::Answered]
);
declare!(
    WrongKey,
    "refs",
    "code-belt uses",
    Properties::READ,
    ANSWERED_OR_REFUSED
);
declare!(
    SpendsAbroad,
    "ask",
    "system-one ask",
    SPENDS.open_world(),
    ANSWERED_OR_REFUSED
);

#[test]
fn each_property_is_read_back_as_it_was_declared() {
    let read = Properties::READ;
    let rename = Properties::of(Effect::LocalWrite).destructive().previewed();
    let observed = [
        (
            read.effect(),
            read.is_destructive(),
            read.is_idempotent(),
            read.is_open_world(),
            read.is_previewed(),
        ),
        (
            rename.effect(),
            rename.is_destructive(),
            rename.is_idempotent(),
            rename.is_open_world(),
            rename.is_previewed(),
        ),
        (
            SPENDS.open_world().effect(),
            false,
            true,
            SPENDS.open_world().is_open_world(),
            false,
        ),
    ];
    assert_eq!(
        observed,
        [
            (Effect::Read, false, true, false, false),
            (Effect::LocalWrite, true, false, false, true),
            (Effect::Spend, false, true, true, false),
        ]
    );
}

#[test]
fn a_sound_declaration_has_no_fault() {
    assert_eq!(declaration_faults::<Sound>(), Vec::<String>::new());
    assert_eq!(declaration_faults::<SoundTwoWords>(), Vec::<String>::new());
    assert_eq!(declaration_faults::<SpendsAbroad>(), Vec::<String>::new());
}

/// A command ends with its key when its last words after the tool's name, joined with `-`, are
/// the key: a flat kebab command (`tool adopt-legacy`), a nested one and a
/// last word alone all do. A key that is only part of a word does not.
#[test]
fn a_key_is_the_last_words_of_its_command() {
    let observed = [
        ("flat kebab", declaration_faults::<SoundFlatKebab>()),
        ("nested", declaration_faults::<SoundTwoWords>()),
        ("last word", declaration_faults::<SoundLastWord>()),
        ("inside a word", declaration_faults::<KeyInsideAWord>()),
        (
            "part of a kebab word",
            declaration_faults::<KeyPartOfAKebabWord>(),
        ),
        ("underscore", declaration_faults::<KeyWithAnUnderscore>()),
    ];
    let refused = |text: &str| vec![text.to_owned()];
    assert_eq!(
        observed,
        [
            ("flat kebab", Vec::new()),
            ("nested", Vec::new()),
            ("last word", Vec::new()),
            (
                "inside a word",
                refused("gates reinstall does not end with its key install")
            ),
            (
                "part of a kebab word",
                refused("tool adopt-legacy does not end with its key legacy")
            ),
            (
                "underscore",
                refused("tool adopt-legacy does not end with its key adopt_legacy")
            ),
        ]
    );
}

#[test]
fn each_contradiction_is_named() {
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("read destroys", declaration_faults::<ReadDestroys>()),
        ("read plans", declaration_faults::<ReadPlans>()),
        ("spends at home", declaration_faults::<SpendsAtHome>()),
        ("no ending", declaration_faults::<NoEnding>()),
        ("ending twice", declaration_faults::<EndingTwice>()),
        ("wrong key", declaration_faults::<WrongKey>()),
    ];
    let expected: Vec<(&str, Vec<String>)> = vec![
        (
            "read destroys",
            vec!["code-belt refs reads only, so it cannot be destructive".into()],
        ),
        (
            "read plans",
            vec!["code-belt refs reads only, so it has nothing to plan before applying".into()],
        ),
        (
            "spends at home",
            vec!["system-one ask spends, so it reaches beyond its admitted roots".into()],
        ),
        (
            "no ending",
            vec!["code-belt refs declares no ending".into()],
        ),
        (
            "ending twice",
            vec!["code-belt refs declares the ending answered twice".into()],
        ),
        (
            "wrong key",
            vec!["code-belt uses does not end with its key refs".into()],
        ),
    ];
    assert_eq!(cases, expected);
}

#[test]
fn a_planned_answer_and_an_applied_one_differ_on_the_wire() {
    let planned: Effected<Vec<&str>, u32> = Effected::Planned { plan: vec!["write .git/hooks/pre-commit"] };
    let applied: Effected<Vec<&str>, u32> = Effected::Applied { done: 1 };
    assert_eq!(
        serde_json::to_value(&planned).unwrap_or_default(),
        serde_json::json!({"effected": "planned", "plan": ["write .git/hooks/pre-commit"]})
    );
    assert_eq!(
        serde_json::to_value(&applied).unwrap_or_default(),
        serde_json::json!({"effected": "applied", "done": 1})
    );
}

#[test]
fn the_operation_list_carries_what_the_declaration_says() {
    let contract = ait_core::ContractBuilder::new("code", "Code", "code-contract").op::<Sound>();
    let mut list: serde_json::Value = serde_json::from_str(&contract.operations()).unwrap();
    for key in ["identity", "protocol", "exitCodes"] {
        list.as_object_mut().unwrap().remove(key);
    }
    assert_eq!(
        list,
        serde_json::json!({
            "tool": "code",
            "operations": [{
                "key": "refs",
                "command": "code-belt refs",
                "summary": "Which places name this symbol?",
                "request": "Sound",
                "outcome": "SoundOutcome",
                "reply": "SoundReply",
                "effect": "read",
                "destructive": false,
                "idempotent": true,
                "openWorld": false,
                "previewed": false,
                "endings": ["answered", "refused"],
            }],
        })
    );
}

#[test]
#[should_panic(expected = "code-belt refs reads only, so it cannot be destructive")]
fn a_contract_refuses_a_declaration_that_contradicts_itself() {
    let _ = ait_core::ContractBuilder::new("code", "Code", "code-contract").op::<ReadDestroys>();
}
