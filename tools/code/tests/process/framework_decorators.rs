//! What a framework's own decorators account for, through the built executable: a `NestJS` service
//! method is renamed through its class's decorator, a validated DTO is deleted whole, and each
//! decorator that the table does not own, or that the framework reaches by name, keeps its gap.

use serde_json::Value;

use crate::asking::{list, text};
use crate::keys::{ask_json, workspace};

const SERVICE: &str = "import { Injectable } from '@nestjs/common';\n\n@Injectable()\nexport class UsersService {\n  findByEmail(email: string): string {\n    return email;\n  }\n}\n";
const CONSUMER: &str = "import { UsersService } from './users.service';\n\nexport function lookup(users: UsersService): string {\n  return users.findByEmail('a@example.com');\n}\n";
const DTO: &str = "import { ApiProperty } from '@nestjs/swagger';\nimport { IsNotEmpty } from 'class-validator';\n\nexport class UserDto {\n  @ApiProperty({ type: String })\n  @IsNotEmpty()\n  id: string;\n}\n";
const CONTROLLER: &str = "import { Controller, Get } from '@nestjs/common';\n\n@Controller()\nexport class HomeController {\n  @Get()\n  appInfo(): string {\n    return 'ok';\n  }\n}\n";

fn ask(root: &tempfile::TempDir, arguments: &[&str]) -> (Option<i32>, Value) {
    ask_json(root.path(), arguments)
}

fn rename(root: &tempfile::TempDir, target: &str, new_name: &str) -> (Option<i32>, Value) {
    ask(root, &["change", "rename", target, new_name])
}

fn can_delete(root: &tempfile::TempDir, target: &str) -> (Option<i32>, Value) {
    ask(root, &["can-delete", target])
}

/// The reasons of the gaps of an answer: a refused or incomplete answer lists them under its
/// coverage, and a plan nests each one in the gap of its search.
fn reasons(value: &Value) -> Vec<String> {
    let Some(gaps) = value["coverage"]["gaps"].as_array() else {
        return Vec::new();
    };
    gaps.iter()
        .map(|gap| {
            let held = if gap["gap"].is_null() {
                &gap["reason"]
            } else {
                &gap["gap"]["reason"]
            };
            text(held).to_owned()
        })
        .collect()
}

fn decorator_gaps(value: &Value) -> usize {
    reasons(value)
        .iter()
        .filter(|reason| reason.contains("decorators"))
        .count()
}

#[test]
fn a_nest_service_method_is_renamed_through_the_decorator_of_its_class() {
    let root = workspace(
        &[
            ("src/users.service.ts", SERVICE),
            ("src/consumer.ts", CONSUMER),
        ],
        false,
    );
    let (status, value) = rename(
        &root,
        "src/users.service.ts#UsersService.findByEmail",
        "findActiveByEmail",
    );
    assert_eq!(status, Some(0), "{value}");
    assert_eq!(decorator_gaps(&value), 0, "{value}");
    assert_eq!(list(&value["value"]["plan"]["edits"]).len(), 2, "{value}");
}

#[test]
fn a_method_that_nest_calls_by_name_keeps_the_decorator_gap_on_rename() {
    let hooked = SERVICE.replace(
        "findByEmail(email: string): string {\n    return email;\n  }",
        "onModuleInit(): void {}",
    );
    let root = workspace(&[("src/users.service.ts", &hooked)], false);
    let (status, value) = rename(
        &root,
        "src/users.service.ts#UsersService.onModuleInit",
        "start",
    );
    assert_eq!(status, Some(2), "{value}");
    assert_eq!(decorator_gaps(&value), 1, "{value}");
}

#[test]
fn a_validated_dto_that_nothing_refers_to_may_be_deleted_whole() {
    let root = workspace(&[("src/user.dto.ts", DTO)], false);
    let (_, value) = can_delete(&root, "src/user.dto.ts#UserDto");
    assert_eq!(value["kind"], "answered", "{value}");
    assert_eq!(
        value["value"]["references"],
        serde_json::json!([]),
        "{value}"
    );
}

#[test]
fn a_decorator_that_no_framework_table_owns_keeps_the_dto_a_gap() {
    let planted = DTO
        .replace("  @IsNotEmpty()\n", "  @IsNotEmpty()\n  @Mine()\n")
        .replace(
            "export class",
            "declare function Mine(): PropertyDecorator;\nexport class",
        );
    let root = workspace(&[("src/user.dto.ts", &planted)], false);
    let (status, value) = can_delete(&root, "src/user.dto.ts#UserDto");
    assert_eq!(status, Some(2), "{value}");
    assert_eq!(decorator_gaps(&value), 1, "{value}");
}

#[test]
fn a_dto_field_keeps_its_gap_because_the_validator_reads_it_by_name() {
    let root = workspace(&[("src/user.dto.ts", DTO)], false);
    let (_, deleted) = can_delete(&root, "src/user.dto.ts#UserDto.id");
    let (_, renamed) = rename(&root, "src/user.dto.ts#UserDto.id", "key");
    assert_eq!(decorator_gaps(&deleted), 1, "{deleted}");
    assert_eq!(decorator_gaps(&renamed), 1, "{renamed}");
}

#[test]
fn a_route_handler_is_never_judged_deletable_though_its_name_is_free() {
    let root = workspace(&[("src/home.controller.ts", CONTROLLER)], false);
    let target = "src/home.controller.ts#HomeController.appInfo";
    let (status, deleted) = can_delete(&root, target);
    assert_eq!(status, Some(2), "{deleted}");
    assert_eq!(decorator_gaps(&deleted), 1, "{deleted}");
    let (_, renamed) = rename(&root, target, "info");
    assert_eq!(decorator_gaps(&renamed), 0, "{renamed}");
}

#[test]
fn a_typeorm_migration_is_never_judged_deletable_though_no_reference_names_it() {
    let migration = "import { MigrationInterface, QueryRunner } from 'typeorm';\n\nexport class CreateUser1 implements MigrationInterface {\n  async up(runner: QueryRunner): Promise<void> {\n    await runner.query('select 1');\n  }\n}\n";
    let root = workspace(&[("src/migrations/1-create-user.ts", migration)], false);
    let (status, value) = can_delete(&root, "src/migrations/1-create-user.ts#CreateUser1");
    assert_eq!(status, Some(2), "{value}");
    assert!(
        reasons(&value)
            .iter()
            .any(|reason| reason.contains("TypeORM loads")),
        "{value}"
    );
}
