//! The callee that `lib.rs` imports under another name.
pub fn welcome(name: &str) -> String {
    format!("welcome {name}")
}
