//! The registration of a tool's contract from its Rust types: its operations, values and
//! refinements. Rendering them to the generated files needs the exporters, so it lives in
//! `render` behind the feature `export`; an executable embeds the files and never renders.
use specta::{
    Format, Type, Types,
    datatype::{DataType, NamedDataType, Reference},
};
use std::any::TypeId;
use std::collections::HashMap;

use serde_json::{Map, Value, json};

use crate::Outcome;

#[cfg(feature = "export")]
mod python;
#[cfg(feature = "export")]
mod render;

/// The portable rules of each named definition, by its reference.
pub(crate) type Policies = HashMap<Reference, Vec<crate::Refinement>>;

/// One operation, as the operation list shows it.
#[derive(Debug)]
#[cfg_attr(
    not(feature = "export"),
    expect(
        dead_code,
        reason = "only the rendering of the feature `export` reads what an operation lists"
    )
)]
struct Operation {
    /// Its key in the schema and in a TypeScript caller.
    key: &'static str,
    /// How a person calls it.
    command: &'static str,
    summary: &'static str,
    /// The name of its request type in the schema.
    request: String,
    /// Its request type in this process, for [`ContractBuilder::requests`]; no file holds it.
    request_type: TypeId,
    /// The name of its outcome type in the schema.
    outcome: String,
    outcome_reference: Reference,
    reply: String,
    reply_reference: Reference,
    /// What its declaration says of it, as the list shows it, when it was added with
    /// [`ContractBuilder::op`].
    declared: Map<String, Value>,
}

/// The contract of one tool: its operations, and the schema of every type that they use.
///
/// A contract crate names its tool once and adds one line for each operation. Everything else
/// about the two files is decided here, so the files of every tool have one form.
#[derive(Debug)]
#[cfg_attr(
    not(feature = "export"),
    expect(
        dead_code,
        reason = "only the rendering of the feature `export` reads the registered contract"
    )
)]
pub struct ContractBuilder {
    tool: &'static str,
    name: &'static str,
    crate_name: &'static str,
    operations: Vec<Operation>,
    values: Vec<(&'static str, String)>,
    /// The key of the section that the tool adds to `describe`, and its type.
    description: Option<(&'static str, String)>,
    /// The file of the Python client, and the operations it has a method for.
    python: Option<(&'static str, &'static [&'static str])>,
    input: Types,
    output: Types,
    policies: Policies,
    refinement_faults: Vec<String>,
}

impl ContractBuilder {
    /// Starts the contract of one tool, with no operation.
    ///
    /// `tool` is the name of its executable (`code-belt`). `name` is how a sentence names the tool
    /// (`CodeBelt`). `crate_name` is the contract crate: pass `env!("CARGO_PKG_NAME")`.
    #[must_use]
    pub fn new(tool: &'static str, name: &'static str, crate_name: &'static str) -> Self {
        Self {
            tool,
            name,
            crate_name,
            operations: Vec::new(),
            values: Vec::new(),
            description: None,
            python: None,
            input: Types::default(),
            output: Types::default(),
            policies: Policies::new(),
            refinement_faults: Vec::new(),
        }
    }

    /// Adds one operation. Its request and its outcome join the schema, each under its own name.
    ///
    /// The shared outcome type is generic, so it has no name of its own in the schema. Its form
    /// for this operation is named after the request: `Refs` gives `RefsOutcome`.
    ///
    /// # Panics
    ///
    /// When the key or the request type is already in the contract. The schema holds one entry
    /// for each, so a second one would replace the first without a word.
    #[must_use]
    pub fn operation<Request: Type + 'static, Ending: Type>(
        mut self,
        key: &'static str,
        command: &'static str,
        summary: &'static str,
    ) -> Self {
        let definition = Request::definition(&mut self.input);
        let request = type_name(&self.input, &definition);
        assert!(
            self.operations
                .iter()
                .all(|operation| operation.key != key && operation.request != request),
            "the operation {key}, or its request type {request}, is in the contract already"
        );
        let outcome = format!("{request}Outcome");
        self.input.register_mut::<Request>();
        let ending_type = Ending::definition(&mut self.output);
        let outcome_reference = NamedDataType::new(outcome.clone(), &mut self.output, |_, named| {
            named.ty = Some(ending_type);
        })
        .reference(Vec::new());
        let reply = format!("{request}Reply");
        let reply_type = crate::WireReply::<Ending>::definition(&mut self.output);
        let reply_reference = NamedDataType::new(reply.clone(), &mut self.output, |_, named| {
            named.ty = Some(reply_type);
        })
        .reference(Vec::new());
        self.operations.push(Operation {
            key,
            command,
            summary,
            request,
            request_type: TypeId::of::<Request>(),
            outcome,
            outcome_reference,
            reply,
            reply_reference,
            declared: Map::new(),
        });
        self
    }

    /// Includes a configuration or shared value owned by the same Rust contract, without
    /// inventing an operation. Both directions and all three exporters see the same value.
    #[must_use]
    pub fn value<T: Type>(mut self, key: &'static str) -> Self {
        let dt = T::definition(&mut self.input);
        T::definition(&mut self.output);
        self.values.push((key, type_name(&self.input, &dt)));
        crate::wire::policies(self)
    }

    /// Declares that `describe --json` answers a [`crate::Description`] with one more field, the
    /// section `key`, which holds a `Section`. The generated caller decodes both.
    #[must_use]
    pub fn describes<Section: Type>(mut self, key: &'static str) -> Self {
        self = self
            .value::<crate::Description>("description")
            .value::<Section>("describe");
        let section = self.values.last().map(|(_, name)| name.clone());
        self.description = section.map(|name| (key, name));
        self
    }

    /// Writes a typed Python client beside the TypeScript, as `file`, with a method for each
    /// operation of `keys`.
    #[must_use]
    pub const fn python(mut self, file: &'static str, keys: &'static [&'static str]) -> Self {
        self.python = Some((file, keys));
        self
    }

    /// Retains an established public name of a concrete generic Rust alias. Its wire shape is
    /// still T's derived Serde graph, as for the operation-specific outcome names.
    #[must_use]
    pub fn alias<T: Type>(mut self, name: &'static str) -> Self {
        for types in [&mut self.input, &mut self.output] {
            let dt = T::definition(types);
            NamedDataType::new(name, types, |_, named| named.ty = Some(dt));
        }
        crate::wire::policies(self)
    }

    /// Declares portable rules beside a Rust value's native constructor. Shapes still come
    /// from Type/Serde; these rules contain no transport or operation declaration.
    #[must_use]
    pub fn refine<T: Type>(mut self, rules: &[crate::Refinement]) -> Self {
        let dt = T::definition(&mut self.input);
        T::definition(&mut self.output);
        let DataType::Reference(Reference::Named(reference)) = dt else {
            self.refinement_faults
                .push("a refined contract value must have a name".to_owned());
            return self;
        };
        let Some(named) = self.input.get(&reference) else {
            self.refinement_faults
                .push("Type did not register its named reference".to_owned());
            return self;
        };
        if named.ty.is_none() {
            self.refinement_faults
                .push("a refined contract value must export a named definition".to_owned());
            return self;
        }
        let policies = self
            .policies
            .entry(Reference::Named(reference))
            .or_default();
        for rule in rules {
            if !policies.contains(rule) {
                policies.push(rule.clone());
            }
        }
        self
    }

    pub(crate) fn refine_if_present<T: Type>(self, rules: &[crate::Refinement]) -> Self {
        let mut probe = Types::default();
        let dt = T::definition(&mut probe);
        let DataType::Reference(Reference::Named(reference)) = dt else {
            return self;
        };
        if self.input.get(&reference).is_some() || self.output.get(&reference).is_some() {
            self.refine::<T>(rules)
        } else {
            self
        }
    }

    /// Adds the operation that `O` declares. Its question is its summary, and the list
    /// gains its effect, its three properties, whether it plans first, and its endings.
    ///
    /// # Panics
    ///
    /// When the declaration contradicts itself ([`crate::declaration_faults`]), or as
    /// [`ContractBuilder::operation`] does.
    #[must_use]
    pub fn op<O: crate::Operation + 'static>(self) -> Self {
        let faults = crate::declaration_faults::<O>();
        assert!(faults.is_empty(), "{}", faults.join("; "));
        let mut contract = self.operation::<O, Outcome<O::Answer, O::Gap, O::Refusal>>(O::KEY, O::COMMAND, O::QUESTION);
        if let Some(last) = contract.operations.last_mut() {
            contract.policies.insert(
                last.outcome_reference.clone(),
                vec![crate::Refinement {
                    path: &["coverage", "gaps"],
                    rules: &[crate::Rule::MinItems(crate::Partial::<()>::MIN_GAPS)],
                }],
            );
            contract.policies.insert(
                last.reply_reference.clone(),
                vec![crate::Refinement {
                    path: &["result", "coverage", "gaps"],
                    rules: &[crate::Rule::MinItems(crate::Partial::<()>::MIN_GAPS)],
                }],
            );
            let endings: Vec<&str> = O::ENDINGS.iter().map(|kind| kind.as_str()).collect();
            let properties = O::PROPERTIES;
            let declared = json!({
                "effect": properties.effect(),
                "destructive": properties.is_destructive(),
                "idempotent": properties.is_idempotent(),
                "openWorld": properties.is_open_world(),
                "previewed": properties.is_previewed(),
                "endings": endings,
            });
            if let Value::Object(mut fields) = declared {
                if !O::HOST_OPTIONS.is_empty() {
                    fields.insert("hostOptions".to_owned(), json!(O::HOST_OPTIONS));
                }
                fields.extend((!O::INCOMPLETE_PART_ENDINGS.is_empty()).then(|| {
                    let codes: Vec<_> = std::iter::once(crate::OutcomeKind::Incomplete)
                        .chain(O::INCOMPLETE_PART_ENDINGS.iter().copied())
                        .map(crate::exit_code)
                        .collect();
                    ("exitCodes".to_owned(), json!({"incomplete": codes}))
                }));
                last.declared = fields;
            }
        }
        crate::wire::policies(O::refine(contract))
    }

    /// The key of each operation and the Rust type of its request, in the order of the contract.
    ///
    /// The host binds each operation to exactly that type, so a binding of another type with the
    /// same key is a fault. A `TypeId` holds only inside this process: no file and no wire holds
    /// it.
    pub fn requests(&self) -> impl Iterator<Item = (&'static str, TypeId)> + '_ {
        self.operations
            .iter()
            .map(|operation| (operation.key, operation.request_type))
    }
}

/// The name that a named root has in its schema, after Serde has renamed it.
#[expect(
    clippy::expect_used,
    clippy::panic,
    reason = "operation requests and catalog values must have a named Rust Type; checked during declaration"
)]
fn type_name(types: &Types, dt: &DataType) -> String {
    let phased = Format::map_types(&specta_serde::PhasesFormat, types).expect("valid Serde declaration");
    let DataType::Reference(Reference::Named(reference)) = dt else {
        panic!("a contract root must be named")
    };
    phased
        .get(reference)
        .expect("Type registers its root")
        .name
        .to_string()
}
