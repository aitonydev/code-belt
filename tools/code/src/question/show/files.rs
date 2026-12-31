use super::super::declarations;
use super::directory::has_outline;
use super::meaning;
use super::regions;
use super::subject::Subject;
use crate::syntax::outline::Outline;
use crate::{Code, shown, syntax, workspace};
use code_contract::{Gap, Refusal, Show, ShowAnswer, ShownSymbol, SymbolName};
use std::collections::BTreeMap;

pub(super) fn symbol_answer(
    subject: Subject<'_>,
    name: &SymbolName,
    text: &str,
    outline: &Outline,
) -> Result<ShowAnswer, Refusal> {
    let file = subject.file;
    let language = workspace::source_language(file)?;
    let selected = declarations(file, language, text, name, subject.line)?;
    let declarations = shown::Text::new(file, text)
        .sourced(outline, &selected)
        .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
    Ok(ShowAnswer::Symbol { symbol: ShownSymbol { name: name.clone(), declarations } })
}

impl Code {
    pub(super) fn shown(&self, request: &Show, subject: Subject<'_>) -> Result<(ShowAnswer, Vec<Gap>), Refusal> {
        let file = subject.file;
        if !has_outline(file) {
            return Err(Refusal::NoProviderForFile { file: file.clone() });
        }
        let text = workspace::target_text(&self.workspace, file)?;
        let mut outline = syntax::outline::outline(&text, file).ok_or_else(|| Refusal::TargetFileNotRead {
            file: file.clone(),
            reason: "the file could not be parsed".to_owned(),
        })?;
        outline.read_sql_in(&text, || {
            workspace::project_sql_dialect(&self.workspace, file)
        });
        let (answer, gaps) = match subject.name {
            Some(name) => (symbol_answer(subject, name, &text, &outline)?, Vec::new()),
            None => self.file_answer(request, subject, &text, &outline)?,
        };
        let embedded = regions::embedded_gaps(file, &text, &outline.regions);
        Ok((answer, gaps.into_iter().chain(embedded).collect()))
    }

    fn file_answer(
        &self,
        request: &Show,
        subject: Subject<'_>,
        text: &str,
        outline: &Outline,
    ) -> Result<(ShowAnswer, Vec<Gap>), Refusal> {
        let file = subject.file;
        let file_outline = shown::Text::new(file, text)
            .file_outline(outline)
            .map_err(|reason| Refusal::TargetFileNotRead { file: file.clone(), reason })?;
        let texts = BTreeMap::from([(file.clone(), text.to_owned())]);
        let inlined = meaning::inline(
            self.index_home.as_deref(),
            &self.workspace,
            request,
            file,
            &file_outline,
            &texts,
        )?;
        Ok((
            ShowAnswer::File {
                outline: file_outline,
                meaning: inlined.declarations,
                validation: Vec::new(),
                next: inlined.next,
            },
            inlined.gaps,
        ))
    }
}
