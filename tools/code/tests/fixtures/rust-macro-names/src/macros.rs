// The macro takes a list of names and declares a type for each one. The names are in the
// invocation in `ids.rs`, not here.
macro_rules! declare_ids {
    ($($name:ident),*) => {
        $(
            pub struct $name(pub u32);
        )*
    };
}
