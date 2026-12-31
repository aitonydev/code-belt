use code_contract::WorkspacePath;

use super::{Accounting, Purpose, any_names_data_rest, derives_query, loaded_by_path, names_data_rest, unaccounted};
use crate::syntax::outline::{Outline, outline};

const NEST_IMPORTS: &str = "import { Injectable, Controller, Get } from '@nestjs/common';\n";

fn read(name: &str, text: &str) -> Outline {
    let file = WorkspacePath::parse(name).expect("a path");
    outline(text, &file).expect("the text parses")
}

fn typescript(text: &str) -> Outline {
    read("src/case.ts", text)
}

fn java(text: &str) -> Outline {
    read("src/Case.java", text)
}

fn start_of(outline: &Outline, name: &str) -> usize {
    let found = outline
        .walk()
        .into_iter()
        .find(|(path, _)| path.join(".") == name);
    found
        .unwrap_or_else(|| panic!("{name} is declared"))
        .1
        .start
}

fn accounting(purpose: Purpose) -> Accounting {
    Accounting { purpose, data_rest: false }
}

/// How many decorators of `name` the table leaves unaccounted for.
fn left(outline: &Outline, name: &str, purpose: Purpose) -> usize {
    unaccounted(outline, start_of(outline, name), accounting(purpose)).len()
}

const SERVICE: &str = "@Injectable()\nexport class UsersService {\n  findByEmail(email: string) { return email; }\n}\n";

#[test]
fn a_member_of_a_nest_service_may_be_renamed_and_deleted_unreferenced() {
    let outline = typescript(&format!("{NEST_IMPORTS}{SERVICE}"));
    assert_eq!(left(&outline, "UsersService.findByEmail", Purpose::Name), 0);
    assert_eq!(
        left(&outline, "UsersService.findByEmail", Purpose::Existence),
        0
    );
}

#[test]
fn the_class_of_a_nest_service_keeps_its_name_but_may_be_deleted_unreferenced() {
    let outline = typescript(&format!("{NEST_IMPORTS}{SERVICE}"));
    assert_eq!(left(&outline, "UsersService", Purpose::Name), 1);
    assert_eq!(left(&outline, "UsersService", Purpose::Existence), 0);
}

#[test]
fn a_decorator_that_nest_does_not_own_stays_unaccounted() {
    let local = typescript(
        "function Injectable() { return (target: unknown) => target; }\n@Injectable()\nexport class Local {\n  run() {}\n}\n",
    );
    assert_eq!(left(&local, "Local.run", Purpose::Name), 1);
    let other = typescript("import { Injectable } from 'tsyringe';\n@Injectable()\nexport class Other {\n  run() {}\n}\n");
    assert_eq!(left(&other, "Other.run", Purpose::Name), 1);
    let entity = typescript(&format!(
        "{NEST_IMPORTS}import {{ Entity }} from 'typeorm';\n@Entity()\n@Injectable()\nexport class Row {{\n  run() {{}}\n}}\n"
    ));
    assert_eq!(left(&entity, "Row.run", Purpose::Name), 1);
    assert_eq!(left(&entity, "Row", Purpose::Existence), 1);
}

#[test]
fn an_alias_of_a_nest_decorator_is_the_nest_decorator() {
    let outline = typescript(
        "import { Injectable as Service } from '@nestjs/common';\n@Service()\nexport class Aliased {\n  run() {}\n}\n",
    );
    assert_eq!(left(&outline, "Aliased.run", Purpose::Name), 0);
}

#[test]
fn a_name_that_nest_calls_is_never_accounted() {
    for hook in [
        "onModuleInit",
        "canActivate",
        "validate",
        "createTypeOrmOptions",
    ] {
        let outline = typescript(&format!(
            "{NEST_IMPORTS}@Injectable()\nexport class Hooked {{\n  {hook}() {{}}\n}}\n"
        ));
        assert_eq!(
            left(&outline, &format!("Hooked.{hook}"), Purpose::Name),
            1,
            "{hook}"
        );
        assert_eq!(
            left(&outline, &format!("Hooked.{hook}"), Purpose::Existence),
            1,
            "{hook}"
        );
    }
}

#[test]
fn a_class_with_a_supertype_may_have_its_members_called_by_the_base() {
    let outline = typescript(&format!(
        "{NEST_IMPORTS}import {{ PassportStrategy }} from '@nestjs/passport';\n@Injectable()\nexport class JwtStrategy extends PassportStrategy(Strategy) {{\n  verify(payload: unknown) {{ return payload; }}\n}}\n"
    ));
    assert_eq!(left(&outline, "JwtStrategy.verify", Purpose::Name), 1);
}

const DTO: &str = "import { ApiProperty } from '@nestjs/swagger';\nimport { IsNotEmpty } from 'class-validator';\nexport class UserDto {\n  @ApiProperty({ type: String })\n  @IsNotEmpty()\n  id: string;\n}\n";

#[test]
fn a_validated_dto_is_deleted_whole_but_its_field_name_is_the_contract() {
    let outline = typescript(DTO);
    assert_eq!(left(&outline, "UserDto", Purpose::Existence), 0);
    assert_eq!(left(&outline, "UserDto.id", Purpose::Name), 2);
    assert_eq!(left(&outline, "UserDto.id", Purpose::Existence), 2);
}

#[test]
fn one_decorator_that_nobody_owns_keeps_the_whole_class_a_gap() {
    let outline = typescript(&DTO.replace("  @IsNotEmpty()\n", "  @IsNotEmpty()\n  @Mine()\n"));
    assert_eq!(left(&outline, "UserDto", Purpose::Existence), 1);
}

#[test]
fn a_route_handler_may_be_renamed_but_is_reached_by_the_router() {
    let outline = typescript(&format!(
        "{NEST_IMPORTS}@Controller()\nexport class Home {{\n  @Get()\n  appInfo() {{ return 1; }}\n}}\n"
    ));
    assert_eq!(left(&outline, "Home.appInfo", Purpose::Name), 0);
    assert_eq!(left(&outline, "Home.appInfo", Purpose::Existence), 1);
}

#[test]
fn a_swagger_operation_keeps_the_method_name_because_it_names_the_operation() {
    let outline = typescript(&format!(
        "{NEST_IMPORTS}import {{ ApiOkResponse }} from '@nestjs/swagger';\n@Controller()\nexport class Home {{\n  @Get()\n  @ApiOkResponse()\n  appInfo() {{ return 1; }}\n}}\n"
    ));
    assert_eq!(left(&outline, "Home.appInfo", Purpose::Name), 1);
}

#[test]
fn python_decorators_are_never_accounted() {
    let outline = read("src/case.py", "@app.get('/')\ndef handler():\n    pass\n");
    assert_eq!(left(&outline, "handler", Purpose::Name), 1);
}

const REPOSITORY: &str = "import org.springframework.data.jpa.repository.JpaRepository;\nimport org.springframework.data.jpa.repository.Query;\n\npublic interface PetTypeRepository extends JpaRepository<PetType, Integer> {\n\t@Query(\"SELECT ptype FROM PetType ptype ORDER BY ptype.name\")\n\tList<PetType> findPetTypes();\n\n\tList<PetType> findByName(String name);\n}\n";

#[test]
fn a_spring_data_method_with_a_declared_query_may_be_renamed() {
    let outline = java(REPOSITORY);
    assert_eq!(
        left(&outline, "PetTypeRepository.findPetTypes", Purpose::Name),
        0
    );
    assert!(!derives_query(
        &outline,
        start_of(&outline, "PetTypeRepository.findPetTypes")
    ));
}

#[test]
fn a_spring_data_method_without_a_query_has_its_name_as_the_query() {
    let outline = java(REPOSITORY);
    assert!(derives_query(
        &outline,
        start_of(&outline, "PetTypeRepository.findByName")
    ));
}

#[test]
fn a_declared_query_does_not_free_the_name_where_spring_data_rest_publishes_it() {
    let outline = java(REPOSITORY);
    let published = Accounting { purpose: Purpose::Name, data_rest: true };
    assert_eq!(
        unaccounted(
            &outline,
            start_of(&outline, "PetTypeRepository.findPetTypes"),
            published
        )
        .len(),
        1
    );
}

#[test]
fn a_declared_query_is_not_a_reason_to_delete_the_method() {
    let outline = java(REPOSITORY);
    assert_eq!(
        left(
            &outline,
            "PetTypeRepository.findPetTypes",
            Purpose::Existence
        ),
        1
    );
}

#[test]
fn a_query_annotation_that_is_not_spring_datas_or_holds_no_query_text_is_not_accounted() {
    let unimported = REPOSITORY.replace(
        "import org.springframework.data.jpa.repository.Query;\n",
        "",
    );
    assert_eq!(
        left(
            &java(&unimported),
            "PetTypeRepository.findPetTypes",
            Purpose::Name
        ),
        1
    );
    let named = REPOSITORY.replace(
        "@Query(\"SELECT ptype FROM PetType ptype ORDER BY ptype.name\")",
        "@Query(name = \"PetType.all\")",
    );
    let outline = java(&named);
    assert_eq!(
        left(&outline, "PetTypeRepository.findPetTypes", Purpose::Name),
        1
    );
    assert!(derives_query(
        &outline,
        start_of(&outline, "PetTypeRepository.findPetTypes")
    ));
}

#[test]
fn a_qualified_query_annotation_is_read_through_its_written_module() {
    let qualified = REPOSITORY
        .replace(
            "import org.springframework.data.jpa.repository.Query;\n",
            "",
        )
        .replace("@Query(", "@org.springframework.data.jpa.repository.Query(");
    assert_eq!(
        left(
            &java(&qualified),
            "PetTypeRepository.findPetTypes",
            Purpose::Name
        ),
        0
    );
}

#[test]
fn an_interface_that_extends_nothing_of_spring_data_derives_no_query() {
    let outline = java(
        "import java.util.Comparator;\nimport java.util.List;\npublic interface Plain extends Comparator<String> {\n\tList<String> findByName(String name);\n}\n",
    );
    assert!(!derives_query(
        &outline,
        start_of(&outline, "Plain.findByName")
    ));
}

#[test]
fn a_file_that_typeorm_loads_by_a_glob_or_the_cli_is_marked_by_what_it_imports() {
    let migration = typescript(
        "import { MigrationInterface, QueryRunner } from 'typeorm';\nexport class CreateUser1 implements MigrationInterface {\n  async up(runner: QueryRunner) {}\n}\n",
    );
    assert!(loaded_by_path(&migration));
    let source = typescript(
        "import { DataSource } from 'typeorm';\nexport const AppDataSource = new DataSource({ type: 'postgres' });\n",
    );
    assert!(loaded_by_path(&source));
    let aliased =
        typescript("import { DataSource as Source } from 'typeorm';\nexport const Other = new Source({ type: 'postgres' });\n");
    assert!(loaded_by_path(&aliased));
    let service =
        typescript("import { Repository } from 'typeorm';\nimport { DataSource } from './my-own';\nexport class Plain {}\n");
    assert!(!loaded_by_path(&service));
}

#[test]
fn a_build_file_names_spring_data_rest_by_its_artifact() {
    assert!(names_data_rest(
        "<artifactId>spring-boot-starter-data-rest</artifactId>"
    ));
    assert!(names_data_rest(
        "implementation(\"org.springframework.data:spring-data-rest-webmvc\")"
    ));
    assert!(!names_data_rest(
        "<artifactId>spring-boot-starter-data-jpa</artifactId>"
    ));
}

#[test]
fn spring_data_rest_in_any_build_file_or_an_unreadable_one_counts() {
    let root = Some("<project><modules><module>api</module></modules></project>".to_owned());
    let module = Some("<dependency><artifactId>spring-boot-starter-data-rest</artifactId></dependency>".to_owned());
    assert!(!any_names_data_rest([root.clone()]));
    assert!(any_names_data_rest([root.clone(), module]));
    assert!(any_names_data_rest([root, None]));
    assert!(!any_names_data_rest(Vec::new()));
}

#[test]
fn an_interface_whose_supertype_this_file_does_not_place_may_derive_its_queries() {
    // `BaseRepo` of the same package may extend `JpaRepository`.
    let outline = java(
        "import java.util.List;\npublic interface UserRepo extends BaseRepo<User> {\n\tList<User> findByEmail(String email);\n}\n",
    );
    assert!(derives_query(
        &outline,
        start_of(&outline, "UserRepo.findByEmail")
    ));
    let class = java("public class Store extends Base {\n\tpublic String findByEmail(String email) { return email; }\n}\n");
    assert!(!derives_query(
        &class,
        start_of(&class, "Store.findByEmail")
    ));
}

#[test]
fn a_method_of_a_persisted_type_that_is_no_property_may_be_renamed() {
    let entity = |module: &str| {
        java(&format!(
            "import {module}.Column;\nimport {module}.Entity;\nimport {module}.PrePersist;\nimport {module}.Table;\n@Entity\n@Table(name = \"owners\")\npublic class Owner extends Person {{\n\t@Column\n\tprivate String address;\n\tpublic void addPet(Pet pet) {{ }}\n\tpublic String issue() {{ return address; }}\n\tpublic String getAddress() {{ return address; }}\n\tpublic boolean isNew() {{ return true; }}\n\t@PrePersist\n\tvoid stamp() {{ }}\n}}\n"
        ))
    };
    for module in ["jakarta.persistence", "javax.persistence"] {
        let outline = entity(module);
        let named = |name| left(&outline, name, Purpose::Name);
        assert_eq!(named("Owner.addPet"), 0, "{module}");
        assert_eq!(named("Owner.issue"), 0, "{module}");
        // JPA reads each of these by its name, or calls it.
        for kept in [
            "Owner.address",
            "Owner.getAddress",
            "Owner.isNew",
            "Owner.stamp",
            "Owner",
        ] {
            assert_ne!(named(kept), 0, "{module}: {kept}");
        }
        assert_ne!(left(&outline, "Owner.addPet", Purpose::Existence), 0);
    }
    assert_ne!(
        left(&entity("com.example"), "Owner.addPet", Purpose::Name),
        0
    );
}

#[test]
fn the_name_of_a_class_is_not_read_by_a_decorator_of_one_of_its_methods() {
    let text = "@method_decorator(login_not_required, name=\"dispatch\")\nclass ConfirmView(View):\n    @method_decorator(tracked)\n    def get(self):\n        pass\n\n@admin.register(Email)\nclass EmailAdmin(ModelAdmin):\n    pass\n";
    let outline = read("src/case.py", text);
    assert_eq!(left(&outline, "ConfirmView", Purpose::Name), 0);
    // The decorator that this one applies is any function, and may keep the method.
    assert_eq!(left(&outline, "ConfirmView.get", Purpose::Name), 1);
    assert_eq!(left(&outline, "EmailAdmin", Purpose::Name), 1);
}
