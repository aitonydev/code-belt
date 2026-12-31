//! The committed files of `generated/` equal what the Rust types make, the contract holds
//! exactly the public types that this file lists, and numeric fields are explicitly inventoried.

use code_contract::generated;
use serde_json::Value;

use ait_test::{assert_committed, assert_operations, assert_types};

#[path = "generated/numeric_fields.rs"]
mod numeric_fields;
use numeric_fields::NUMERIC_FIELDS;

#[expect(
    clippy::expect_used,
    reason = "a helper of a test states what it expects with a panic, which clippy.toml allows in a test function"
)]
fn schema() -> Value {
    serde_json::from_str(generated::schema()).expect("the schema is JSON")
}

#[test]
fn the_committed_files_are_what_the_rust_types_make() {
    assert_committed(&ait_test::generated_folder(), &generated::builder());
}

/// The public types of the contract, by name. A new type is a new line here, so a type cannot
/// join the contract unseen, and a name that the generator made up cannot join it at all.
#[test]
fn the_contract_holds_exactly_these_types() {
    assert_types(&schema(), &"AnswerBasis Ask AskAnswer AskGap AskOutcome AskPart AskRefusal AskReply BadEdit BatchChange BatchDone BatchEdit BatchFile BatchPlan CallChain CanDeleteAnswer CanDeleteEntry CanDeleteMany CanDeleteManyOutcome CanDeleteManyReply CanDeleteRefusal Capture CaptureName CaptureRequirement ChainEnd ChainLevel ChainLink ChainNode ChangeAction ChangeActionList ChangeActionListAnswer ChangeActionListOutcome ChangeActionListReply ChangeActionOutcome ChangeActionReply ChangeApply ChangeApplyOutcome ChangeApplyReply ChangeBatch ChangeBatchOutcome ChangeBatchReply ChangeDelete ChangeDeleteOutcome ChangeDeleteReply ChangeDone ChangeGap ChangeImports ChangeImportsOutcome ChangeImportsReply ChangeIntent ChangeMove ChangeMoveOutcome ChangeMoveReply ChangePlan ChangeRecover ChangeRecoverOutcome ChangeRecoverReply ChangeRefusal ChangeRename ChangeRenameOutcome ChangeRenameReply ChangeReplace ChangeReplaceOutcome ChangeReplaceReply ChangeRewrite ChangeRewriteFile ChangeRewriteFileOutcome ChangeRewriteFileReply ChangeRewriteOutcome ChangeRewriteReply ChangeSet ChangedDeclaration ClosureCertificate ClosureConfiguration ClosurePartition ClosureVerdict CodeSymbol CompilerRegistration CompilerRegistrationKind Consideration CrossingSource Declaration DeclarationChange DeclarationSources DeclarationUse Definition DescribeAnswer Description DifferingLine Edit EditFault EditRange Effect Effected EffectedReplace EmbeddedColumn EmbeddedName EmbeddedReading EmbeddedRegion EvidenceAvailability EvidenceSource FactSource FileAnswer FileChange FileMode FileOutline FileRole FileTarget Find FindAnswer FindOutcome FindReply FolderEntry FormatReference Found FrameworkUse Freshness Gap GeneratedEvidenceReason GeneratedSubject GeneratedVerdict GeneratorId GitRevision GuidanceState HierarchyKind HierarchyType Holder HostKind HostOptionEntry Imported InlinedDeclaration InlinedMeaning InlinedReference LanguageEvidence LanguageName LeftOut LeftOutReason Limit LineText Lines LinkStatus ListExpectation ListedAction Match MatchAnswer MatchLimit MatchOutcome MatchRefusal MatchReply Matched MentioningFile Mentions Missing ModuleEdge ModuleEdgeKind ModulePath Next NonEmptyEvidenceText OperationEntry Origin OtherOccurrence OutgoingReference Outlined Pattern PlannedFile Position PositiveU32 Probe ProbeAnswer ProbeClass ProbeGap ProbeName ProbeOutcome ProbeReply ProbeRuntime ProbeRuntimeOutcome ProbeRuntimeReply ProbeSite ProtocolError ProtocolErrorReason ProtocolVersion Provider ProviderProfile ProviderSelection ProviderStage ReExportSources ReExported Reach ReachAnswer ReachDepth ReachOutcome ReachReply Reached ReachedVia ReadingEntry Recovered Recovery Reference Refs RefsAnswer RefsOutcome RefsReply RefsValue Refusal ReplaceDone ReplacePlan Replacement RewriteCount RewriteRule Runnable RunnableKind RuntimeAnswer RuntimeComparison RuntimeEnd RuntimeGap RuntimeGapReason RuntimeInput RuntimeLimit RuntimeLocal RuntimeLocalComparison RuntimeLocation RuntimeObservation RuntimeRefusal RuntimeRun RuntimeSide RuntimeSite SchemaFinding SchemaSeverity Selector ServerState ServerStatus SessionGap SessionSettlement SessionStatus SessionStatusAnswer SessionStatusOutcome SessionStatusReply SessionStop SessionStopAnswer SessionStopOutcome SessionStopReply Setup SetupAnswer SetupGuidance SetupLanguage SetupOutcome SetupReply Show ShowAnswer ShowOutcome ShowReply ShownDeclaration ShownSymbol SitePlace SnippetDeclaration SnippetOutline SourceAvailability SourcedDeclaration Span StoppedSession SymbolKind SymbolName SyntaxReason TypeHierarchy Unused UnusedAnswer UnusedDeclaration UnusedFile UnusedOutcome UnusedReply Usage UsedSymbol Uses UsesAnswer UsesOutcome UsesReply UsesValue Verdict Verification Whole WorkspacePath".split_whitespace().collect::<Vec<_>>());
}

#[test]
fn file_mode_is_bounded_to_permission_and_special_bits() {
    let schema = schema();
    assert_eq!(schema["$defs"]["FileMode"]["allOf"][1]["minimum"], 0);
    assert_eq!(schema["$defs"]["FileMode"]["allOf"][1]["maximum"], 0o7777);
}

#[test]
fn each_operation_names_a_request_and_an_outcome_that_the_schema_holds() {
    assert_operations(
        &serde_json::from_str(generated::schema()).unwrap(),
        generated::operations(),
        &[
            "code-belt refs",
            "code-belt can-delete-many",
            "code-belt find",
            "code-belt show",
            "code-belt unused",
            "code-belt change rename",
            "code-belt change move",
            "code-belt change apply",
            "code-belt change recover",
            "code-belt change replace",
            "code-belt change batch",
            "code-belt change rewrite",
            "code-belt change rewrite-file",
            "code-belt change list",
            "code-belt change action",
            "code-belt change imports",
            "code-belt change delete",
            "code-belt uses",
            "code-belt match",
            "code-belt probe",
            "code-belt probe-runtime",
            "code-belt reach",
            "code-belt ask",
            "code-belt session status",
            "code-belt session stop",
            "code-belt setup",
        ],
    );
}

/// Whether a field's derived shape is numeric, following nominal aliases and nullable unions.
fn numeric(value: &Value, document: &Value) -> bool {
    let value = value
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|r| r.strip_prefix("#/$defs/"))
        .map_or(value, |name| ait_test::schema_shape(document, name));
    let scalar = |kind: &Value| ["integer", "number"].iter().any(|name| kind == name);
    let direct = value.get("type").is_some_and(|kind| match kind {
        Value::Array(kinds) => kinds.iter().any(scalar),
        kind => scalar(kind),
    });
    direct
        || ["allOf", "anyOf", "oneOf"]
            .iter()
            .filter_map(|key| value.get(*key).and_then(Value::as_array))
            .flatten()
            .any(|v| numeric(v, document))
}

/// Numeric fields in a type's body; referenced records are inventoried under their own names.
fn numbers(schema: &Value, document: &Value, holder: &str, found: &mut Vec<String>) {
    for (field, value) in schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        if numeric(value, document) {
            found.push(format!("{holder}.{field}"));
        }
    }
    let object_values = schema
        .as_object()
        .into_iter()
        .flat_map(serde_json::Map::values);
    let array_values = schema.as_array().into_iter().flatten();
    for value in object_values.chain(array_values) {
        numbers(value, document, holder, found);
    }
}

/// A count is the length of a list, never a field beside it. So the only
/// numbers of ordinary results describe positions or coverage. Rewrite execution summaries are
/// separately inventoried because final edits coalesce intermediate passes. A new
/// number is a new line here, with the reason why it is not a count of a list of the same value.
#[test]
fn no_type_of_the_contract_holds_a_count() {
    let schema = schema();
    let mut found = Vec::new();
    let native = schema["x-rust-types"]
        .as_array()
        .expect("Rust nominal inventory");
    for text in [
        include_str!("../generated/input/schema.json"),
        include_str!("../generated/output/schema.json"),
    ] {
        let document: Value = serde_json::from_str(text).unwrap();
        for name in native
            .iter()
            .filter_map(Value::as_str)
            .filter(|name| document["$defs"].get(*name).is_some())
        {
            numbers(
                ait_test::schema_shape(&document, name),
                &document,
                name,
                &mut found,
            );
        }
    }
    found.sort();
    found.dedup();
    assert_eq!(found, NUMERIC_FIELDS);
}

#[test]
fn numeric_fields_include_optional_and_nested_numbers_without_counting_other_types() {
    let schema = serde_json::json!({"anyOf":[{"properties": {
        "optional": {"type":["integer", "null"]},
        "real": {"type":"number"}, "text": {"type":"string"}, "untyped": {}
    }}]});
    let mut found = Vec::new();
    numbers(&schema, &schema, "Example", &mut found);
    assert_eq!(found, ["Example.optional", "Example.real"]);
}
