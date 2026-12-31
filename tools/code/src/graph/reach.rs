//! Reach: the declarations that a change set changes, and the files and tests that depend on
//! them. Each reached file is given once: by its first edge on a shortest path to a changed file,
//! or, for a changed symbol, by the first place in it that refers to the symbol.

mod direct;
mod entry;
mod evidence;
mod inventory;
mod settle;
mod walk;

mod changes;
mod configured;

use self::changes::{Changes, Start};
use self::inventory::Inventory;
use self::settle::{leave_out, settle};
use self::walk::tests;
