use lsp_types::SymbolKind;

use super::*;

#[test]
fn the_four_named_kinds_keep_their_kind_and_every_other_kind_is_other() {
    assert_eq!(TypeKind::of(SymbolKind::CLASS), TypeKind::Class);
    assert_eq!(TypeKind::of(SymbolKind::INTERFACE), TypeKind::Interface);
    assert_eq!(TypeKind::of(SymbolKind::STRUCT), TypeKind::Struct);
    assert_eq!(TypeKind::of(SymbolKind::ENUM), TypeKind::Enum);
    assert_eq!(TypeKind::of(SymbolKind::FUNCTION), TypeKind::Other);
    assert_eq!(TypeKind::of(SymbolKind::METHOD), TypeKind::Other);
}
