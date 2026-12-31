//! The templates of a file that hold SQL, as `show` gives them: each with its span, and with what
//! was read of it, its tables and their columns, or the reason it was not read.

use code_contract::{EmbeddedColumn, EmbeddedName, EmbeddedReading, EmbeddedRegion};

use crate::syntax::embedded::{Reading, Region};
use crate::syntax::formats::{Item, Kind};

use super::Text;

impl Text<'_> {
    pub(crate) fn regions(&self, regions: &[Region]) -> Result<Vec<EmbeddedRegion>, String> {
        regions.iter().map(|region| self.region(region)).collect()
    }

    fn region(&self, region: &Region) -> Result<EmbeddedRegion, String> {
        let reading = match &region.reading {
            Reading::Unread { reason } => EmbeddedReading::NotRead { reason: reason.clone() },
            Reading::Read { items, .. } => self.read(items)?,
        };
        Ok(EmbeddedRegion { language: region.language, span: self.span(region.at.start, region.at.end)?, reading })
    }

    fn read(&self, items: &[Item]) -> Result<EmbeddedReading, String> {
        let tables = items
            .iter()
            .filter(|item| item.kind == Kind::Table)
            .map(|table| Ok(EmbeddedName { name: table.name.clone(), span: self.span(table.at.start, table.at.end)? }))
            .collect::<Result<_, String>>()?;
        let columns = items
            .iter()
            .filter(|item| item.kind == Kind::Table)
            .flat_map(|table| {
                table
                    .members
                    .iter()
                    .filter(|member| member.kind == Kind::Column)
                    .map(move |column| (table, column))
            })
            .map(|(table, column)| {
                Ok(EmbeddedColumn {
                    table: table.name.clone(),
                    name: column.name.clone(),
                    span: self.span(column.at.start, column.at.end)?,
                })
            })
            .collect::<Result<_, String>>()?;
        Ok(EmbeddedReading::Read { tables, columns })
    }
}
