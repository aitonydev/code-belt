//! The tables of the index. The index is derived data: a version it does not know is rebuilt, never
//! migrated in place.

/// A verified input set is shared by all meanings recorded at that snapshot.
pub(super) const VERSION: &str = "5";

// A restored copy must also mint a different identity on its next commit.
pub(super) const ADVANCE: &str = "UPDATE meta SET value = lower(hex(randomblob(32))) WHERE key = 'generation'";

/// The tables, created when they are missing. Keys and not-null constraints are in the schema, so
/// that every writer is held to them.
pub(super) const TABLES: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS files (
    path TEXT PRIMARY KEY NOT NULL,
    digest TEXT NOT NULL,
    facts TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS inputs (
    snapshot TEXT PRIMARY KEY NOT NULL,
    basis TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS meaning (
    file TEXT NOT NULL,
    name TEXT NOT NULL,
    snapshot TEXT NOT NULL REFERENCES inputs(snapshot),
    origin TEXT NOT NULL,
    facts TEXT NOT NULL,
    PRIMARY KEY (file, name)
);
CREATE INDEX IF NOT EXISTS meaning_inputs ON meaning(snapshot);
CREATE TRIGGER IF NOT EXISTS replace_basis AFTER UPDATE OF snapshot ON meaning WHEN OLD.snapshot != NEW.snapshot BEGIN
    DELETE FROM inputs WHERE snapshot = OLD.snapshot AND NOT EXISTS (SELECT 1 FROM meaning WHERE snapshot = OLD.snapshot);
END;
CREATE TRIGGER IF NOT EXISTS remove_old_basis AFTER DELETE ON meaning BEGIN
    DELETE FROM inputs WHERE snapshot = OLD.snapshot AND NOT EXISTS (SELECT 1 FROM meaning WHERE snapshot = OLD.snapshot);
END;
";
