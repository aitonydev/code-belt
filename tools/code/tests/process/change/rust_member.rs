//! A new method name that a value of another type already answers to.

use super::support::call;
use serde_json::Value;

/// Renames `Player.update` to `finish` in `source`, and gives the exit code and the answer.
fn renamed(source: &str) -> (Option<i32>, Value, String) {
    let root = tempfile::tempdir().expect("a workspace");
    let state = tempfile::tempdir().expect("a state folder");
    std::fs::create_dir(root.path().join("src")).expect("the source folder");
    let manifest = "[package]\nname = \"player\"\nversion = \"0.0.0\"\nedition = \"2024\"\n";
    std::fs::write(root.path().join("Cargo.toml"), manifest).expect("the manifest");
    std::fs::write(root.path().join("src/lib.rs"), source).expect("the source");
    let timer = "pub struct Timer;\nimpl Timer { pub fn finish(&self) -> u8 { 1 } }\n";
    std::fs::write(root.path().join("src/timer.rs"), timer).expect("the other type");
    let arguments = [
        "change",
        "rename",
        "src/lib.rs#Player.update",
        "finish",
        "--apply",
        "--json",
    ];
    let output = call(root.path(), state.path(), &arguments, None, &[]);
    let answer = serde_json::from_slice(&output.stdout).expect("one line of JSON");
    let after = std::fs::read_to_string(root.path().join("src/lib.rs")).expect("the source after");
    (output.status.code(), answer, after)
}

/// Two files, so that the type of the value is declared in a file that the rename does not edit.
const TIMER: &str = "mod timer;
pub use timer::Timer;
";

#[test]
fn a_method_takes_a_name_that_only_a_value_of_another_type_reads() {
    let (code, answer, after) = renamed(&format!(
        "{TIMER}pub struct Player {{ pub timer: Timer }}
impl Player {{
    pub fn update(&self) -> u8 {{ self.timer.finish() }}
}}
pub fn play(player: &Player) -> u8 {{ player.update() }}
"
    ));
    assert_eq!(code, Some(0), "{answer}");
    assert_eq!(
        answer["value"]["done"]["verification"]["kind"], "passed",
        "{answer}"
    );
    assert!(
        after.contains("pub fn finish(&self) -> u8 { self.timer.finish() }"),
        "{after}"
    );
    assert!(after.contains("{ player.finish() }"), "{after}");
}

#[test]
fn a_name_that_the_same_type_could_answer_to_stays_taken() {
    let through_a_trait = "pub trait Ends { fn finish(&self) -> u8; }
pub struct Player;
impl Ends for Player { fn finish(&self) -> u8 { 1 } }
impl Player { pub fn update(&self) -> u8 { 2 } }
pub fn play(player: &Player) -> u8 { player.finish() + player.update() }
";
    let through_a_reference = "pub struct Player;
impl Player { pub fn update(&self) -> u8 { 2 } }
pub struct Held(pub Player);
impl std::ops::Deref for Held { type Target = Player; fn deref(&self) -> &Player { &self.0 } }
pub trait Ends { fn finish(&self) -> u8 { 1 } }
impl Ends for Player {}
pub fn play(held: &Held) -> u8 { held.finish() + held.update() }
";
    for source in [through_a_trait, through_a_reference] {
        let (code, answer, after) = renamed(source);
        assert_eq!(code, Some(3), "{answer}");
        assert_eq!(answer["refusal"]["why"]["kind"], "name_taken", "{answer}");
        assert_eq!(after, source);
    }
}
