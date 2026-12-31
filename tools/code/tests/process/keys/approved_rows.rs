//! The sixteen places of the approved answer, with what each one says.

/// One reference of the approved answer, element by element: its place, the role of its file,
/// its usage, the alias it goes through, and its holder with the holder's lines.
type Approved = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<(&'static str, u64, u64)>,
);

/// The places of the approved answer, with what it says of each; see the test below.
pub(super) const ROWS: [Approved; 16] = [
    (
        "packages/app/src/dynamic.ts:1:37",
        "product",
        "import_under_another_name",
        None,
        None,
    ),
    (
        "packages/app/src/dynamic.ts:1:50",
        "product",
        "alias_binding",
        Some("build"),
        None,
    ),
    (
        "packages/app/src/dynamic.ts:4:52",
        "product",
        "call",
        Some("build"),
        Some(("viaString", 4, 4)),
    ),
    (
        "packages/app/src/legacy.js:2:34",
        "product",
        "import",
        None,
        None,
    ),
    (
        "packages/app/src/legacy.js:6:32",
        "product",
        "call",
        None,
        Some(("legacy", 5, 7)),
    ),
    (
        "packages/app/src/main.ts:1:35",
        "product",
        "import",
        None,
        None,
    ),
    (
        "packages/app/src/main.ts:4:40",
        "product",
        "call",
        None,
        Some(("run", 3, 7)),
    ),
    (
        "packages/core/src/generated/api.gen.ts:2:35",
        "generated",
        "import",
        None,
        None,
    ),
    (
        "packages/core/src/generated/api.gen.ts:3:61",
        "generated",
        "call",
        None,
        Some(("generatedClient", 3, 3)),
    ),
    (
        "packages/core/src/index.ts:1:38",
        "product",
        "re_export",
        None,
        None,
    ),
    (
        "packages/core/src/store.test.ts:1:36",
        "test",
        "import",
        None,
        None,
    ),
    (
        "packages/core/src/store.test.ts:3:35",
        "test",
        "call",
        None,
        Some(("s", 3, 3)),
    ),
    ("scripts/seed.ts:1:39", "tooling", "import", None, None),
    ("scripts/seed.ts:2:28", "tooling", "call", None, None),
    ("tools/report.ts:1:37", "tooling", "import", None, None),
    (
        "tools/report.ts:2:54",
        "tooling",
        "call",
        None,
        Some(("report", 2, 2)),
    ),
];
