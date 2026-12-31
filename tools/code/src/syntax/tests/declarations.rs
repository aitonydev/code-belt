use super::{declared, file};
use crate::syntax::{declarations, name_in_file};

#[test]
fn a_call_a_write_and_a_key_at_the_start_of_a_line_are_no_declarations() {
    let text = "\
export function lonely(): number {
  return 1;
}
lonely();
export let counter = 0;
counter = 3;
console.log(
  counter,
);
export const table = {
  lonely: lonely(),
  counter,
};
";
    assert_eq!(declared(text, "lonely"), [(1, 0)]);
    assert_eq!(declared(text, "counter"), [(5, 0)]);
}

#[test]
fn every_name_of_one_statement_and_of_one_pattern_is_declared() {
    let text = "\
export const first = 1, second = 2;
const { third, fourth: fifth, sixth = 6 } = { third: 3, fourth: 4 };
function take(seventh: number, { eighth }: { eighth: number }) {}
try {} catch (ninth) {}
";
    for (name, line) in [
        ("first", 1),
        ("second", 1),
        ("third", 2),
        ("fifth", 2),
        ("sixth", 2),
        ("seventh", 3),
        ("eighth", 3),
        ("ninth", 4),
    ] {
        assert_eq!(declared(text, name), [(line, 0)], "{name}");
    }
    // The key of a pattern names a property of another object. It declares nothing here.
    assert_eq!(declared(text, "fourth"), []);
}

#[test]
fn two_names_in_two_scopes_are_two_symbols_and_merged_declarations_are_one() {
    let text = "\
export function first(): number {
  const same = 1;
  return same;
}
export function second(): number {
  const same = 2;
  return same;
}
export function parse(text: string): number;
export function parse(text: number): number;
export function parse(text: unknown): number { return 0; }
export interface Config { depth: number }
export interface Config { width: number }
export function tag(): void {}
export namespace tag { export const inner = 1; }
export namespace tag { export const other = inner; }
";
    assert_eq!(declared(text, "same"), [(2, 0), (6, 1)]);
    assert_eq!(declared(text, "parse"), [(9, 0), (10, 0), (11, 0)]);
    assert_eq!(declared(text, "Config"), [(12, 0), (13, 0)]);
    assert_eq!(declared(text, "tag"), [(14, 0), (15, 0), (16, 0)]);
    // The parameter of each overload is a name of that overload alone.
    assert_eq!(declared(text, "text"), [(9, 0), (10, 1), (11, 2)]);
}

#[test]
fn a_member_is_found_through_its_holders_and_a_local_name_is_not_a_member() {
    let text = "\
export class Counter {
  count = 0;
  static create(): Counter { return new Counter(); }
  create(): Counter { return this; }
  get value(): number { const count = 1; return count; }
  set value(next: number) { this.count = next; }
  constructor(private depth: number, plain: number) {}
}
export interface Shape { area(): number; side: { area: number } }
export enum Level { Low, High }
export type Options = { depth: number; nested: { depth: number } };
export namespace Api {
  export class Counter { count = 1; }
  export const limit = 1;
  export function run(): number { const limit = 2; return limit; }
}
";
    // The field of the class and the field of the class inside the namespace: the
    // caller's holder matches both, and they are two symbols. The local name is neither.
    assert_eq!(declared(text, "Counter.count"), [(2, 0), (13, 1)]);
    assert_eq!(declared(text, "Api.Counter.count"), [(13, 0)]);
    // With no holder, every binding and every member with the name is a place.
    assert_eq!(declared(text, "count"), [(2, 0), (5, 1), (13, 2)]);
    // The static side and the instances are two holders.
    assert_eq!(declared(text, "Counter.create"), [(3, 0), (4, 1)]);
    assert_eq!(declared(text, "Counter.value"), [(5, 0), (6, 0)]);
    // A parameter with a modifier is a member; a plain parameter is a name of the function.
    assert_eq!(declared(text, "Counter.depth"), [(7, 0)]);
    assert_eq!(declared(text, "Counter.plain"), []);
    assert_eq!(declared(text, "plain"), [(7, 0)]);
    // A member of an object type inside a member belongs to no named holder.
    assert_eq!(declared(text, "Shape.area"), [(9, 0)]);
    assert_eq!(declared(text, "Level.High"), [(10, 0)]);
    assert_eq!(declared(text, "Options.depth"), [(11, 0)]);
    // A name of the namespace is held by it; a name inside one of its functions is not.
    assert_eq!(declared(text, "Api.limit"), [(14, 0)]);
    assert_eq!(declared(text, "limit"), [(14, 0), (15, 1)]);
    assert_eq!(declared(text, "Api.run"), [(15, 0)]);
    assert_eq!(declared(text, "Level.Missing"), []);
}

#[test]
fn an_import_and_a_type_parameter_are_not_declared_in_the_file_that_names_them() {
    let text = "\
import type Shape from './shape';
import { greet, other as renamed } from './named';
import legacy = require('./cjs');
export function identity<Shape>(value: Shape): Shape { return value; }
export const held: Shape | undefined = undefined;
";
    for name in ["Shape", "greet", "renamed", "legacy"] {
        assert_eq!(declared(text, name), [], "{name}");
    }
    assert_eq!(declared(text, "identity"), [(4, 0)]);
}

#[test]
fn a_file_that_cannot_be_parsed_gives_no_answer_and_not_an_empty_one() {
    let broken = "export function (((";
    assert!(declarations(broken, &file("src/broken.ts"), &["run".to_owned()]).is_none());
    assert!(name_in_file(broken, &file("src/broken.ts"), "run").is_none());
}

#[test]
fn a_top_level_commonjs_assignment_declares_a_member_of_exports_or_of_a_prototype() {
    let text = "\
function Router() {}
exports.parse = function parse(text) { return text; };
module.exports.render = function () {};
Router.prototype.handle = function (request) {};
function local() { exports.inner = 1; }
";
    // The export and the function's own name are one symbol, never two to choose between.
    assert_eq!(declared(text, "parse"), [(2, 0), (2, 0)]);
    assert_eq!(declared(text, "exports.render"), [(3, 0)]);
    assert_eq!(declared(text, "Router.handle"), [(4, 0)]);
    // An assignment inside a function declares nothing of the module.
    assert_eq!(declared(text, "inner"), []);
}
