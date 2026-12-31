//! The contract of one tool as data: its operation list and its schema, as the text of
//! `generated/operations.json` and `generated/schema.json`.
//!
//! An executable embeds the two files its tool committed and reads them at run time
//! ([`Contract::embedded`]); it compiles no exporter. The generator and the freshness test make
//! the same text from the Rust types with a [`ContractBuilder`] (feature `export`).
use std::borrow::Cow;

mod builder;
pub use builder::ContractBuilder;
#[cfg(feature = "export")]
pub(crate) use builder::Policies;

/// The operation list and the schema of one tool.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Contract {
    operations: Cow<'static, str>,
    schema: Cow<'static, str>,
}

impl Contract {
    /// The contract that a tool committed in `generated/`: pass `include_str!` of both files.
    #[must_use]
    pub const fn embedded(operations: &'static str, schema: &'static str) -> Self {
        Self { operations: Cow::Borrowed(operations), schema: Cow::Borrowed(schema) }
    }

    /// The text of `generated/operations.json`.
    #[must_use]
    pub fn operations(&self) -> &str {
        &self.operations
    }

    /// The text of `generated/schema.json`.
    #[must_use]
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// The identity `ait.contract/1:<hash>` that the operation list carries: what a caller names
    /// to be answered only by a build of this contract.
    pub fn identity(&self) -> Result<String, serde_json::Error> {
        #[derive(serde::Deserialize)]
        struct Listed {
            identity: String,
        }
        serde_json::from_str::<Listed>(&self.operations).map(|listed| listed.identity)
    }

    #[cfg(feature = "export")]
    const fn rendered(operations: String, schema: String) -> Self {
        Self { operations: Cow::Owned(operations), schema: Cow::Owned(schema) }
    }
}

/// Embeds the two committed files of the tool that invokes it, from its `generated/` folder (the
/// path is relative to the invoking file), and defines `contract()`, `schema()` and
/// `operations()` over them.
#[macro_export]
macro_rules! embed_contract {
    ($generated:literal) => {
        const OPERATIONS: &str = include_str!(concat!($generated, "/operations.json"));
        const SCHEMA: &str = include_str!(concat!($generated, "/schema.json"));

        /// The contract as the executable serves it: the committed files, read at run time. The
        /// freshness test holds them equal to what `builder` makes.
        #[must_use]
        pub const fn contract() -> $crate::Contract {
            $crate::Contract::embedded(OPERATIONS, SCHEMA)
        }

        /// The text of `generated/schema.json`.
        #[must_use]
        pub const fn schema() -> &'static str {
            SCHEMA
        }

        /// The text of `generated/operations.json`.
        #[must_use]
        pub const fn operations() -> &'static str {
            OPERATIONS
        }
    };
}
