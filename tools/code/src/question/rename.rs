//! Renaming a symbol: the plan of the edits, or with `apply` the plan committed through the change
//! owner, which writes and verifies it.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use ait_core::{Effected, Outcome};
use code_contract::{
    ChangeApply, ChangeGap, ChangeIntent, ChangePlan, ChangeRefusal, ChangeRename, ChangeRenameOutcome, ProviderStage, Refusal,
    SymbolName, WorkspacePath,
};

use crate::provider::components;
use crate::provider::{LOAD_BOUND, Language, Leaving, OtherMembers, Provider, Replacement, cannot_rename};
use crate::session::service;
use crate::workspace::Occurrence;
use crate::{Code, Phases, change, syntax, workspace};

use super::selection::ReferenceScope;
use super::snapshot::WriteInputs;
use super::{Ending, Selection, not_found, settled, unchanged};

/// A rename that settled: its effect, its gaps, and how many files its outcome covers.
type Renamed = crate::format_edges::Renamed;

/// Why a Ruby rename is refused. A missed call site is found only when it runs: Ruby has no type
/// check, and `ruby -c` checks syntax alone.
const RUBY_UNCHECKED: &str = "no check of Ruby source would show a call site that the rename missed";

/// What a rename asks for, kept in its plan so that `change apply` can ask it again.
pub(crate) fn rename_intent(request: &ChangeRename) -> ChangeIntent {
    ChangeIntent::Rename {
        target: request.target.clone(),
        new_name: request.new_name.clone(),
        accept_gaps: request.accept_gaps,
    }
}

/// The language of a file whose names can be renamed to `new_name`, or why they cannot.
fn renamed_language(file: &WorkspacePath, new_name: &str) -> Result<Language, Refusal> {
    let language = workspace::source_language(file)?;
    if language == Language::Ruby {
        return Err(change::refused(ChangeRefusal::UnsupportedWriter {
            reason: RUBY_UNCHECKED.to_owned(),
        }));
    }
    if !change::is_identifier(new_name, language) {
        return Err(change::refused(ChangeRefusal::NotAName {
            name: new_name.to_owned(),
        }));
    }
    Ok(language)
}

/// The name of the target with the names of what holds it. A caller may name a method of a type by
/// its own name alone, and a rename follows a member further than a name of the module.
fn full_name(selection: &Selection<'_>, (file, name): (&WorkspacePath, &SymbolName)) -> SymbolName {
    selection
        .candidates
        .get(file)
        .zip(selection.declarations.first())
        .and_then(|(read, declared)| {
            let outline = syntax::outline::outline(&read.text, file)?;
            let (parts, _) = outline
                .walk()
                .into_iter()
                .find(|(_, item)| item.start == declared.start_byte)?;
            SymbolName::new(parts.into_iter().map(str::to_owned).collect()).ok()
        })
        .filter(|full| full.parts().ends_with(name.parts()))
        .unwrap_or_else(|| name.clone())
}

impl Code {
    /// Renames a symbol: the plan of the edits, or, with `apply`, the plan committed by the change
    /// owner. A rename onto a name that an edited file already spells in code is refused, and
    /// nothing is written.
    pub(crate) fn change_rename(&self, request: &ChangeRename, stop: impl Fn() -> bool) -> ChangeRenameOutcome {
        settled(
            self.rename(request, &stop, LOAD_BOUND)
                .map(|(effected, gaps, population)| Outcome::settle(effected, population, gaps)),
        )
    }

    fn rename(&self, request: &ChangeRename, stop: &dyn Fn() -> bool, load_bound: Duration) -> Result<Renamed, Ending> {
        let (plan, gaps) = self
            .kept_rename_plan(request, stop)
            .unwrap_or_else(|| self.rename_plan(request, stop, load_bound))?;
        let population = u32::try_from(plan.files.len()).unwrap_or(u32::MAX);
        if !request.apply || !(gaps.is_empty() || request.accept_gaps) {
            return Ok((Effected::Planned { plan }, gaps, population));
        }
        let (file, ..) = request.target.symbol()?;
        let mut settled = if crate::format_edges::renames_names(file) {
            self.style_commit(request, &plan, stop)?
        } else if Language::of(Path::new(file.as_str())) == Some(Language::Rust) {
            // The owner plans it again, and names the gaps that the request accepts.
            return self.apply(&ChangeApply { plan }, stop).map(|settled| {
                (
                    Effected::Applied { done: settled.done },
                    settled.gaps,
                    settled.population,
                )
            });
        } else {
            self.commit(&plan, stop)?
        };
        settled.gaps.extend(gaps);
        Ok((
            Effected::Applied { done: settled.done },
            settled.gaps,
            settled.population,
        ))
    }

    /// The plan from the server that the keeper holds warm, for a caller whose lifetime asks for it.
    fn kept_rename_plan(
        &self,
        request: &ChangeRename,
        stop: &dyn Fn() -> bool,
    ) -> Option<Result<(ChangePlan, Vec<ChangeGap>), Ending>> {
        let question = || service::Question::PlanRename(ChangeRename { apply: false, ..request.clone() });
        self.kept(question, stop).map(super::apply::planned)
    }

    fn rename_plan(
        &self,
        request: &ChangeRename,
        stop: &dyn Fn() -> bool,
        load_bound: Duration,
    ) -> Result<(ChangePlan, Vec<ChangeGap>), Ending> {
        let symbol @ (file, name, _) = request.target.symbol()?;
        if crate::format_edges::renames_names(file) {
            return self.style_rename_plan(request, stop);
        }
        let language = renamed_language(file, &request.new_name)?;
        let inputs = WriteInputs::read(&self.workspace, file, stop)?;
        let mut selection = Selection::read(
            &self.workspace,
            symbol,
            stop,
            &mut Phases::host(),
            ReferenceScope::Rename,
        )?;
        let name = &full_name(&selection, (file, name));
        let (crate::provider::Renamed { mut edits, files, gaps }, others, info) = self.renamed(
            &mut selection,
            (file, name),
            &request.new_name,
            load_bound,
            stop,
        )?;
        Ending::check_stop(stop)?;
        change::refuse_a_taken_name(&self.workspace, name, &request.new_name, &edits, &others)?;
        self.keep_style(&mut edits, files.iter().map(|(_, to)| to), stop)?;
        let unexampled = super::go_examples::follow(&self.workspace, file, name, &request.new_name, &mut edits)?;
        let mentions = workspace::mentions(
            &self.workspace,
            workspace::Spelled { name: selection.spelled, language },
            &selection.candidates,
            |file, at| {
                edits.get(file).is_some_and(|held| {
                    held.iter()
                        .any(|edit| edit.span.start() <= at && at < edit.span.end())
                })
            },
        );
        let (texts, snapshot) = self.read_edited(file, inputs, selection.candidates, &edits, stop)?;
        let intent = rename_intent(request);
        let mut plan = change::plan(&edits, &texts, snapshot, info, intent);
        plan.mentions = mentions;
        plan.file_changes = files
            .into_iter()
            .map(|(from, to)| code_contract::FileChange::Rename { from, to })
            .collect();
        let gaps = selection
            .gaps
            .into_iter()
            .chain(selection.alternate.gaps())
            .chain(gaps)
            .chain(unexampled)
            .map(|gap| ChangeGap::Search { gap });
        Ok((plan, gaps.collect()))
    }

    /// The text of each file that the edits touch, and the snapshot that names them as the edits
    /// were computed on them. The owner compares each file again right before writing it, so a save
    /// after this point leaves that file unwritten and names it; it is never overwritten.
    fn read_edited(
        &self,
        target: &WorkspacePath,
        inputs: WriteInputs,
        candidates: BTreeMap<WorkspacePath, workspace::Candidate>,
        edits: &BTreeMap<WorkspacePath, Vec<Replacement>>,
        stop: &dyn Fn() -> bool,
    ) -> Result<(change::Texts, String), Ending> {
        let mut texts = change::texts(candidates, edits);
        // An Example's file may hold no occurrence of the name that the search read it for.
        for (file, read) in change::texts_for_edits(&self.workspace, edits)? {
            texts.entry(file).or_insert(read);
        }
        let digests = texts
            .iter()
            .map(|(file, (_, digest))| (file.clone(), *digest))
            .collect();
        let edited = unchanged(&self.workspace, &digests)?;
        let snapshot = inputs.seal(&self.workspace, target, edited, stop)?;
        Ok((texts, snapshot))
    }

    /// The edits of the provider of the target's language, completed in templates where Angular
    /// answers for them, the places of the new name that belong to another type, and that
    /// provider's identity.
    fn renamed(
        &self,
        selection: &mut Selection<'_>,
        (file, name): (&WorkspacePath, &SymbolName),
        new_name: &str,
        load_bound: Duration,
        stop: &dyn Fn() -> bool,
    ) -> Result<
        (
            crate::provider::Renamed,
            OtherMembers,
            code_contract::Provider,
        ),
        Ending,
    > {
        let first = selection
            .declarations
            .first()
            .cloned()
            .ok_or_else(|| not_found(file, name))?;
        let provider = self.lease(selection.language, load_bound, stop)?;
        let ((mut renamed, others), info) = super::leasing::ask_leased(provider, true, |provider| {
            let target = (file, name, &first);
            let renamed = self.renamed_by_server(provider, selection, (file, &first), new_name, stop)?;
            let others = self.other_members(provider, selection, target, (new_name, &renamed), stop)?;
            Ok::<_, Ending>((renamed, others))
        })
        .map_err(|ending| self.declined_for_its_workspace(ending, selection.language, file, stop))?;
        self.angular_rename(
            selection,
            (file, &first),
            new_name,
            &mut renamed.edits,
            stop,
        )?;
        self.component_rename(
            selection,
            (file, &first),
            new_name,
            &mut renamed.edits,
            stop,
        )?;
        Ok((renamed, others, info))
    }

    /// The refusal of a rename in a package that the build of the workspace leaves out, with the
    /// folder to ask in. rust-analyzer says only that it finds nothing there.
    fn declined_for_its_workspace(
        &self,
        ending: Ending,
        language: Language,
        file: &WorkspacePath,
        stop: &dyn Fn() -> bool,
    ) -> Ending {
        if language != Language::Rust
            || !matches!(
                &ending,
                Ending::Refused(
                    Refusal::ChangeRefused { why: ChangeRefusal::RenameDeclined { .. } }
                        | Refusal::ProviderFailed { stage: ProviderStage::Request, .. }
                )
            )
        {
            return ending;
        }
        crate::graph::own_cargo_workspace(&self.workspace, file, stop).map_or(ending, |folder| {
            let folder = folder.display();
            let reason = format!(
                "{file} belongs to the Cargo workspace of {folder}, outside the selected build. Check that its Cargo.lock is current, then use `--workspace {folder}` and a path relative to it"
            );
            change::refused(ChangeRefusal::RenameDeclined { reason }).into()
        })
    }

    /// The rename of the target's own server, with a gap for each place that it leaves open. A
    /// member that TypeScript 7 finds and does not rename is renamed by the TypeScript 6 server.
    fn renamed_by_server(
        &self,
        provider: &mut Provider,
        selection: &Selection<'_>,
        (file, first): (&WorkspacePath, &Occurrence),
        new_name: &str,
        stop: &dyn Fn() -> bool,
    ) -> Result<crate::provider::Renamed, Ending> {
        let by_typescript_6 = || {
            if selection.language != Language::TypeScript || !components::is_selected() {
                return Err(cannot_rename());
            }
            self.renamed_by_typescript_6(selection, (file, first), new_name, &[], stop)
                .map(|(edits, _)| edits)
                .map_err(|_| cannot_rename())
        };
        let mut renamed = provider.rename(
            file,
            first,
            new_name,
            &selection.candidates,
            (&by_typescript_6, stop),
        )?;
        let naming = crate::graph::Naming::new(&self.workspace, file, stop);
        let is_outside = |importer: &WorkspacePath, module: &str| {
            let (file, specifier) = (importer.clone(), module.to_owned());
            !naming.may_name(&code_contract::Gap::UnresolvedImport { file, at: Vec::new(), specifier })
        };
        let leaving = Leaving {
            root: &self.workspace,
            target: (file, &selection.declarations),
            new_name,
            candidates: &selection.candidates,
            named: &renamed.gaps,
            is_outside: &is_outside,
            stop,
        };
        let left = provider.left_by_rename(leaving, &mut renamed.edits)?;
        renamed.gaps.extend(left);
        Ok(renamed)
    }

    /// The places where the new name is a member of another type. Only a method of an `impl Type`
    /// is found through the type alone; a name of a trait is not.
    fn other_members(
        &self,
        provider: &mut Provider,
        selection: &Selection<'_>,
        (file, name, declared): (&WorkspacePath, &SymbolName, &Occurrence),
        (new_name, renamed): (&str, &crate::provider::Renamed),
        stop: &dyn Fn() -> bool,
    ) -> Result<OtherMembers, Ending> {
        let is_inherent = selection
            .candidates
            .get(file)
            .is_some_and(|read| syntax::rust::in_an_inherent_impl(&read.text, declared.start_byte));
        if selection.language != Language::Rust || !is_inherent {
            return Ok(OtherMembers::new());
        }
        let read = change::spelled(&self.workspace, new_name, &renamed.edits)?;
        Ok(provider.members_of_other_types(&self.workspace, name, &read, stop)?)
    }
}
