//! A crate whose calls and implementations are known by construction. The key is `key.json`.
pub mod greet;
pub mod shapes;

use greet::welcome as salute;
use shapes::{Circle, Named, Square};

/// The entry: a call, a repeated call, an alias, an associated function, a method, a literal, a
/// call inside a closure, a macro and a call of the standard library.
pub fn run_pipeline(side: u32) -> String {
    let square = Square::new(side);
    let circle = Circle { radius: side };
    let total = shapes::area(side) + square.diagonal();
    let again = shapes::area(total);
    let hello = salute("mill");
    let owned = String::from("x");
    let doubled: Vec<u32> = [1, 2].iter().map(|n| shapes::area(*n)).collect();
    format!("{hello} {owned} {again} {doubled:?} {}", label(&circle))
}

/// Called through a trait object: its callee is the declaration in the trait.
fn label(shape: &dyn Named) -> String {
    shape.name()
}

/// Calls nothing.
pub fn leaf(value: u32) -> u32 {
    value
}
