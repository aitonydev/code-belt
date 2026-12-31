//! The part of a tool's `rpc.ts` that decodes `describe --json`: the type of its answer and the
//! schemas that read it, when the contract declares that the tool adds a section of its own.
use serde_json::Value;

/// The section that a contract adds to `describe`, read from the operation list.
pub(super) struct Section<'a> {
    key: &'a str,
    type_name: &'a str,
}

impl<'a> Section<'a> {
    pub(super) fn read(operations: &'a Value) -> Option<Self> {
        let declared = operations.get("description")?;
        Some(Self { key: declared.get("section")?.as_str()?, type_name: declared.get("type")?.as_str()? })
    }

    /// The types and schemas that `rpc.ts` imports for it.
    pub(super) fn imports(&self) -> [String; 4] {
        [
            "Description".to_owned(),
            self.type_name.to_owned(),
            "DescriptionSchema".to_owned(),
            format!("{}Schema", self.type_name),
        ]
    }

    /// The type of the whole answer: the fields of the host, and the section.
    pub(super) fn alias(&self, pascal: &str) -> String {
        format!(
            "\n/** What `describe --json` answers: the fields of the host, and the section `{key}`. */\nexport type {pascal}Description = Description & {{ readonly {key}: {ty} }};\n",
            key = self.key,
            ty = self.type_name
        )
    }

    /// The entry of the tool table that tells a caller how to decode it.
    pub(super) fn entry(&self) -> String {
        format!(
            "  description: {{ section: \"{}\", reply: DescriptionSchema, schema: {}Schema }},\n",
            self.key, self.type_name
        )
    }
}
