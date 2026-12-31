//! The key of one fixture: the expected and observed sites, and the comparison of each symbol.

use super::*;

/// The local name of each reference that has one.
pub(super) fn aliases(value: &Value) -> BTreeMap<String, String> {
    list(&value["references"])
        .iter()
        .filter_map(|reference| {
            Some((
                place(&reference["span"]),
                reference["alias"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

/// The local names that a key holds: `file:line:column=alias`.
fn keyed_aliases(sites: &Value) -> BTreeMap<String, String> {
    list(sites)
        .iter()
        .map(|site| {
            let (place, alias) = text(site)
                .split_once('=')
                .expect("an alias use names its alias");
            (place.to_owned(), alias.to_owned())
        })
        .collect()
}

/// Fails when the answer differs from the key, and names each place that differs.
pub(super) fn assert_as_keyed(target: &str, keyed: &Value, answered: &Value) {
    let findings = ait_test::compare(keyed, answered, &[]);
    assert!(
        findings.is_empty(),
        "{target}: the key (old) and the answer (new) differ:\n{}",
        findings
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
}

pub(super) fn cannot_delete(root: &Path, target: &str) -> Value {
    let answer = outcome(root, "can-delete", target, &[], 1);
    assert_eq!(answer["kind"], "answered", "{target}");
    answer
}

pub(super) fn incomplete(root: &Path, target: &str) -> Value {
    let answer = outcome(root, "can-delete", target, &[], 2);
    assert_eq!(answer["kind"], "incomplete");
    answer
}

pub(super) struct FixtureKey {
    pub(super) key: Value,
    spec: Value,
}

impl FixtureKey {
    pub(super) fn read(fixture: &str) -> Self {
        Self { key: read_json(fixture, "key.json"), spec: read_json(fixture, "spec.json") }
    }

    pub(super) fn target(&self, symbol: &Value) -> String {
        let container = list(&self.spec["symbols"])
            .iter()
            .find(|entry| entry["id"] == symbol["id"])
            .expect("the symbol is in the spec")["container"]
            .as_str();
        let name = container.map_or_else(
            || text(&symbol["name"]).to_owned(),
            |container| format!("{container}.{}", text(&symbol["name"])),
        );
        format!("{}#{name}", text(&symbol["file"]))
    }

    pub(super) fn expected(symbol: &Value) -> Value {
        let references: BTreeSet<_> = keyed(&symbol["references"])
            .union(&keyed(&symbol["aliasUses"]))
            .cloned()
            .collect();
        // An implementation spelled with its own name is not an occurrence of this name.
        let implemented: BTreeSet<_> = list(&symbol["implementations"])
            .iter()
            .map(text)
            .filter(|site| !site.contains('='))
            .collect();
        json!({
            "declarations": keyed(&symbol["declarations"]),
            "declarationOccurrences": keyed(&symbol["declarations"]),
            "references": references, "aliases": keyed_aliases(&symbol["aliasUses"]),
            "relatedDeclarations": implemented,
            "otherSymbols": keyed(&symbol["otherSymbolSameName"]),
            "notReferences": keyed(&symbol["notReferences"]),
            "computedPropertyLimit": true,
        })
    }

    pub(super) fn observed(symbol: &Value, answer: &Value) -> Value {
        let value = &answer["value"];
        // Limit sites can be returned or omitted; compare without them on either side.
        let found: BTreeSet<_> = references(value)
            .difference(&keyed(&symbol["limitSites"]))
            .cloned()
            .collect();
        let other_symbols = others_with(value, "other_symbol");
        let not_references: BTreeSet<_> = others(value)
            .into_iter()
            .filter(|(_, kind)| matches!(kind.as_str(), "other_symbol" | "not_code"))
            .map(|(site, _)| site)
            .collect();
        json!({
            "declarations": list(&value["symbol"]["declarations"]).iter().map(|declaration| place(&declaration["span"])).collect::<BTreeSet<_>>(),
            "declarationOccurrences": others_with(value, "declaration"),
            "references": found, "aliases": aliases(value),
            "relatedDeclarations": others_with(value, "related_declaration"),
            "otherSymbols": keyed(&symbol["otherSymbolSameName"]).intersection(&other_symbols).collect::<BTreeSet<_>>(),
            "notReferences": keyed(&symbol["notReferences"]).intersection(&not_references).collect::<BTreeSet<_>>(),
            "computedPropertyLimit": list(&value["limits"]).contains(&json!("computed_property_name")),
        })
    }
}
