//! A binding that its module neither exports nor hands out as a value can be named only inside
//! that module, so no other file, read or not, can hold a direct use of it. A file that is not a
//! module shares its top-level names with every script, and one that calls `eval` can name anything.

use code_contract::{Gap, WorkspacePath};
use oxc::allocator::Allocator;
use oxc::ast::AstKind;
use oxc::ast_visit::Visit;

use crate::provider::Language;
use crate::syntax::{module, source_type};
use crate::workspace::Sources;

/// Whether every use of `name` in this script module stays inside it.
pub(super) fn confined(file: &WorkspacePath, sources: &Sources, name: &str) -> bool {
    let Some((Language::TypeScript, text)) = sources.get(file) else {
        return false;
    };
    let allocator = Allocator::default();
    let Some(parsed) = module(&allocator, text, source_type(file)).filter(|parsed| parsed.clean) else {
        return false;
    };
    let record = &parsed.record;
    let exported = record
        .local_export_entries
        .iter()
        .any(|export| export.local_name.name().is_some_and(|local| local == name));
    let mut uses = Uses { name, parents: Vec::new(), commonjs: false, escapes: false };
    uses.visit_program(&parsed.program);
    let is_module = record.has_module_syntax || uses.commonjs;
    is_module && !exported && !uses.escapes
}

/// Drops the gaps of other files that could only have held a use of a confined binding.
pub(super) fn keep_own(gaps: &mut Vec<Gap>, file: &WorkspacePath) {
    gaps.retain(|gap| {
        !matches!(gap,
            Gap::UnresolvedImport { file: other, .. }
            | Gap::UnreadLanguage { file: other, .. }
            | Gap::UnparsedFile { file: other, .. } if other != file)
    });
}

/// The parents through which a value passes unchanged.
const fn passes_through(kind: &AstKind<'_>) -> bool {
    matches!(
        kind,
        AstKind::ParenthesizedExpression(_)
            | AstKind::ConditionalExpression(_)
            | AstKind::LogicalExpression(_)
            | AstKind::SequenceExpression(_)
            | AstKind::TSAsExpression(_)
            | AstKind::TSNonNullExpression(_)
            | AstKind::TSSatisfiesExpression(_)
    )
}

/// The parents that use a value without giving it a name another module could import: a call,
/// an argument, a member read, an operator or a statement.
const fn uses_in_place(kind: &AstKind<'_>) -> bool {
    matches!(
        kind,
        AstKind::CallExpression(_)
            | AstKind::NewExpression(_)
            | AstKind::StaticMemberExpression(_)
            | AstKind::ComputedMemberExpression(_)
            | AstKind::BinaryExpression(_)
            | AstKind::UnaryExpression(_)
            | AstKind::AwaitExpression(_)
            | AstKind::TaggedTemplateExpression(_)
            | AstKind::ExpressionStatement(_)
            | AstKind::IfStatement(_)
    )
}

struct Uses<'n, 'a> {
    name: &'n str,
    parents: Vec<AstKind<'a>>,
    commonjs: bool,
    escapes: bool,
}

impl<'a> Visit<'a> for Uses<'_, 'a> {
    fn enter_node(&mut self, node: AstKind<'a>) {
        if let AstKind::IdentifierReference(reference) = node {
            let name = reference.name.as_str();
            self.commonjs |= ["module", "exports", "require"].contains(&name);
            self.escapes |= name == "eval"
                || name == self.name
                    && !self
                        .parents
                        .iter()
                        .rev()
                        .find(|parent| !passes_through(parent))
                        .is_some_and(uses_in_place);
        }
        self.parents.push(node);
    }

    fn leave_node(&mut self, _node: AstKind<'a>) {
        self.parents.pop();
    }
}
