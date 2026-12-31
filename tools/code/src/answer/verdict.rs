//! The verdict of one occurrence: what the provider said about it, and the end it has.

use std::collections::BTreeMap;

use code_contract::{CodeSymbol, Declaration, ShownDeclaration, Span, SymbolName, Verdict, WorkspacePath};

use crate::workspace::Occurrence;

/// What the provider said about one occurrence.
#[derive(Clone)]
pub(crate) enum Said {
    /// Its list of the references holds the place. Or its definition is the target, and the list
    /// that it gives when asked at this very place leaves the place out: that list fails where
    /// the definition holds, so the place is taken as listed.
    Listed,
    /// A compiler-confirmed invocation through a different binding, not a rename site.
    ForwardedCall,
    /// A tag key or tag string that spells the name, whose handler's first parameter the
    /// compiler types as the target: Effect's `catchTags({ NotFound: (error) => … })`.
    TypedHandler,
    /// Its list does not hold the place, and it gave these definitions for it. With none, the
    /// provider sees nothing that is defined at this place.
    Defined(Vec<Definition>),
    /// The place names or resolves to a binding whose module the provider could not resolve.
    UnresolvedImport(String),
    /// Its list does not hold the place, and the provider could not establish the definition.
    Failed(String),
    /// It was asked nothing, because it had not finished loading: the reason.
    NotReady(String),
}

/// One place that the provider gave as a definition.
#[derive(Clone)]
pub(crate) struct Definition {
    /// The file, when it is inside the workspace.
    pub file: Option<WorkspacePath>,
    /// The line and the UTF-16 unit where the place starts, both from 0.
    pub place: (u32, u32),
    /// The place as an answer writes it, when Code Belt holds the text of the file.
    pub span: Option<Span>,
}

/// One occurrence of an examined file, with what the provider said about it.
#[derive(Clone)]
pub(crate) struct Examined {
    pub occurrence: Occurrence,
    /// What the place spells, when that is not the name of the target: a local name for it.
    pub alias: Option<String>,
    pub said: Said,
}

impl Examined {
    /// A definition in the open project does not disprove a use in another
    /// build. Keep places that the provider positively listed.
    pub(crate) fn check_project_definitions(
        alternate: &BTreeMap<WorkspacePath, String>,
        examined: &mut BTreeMap<WorkspacePath, Vec<Self>>,
        gaps: &mut Vec<code_contract::Gap>,
    ) {
        let defined = |place: &&mut Self| place.occurrence.is_code && matches!(place.said, Said::Defined(_));
        for (file, reason) in alternate {
            let mut unplaced = true;
            for place in examined.get_mut(file).into_iter().flatten().filter(defined) {
                place.said = Said::Failed(reason.clone());
                unplaced = false;
            }
            if unplaced {
                gaps.push(super::no_verdict(file.clone(), Vec::new(), reason.clone()));
            }
        }
    }

    /// A .d.ts may describe a different file, including a re-export. Neither its filename nor
    /// the order of the provider's alternatives establishes the runtime binding.
    pub(crate) fn check_runtime_definitions(target: &WorkspacePath, examined: &mut BTreeMap<WorkspacePath, Vec<Self>>) {
        let source = crate::syntax::source_type(target);
        if source.is_typescript_definition() {
            return;
        }
        for (_, occurrences) in examined
            .iter_mut()
            .filter(|(file, _)| !crate::syntax::source_type(file).is_typescript_definition())
        {
            for site in occurrences {
                site.check_runtime_use(source.is_javascript());
            }
        }
    }

    pub(crate) fn type_declarations(&self) -> impl Iterator<Item = (&WorkspacePath, &Definition)> {
        let definitions = match &self.said {
            Said::Defined(definitions) if self.occurrence.is_code => definitions.as_slice(),
            _ => &[],
        };
        definitions
            .iter()
            .filter_map(|definition| Some((definition.file.as_ref()?, definition)))
            .filter(|(file, _)| crate::syntax::source_type(file).is_typescript_definition())
    }

    fn check_runtime_use(&mut self, javascript: bool) {
        // A workspace build can redirect imports to ignored declaration output.
        // Without a source span it cannot distinguish that output from another symbol.
        let unresolved = self
            .type_declarations()
            .find(|(file, definition)| javascript || (definition.span.is_none() && !crate::workspace::is_in_package(file)));
        let Some((file, _)) = unresolved else { return };
        self.said = Said::Failed(if javascript {
            format!("the provider resolved this name to {file}, which does not establish the JavaScript implementation")
        } else {
            format!(
                "the provider stopped at {file} outside the source snapshot. Rebuild the owning package with declarationMap and retry"
            )
        });
    }

    /// An unlisted code occurrence with a definition is another symbol or
    /// a disagreement. Documentation links can still become references.
    pub(crate) const fn may_refer(&self) -> bool {
        match &self.said {
            Said::Defined(definitions) if definitions.is_empty() => self.occurrence.is_code,
            Said::Defined(_) => !self.occurrence.is_code,
            Said::Listed
            | Said::ForwardedCall
            | Said::TypedHandler
            | Said::Failed(_)
            | Said::NotReady(_)
            | Said::UnresolvedImport(_) => true,
        }
    }
}

/// The symbol that was asked about.
#[derive(Clone, Copy)]
pub(crate) struct Target<'t> {
    pub file: &'t WorkspacePath,
    pub name: &'t SymbolName,
    /// Its declarations in its file. Never empty.
    pub declarations: &'t [Occurrence],
    /// The same declarations as `show` gives them.
    pub shown: &'t [ShownDeclaration],
}

impl Target<'_> {
    pub(super) fn next(&self) -> code_contract::Next {
        code_contract::Next::source(
            self.file,
            self.name,
            self.declarations.first().map(|at| at.position.line),
        )
    }

    pub(super) fn symbol(&self) -> Result<CodeSymbol, String> {
        let declarations = self
            .declarations
            .iter()
            .map(|occurrence| Ok(Declaration { span: occurrence.span(self.file)?, line_text: occurrence.line_text.clone() }))
            .collect::<Result<_, String>>()?;
        CodeSymbol::new(self.name.clone(), declarations)
    }
}

/// Where one occurrence ends in an answer.
pub(super) enum End {
    Reference,
    Other(Verdict),
    /// In the gap "the list of references and the verdict disagree".
    Disagree,
    /// In a gap of a place without a verdict, with the reason.
    Unjudged(Unjudged, String),
}

/// Why a place has no verdict. The order is the order of the gaps of one file.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Unjudged {
    /// The provider gave none.
    NoVerdict,
    /// The provider was asked nothing, because it had not finished loading.
    NotReady,
    /// The provider could not resolve the module that this binding names.
    UnresolvedImport,
}

impl End {
    /// Reconciles the provider's answer with the syntax of one occurrence.
    pub(super) fn of(said: Said, occurrence: &Occurrence, declares: bool, is_the_target: impl Fn(&Definition) -> bool) -> Self {
        match said {
            Said::NotReady(reason) => Self::Unjudged(Unjudged::NotReady, reason),
            Said::Listed | Said::ForwardedCall | Said::TypedHandler => Self::listed(occurrence, declares),
            // A failure says why there is no verdict, at a declaration as at any other place.
            Said::Failed(reason) => Self::Unjudged(Unjudged::NoVerdict, reason),
            _ if declares => Self::Disagree,
            Said::Defined(definitions) => Self::defined(definitions, occurrence, is_the_target),
            Said::UnresolvedImport(specifier) => Self::Unjudged(Unjudged::UnresolvedImport, specifier),
        }
    }

    /// A listed declaration is the target or a related declaration, never a use.
    const fn listed(occurrence: &Occurrence, declares: bool) -> Self {
        if declares {
            Self::Other(Verdict::Declaration {})
        } else if occurrence.declares {
            Self::Other(Verdict::RelatedDeclaration {})
        } else {
            Self::Reference
        }
    }

    /// The end of a place that the list of references leaves out, from its definitions.
    fn defined(definitions: Vec<Definition>, occurrence: &Occurrence, is_the_target: impl Fn(&Definition) -> bool) -> Self {
        // A definition of the target omitted from its reference list is a disagreement, unless
        // the place is no code: a link of a documentation comment, which the compiler resolves
        // to the target, is a reference that the list leaves out.
        if definitions.iter().any(is_the_target) {
            return Self::omitted_target(occurrence);
        }
        definitions.into_iter().next().map_or_else(
            || Self::undefined(occurrence),
            |definition| Self::Other(Verdict::OtherSymbol { declared_at: definition.span }),
        )
    }

    /// A place that the provider defines as the target, though its list leaves the place out.
    const fn omitted_target(occurrence: &Occurrence) -> Self {
        if occurrence.is_code {
            Self::Disagree
        } else {
            Self::Reference
        }
    }

    /// A place for which the provider gave no definition.
    fn undefined(occurrence: &Occurrence) -> Self {
        if occurrence.is_code {
            Self::Unjudged(
                Unjudged::NoVerdict,
                "the provider gave no definition for this identifier".to_owned(),
            )
        } else {
            Self::Other(Verdict::NotCode {})
        }
    }
}
