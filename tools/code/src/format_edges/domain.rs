//! Which format sources can name a target, by the kind of the target.

use code_contract::{FileTarget, LanguageName};

use crate::syntax::formats::{Destination, Format};

#[derive(Clone, Copy)]
pub(super) enum Domain {
    Document,
    Css,
    Sql,
}

impl Domain {
    pub(super) const fn of_target(target: &FileTarget) -> Self {
        match target {
            FileTarget::File { .. } | FileTarget::Anchor { .. } => Self::Document,
            FileTarget::CssCustomProperty { .. }
            | FileTarget::CssClass { .. }
            | FileTarget::CssId { .. }
            | FileTarget::CssKeyframes { .. } => Self::Css,
            FileTarget::SqlTable { .. } | FileTarget::SqlColumn { .. } => Self::Sql,
        }
    }

    pub(super) const fn accepts(self, format: Format) -> bool {
        match self {
            Self::Document => matches!(
                format.language_name(),
                LanguageName::Html | LanguageName::Css | LanguageName::Markdown
            ),
            Self::Css => matches!(
                format.language_name(),
                LanguageName::Html | LanguageName::Css | LanguageName::Markdown | LanguageName::TypeScript
            ),
            Self::Sql => matches!(
                format.language_name(),
                LanguageName::Sql | LanguageName::Markdown
            ),
        }
    }

    /// Whether the uses of this domain are also in code and component templates, which are not
    /// formats of their own.
    pub(super) const fn reads_markup(self) -> bool {
        matches!(self, Self::Css)
    }

    pub(super) const fn contains(self, destination: &Destination) -> bool {
        matches!(
            (self, destination),
            (Self::Document, Destination::Link(_))
                | (
                    Self::Css,
                    Destination::CustomProperty(_) | Destination::StyleName(..) | Destination::DynamicStyleName(..)
                )
                | (
                    Self::Sql,
                    Destination::Table(_)
                        | Destination::QueryTable(_)
                        | Destination::Column { .. }
                        | Destination::MissingColumn { .. }
                        | Destination::UnresolvedColumn(_)
                )
        )
    }
}
