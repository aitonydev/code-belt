//! The answer of `describe`, as text and as JSON.
use ait_core::{Description, Effect, Missing, ProtocolVersion, ReadingEntry};
use serde_json::{Value, json};

use super::tool::Tool;
use crate::conclusion::count_noun;

impl Tool {
    /// The answer of `describe`: the operation list, the build, and what is lacking.
    pub(crate) fn describe(&self, json: bool) -> String {
        let lacks: Vec<(&str, Vec<Missing>)> = self
            .declared
            .iter()
            .map(|operation| (operation.key.as_str(), (self.lacks)(&operation.key)))
            .collect();
        if json {
            return crate::call::Call::json_value(self.describe_json(&lacks));
        }
        self.describe_text(&lacks)
    }

    fn describe_json(&self, lacks: &[(&str, Vec<Missing>)]) -> Value {
        let description = Description {
            tool: self.name.clone(),
            version: self.build.line(),
            operations: self.declared.clone(),
            readings: self
                .readings
                .iter()
                .map(|reading| ReadingEntry { command: reading.command.to_owned(), of: reading.of.to_owned() })
                .collect(),
            lacking: lacks
                .iter()
                .map(|(key, missing)| ((*key).to_owned(), missing.clone()))
                .collect(),
            identity: self.identity.clone(),
            protocol: self.identity.as_ref().map(|_| ProtocolVersion::V1),
        };
        let mut value = json!(description);
        if let (Some(section), Some(fields)) = (self.description_section, value.as_object_mut()) {
            fields
                .entry(section.key)
                .or_insert_with(|| (section.read)().0);
        }
        value
    }

    fn describe_text(&self, lacks: &[(&str, Vec<Missing>)]) -> String {
        let missing: usize = lacks.iter().map(|(_, missing)| missing.len()).sum();
        let mut lines = vec![
            format!(
                "{} {}: {} · {} lacking on this machine",
                self.name,
                self.build.line(),
                count_noun(self.declared.len(), "operation"),
                count_noun(missing, "thing"),
            ),
            "each line: command · effect · endings · question".to_owned(),
        ];
        for (operation, (_, lacking)) in self.declared.iter().zip(lacks) {
            lines.push(format!(
                "  {}  {}  {}  {}",
                operation.command,
                operation.effect.map_or("undeclared", Effect::as_str),
                operation.endings.join(", "),
                operation.summary
            ));
            lines.extend(lacking.iter().map(|missing| {
                format!(
                    "    lacks: {}; get it with: {}",
                    missing.what, missing.get_it_with
                )
            }));
        }
        lines.extend(
            self.readings
                .iter()
                .map(|reading| format!("  {}  second reading of {}", reading.command, reading.of)),
        );
        if let Some(section) = self.description_section {
            lines.push((section.read)().1);
        }
        lines.join("\n")
    }
}
