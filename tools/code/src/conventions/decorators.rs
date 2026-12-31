//! Which decorators and annotations a framework owns, and what each one accounts for.
//!
//! Fallow's `NestJS` plugin reports the files that Nest reaches and nothing about a decorator, and
//! it treats every decorated class member as framework-managed (its `gotchas.md`, "Class members
//! with decorators"). So no installed tool says what a decorator does with the declaration that it
//! marks, and this table is the hand-built part that says it, for the decorators of `NestJS`, its
//! validation and serialisation libraries, and the annotations of Spring Data's declared queries
//! and of the types that JPA persists.
//! A decorator that the table does not name stays a gap, as before.
//!
//! A decorator accounts for one of two questions about a declaration:
//!
//! - **Name:** no framework use depends on the name of the member, so a rename that the compiler
//!   carries through every reference keeps the program's behaviour. Only a member qualifies; a
//!   class name is also a database table, an `OpenAPI` schema and a dependency token.
//! - **Existence:** nothing reaches the declaration once no code refers to it, so deleting it
//!   leaves nothing of the framework without its target. A class qualifies when every decorator
//!   in it is in the table; a member qualifies only when no decorator of its own marks it, because
//!   a router or a validator reaches a decorated member without a reference.

use crate::syntax::outline::{Item, Mark, Outline, Site};

/// What the caller asks the decorators to account for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Purpose {
    Name,
    Existence,
}

/// The question and the facts of the project that bound the table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Accounting {
    pub purpose: Purpose,
    /// Spring Data REST is a dependency of the project: it publishes every repository query method
    /// under its own name.
    pub data_rest: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// Names no member and reads no member name. Documented in the rule's source.
    Free,
    /// Metadata of one member that the framework reads by the member's own name, such as the key
    /// of a validated field.
    Named,
    /// Marks a type whose fields and accessors the framework reads by name, and no other method.
    Properties,
}

struct Rule {
    module: &'static str,
    /// The exported names it covers; empty covers every export of the module.
    names: &'static [&'static str],
    role: Role,
    /// Covers the decorator only when its first argument is a string literal.
    literal: bool,
    /// Does not hold where Spring Data REST publishes the member by name.
    published_by_rest: bool,
}

const fn rule(module: &'static str, names: &'static [&'static str], role: Role) -> Rule {
    Rule { module, names, role, literal: false, published_by_rest: false }
}

/// Spring Data's declared query: `@Query("...")` takes precedence over a query derived from the
/// method name (Spring Data Commons, "Query Lookup Strategies": `CREATE_IF_NOT_FOUND` uses a
/// declared query first), so the name is not the query. Each store module shares that lookup.
const fn declared(module: &'static str) -> Rule {
    Rule { module, names: &["Query"], role: Role::Free, literal: true, published_by_rest: true }
}

/// The modules whose `Query` is a declared query of Spring Data.
const DECLARED_QUERY_MODULES: [&str; 4] = [
    "org.springframework.data.jpa.repository",
    "org.springframework.data.mongodb.repository",
    "org.springframework.data.jdbc.repository.query",
    "org.springframework.data.r2dbc.repository",
];

/// The annotations of a type that JPA persists. It reads the name of each field, or of each getter
/// and setter, as the name of a property, and calls another method only where an annotation of the
/// method's own says so (Jakarta Persistence 3.2, 2.2 "Persistent Fields and Properties", 3.6
/// "Entity Listeners and Callback Methods").
const PERSISTED: [&str; 4] = ["Entity", "Table", "MappedSuperclass", "Embeddable"];

const RULES: [Rule; 11] = [
    // https://docs.nestjs.com/providers, /controllers, /modules, /guards, /pipes: a class is
    // registered by its module's `providers`, `controllers` or `imports` array, a reference; a
    // route is its verb and path, and a parameter decorator names its argument by position.
    rule(
        "@nestjs/common",
        &[
            "Injectable",
            "Controller",
            "Module",
            "Global",
            "Catch",
            "Get",
            "Post",
            "Put",
            "Patch",
            "Delete",
            "Options",
            "Head",
            "All",
            "Sse",
            "HttpCode",
            "Header",
            "Redirect",
            "Render",
            "UseGuards",
            "UseInterceptors",
            "UseFilters",
            "UsePipes",
            "SetMetadata",
            "Version",
            "Body",
            "Param",
            "Query",
            "Req",
            "Request",
            "Res",
            "Response",
            "Headers",
            "Ip",
            "Session",
            "HostParam",
            "UploadedFile",
            "UploadedFiles",
            "Inject",
            "Optional",
        ],
        Role::Free,
    ),
    // https://docs.nestjs.com/openapi/decorators: class-level documentation; an operation's
    // identifier defaults to the controller and method names, so the others are `Named`.
    rule(
        "@nestjs/swagger",
        &[
            "ApiTags",
            "ApiBearerAuth",
            "ApiExtraModels",
            "ApiExcludeController",
            "ApiExcludeEndpoint",
        ],
        Role::Free,
    ),
    rule(
        "@nestjs/swagger",
        &[
            "ApiProperty",
            "ApiPropertyOptional",
            "ApiResponseProperty",
            "ApiHideProperty",
            "ApiOperation",
            "ApiResponse",
            "ApiOkResponse",
            "ApiCreatedResponse",
            "ApiAcceptedResponse",
            "ApiNoContentResponse",
            "ApiBadRequestResponse",
            "ApiUnauthorizedResponse",
            "ApiForbiddenResponse",
            "ApiNotFoundResponse",
            "ApiParam",
            "ApiQuery",
            "ApiBody",
            "ApiConsumes",
            "ApiProduces",
            "ApiHeader",
        ],
        Role::Named,
    ),
    // https://github.com/typestack/class-validator#usage and class-transformer: the name of a
    // property is the key of the plain object that is validated or transformed.
    rule("class-validator", &[], Role::Named),
    rule("class-transformer", &[], Role::Named),
    declared(DECLARED_QUERY_MODULES[0]),
    declared(DECLARED_QUERY_MODULES[1]),
    declared(DECLARED_QUERY_MODULES[2]),
    declared(DECLARED_QUERY_MODULES[3]),
    rule("jakarta.persistence", &PERSISTED, Role::Properties),
    rule("javax.persistence", &PERSISTED, Role::Properties),
];

/// Whether a member is a method whose name is not that of a getter or a setter. A supertype may
/// still call it, and the language server carries a rename through what it overrides.
fn is_no_property(member: &Item) -> bool {
    let accessor = ["get", "is", "set"].iter().any(|prefix| {
        member
            .name
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with(|first: char| !first.is_lowercase()))
    });
    member.kind == code_contract::SymbolKind::Method && !accessor
}

/// The names that Nest calls on an object by their spelling, whether or not the class says that it
/// implements the interface: the lifecycle hooks, and the method of a guard, an interceptor, a
/// pipe, a filter, a middleware and a Passport strategy.
const CALLED_BY_NEST: [&str; 12] = [
    "onModuleInit",
    "onModuleDestroy",
    "onApplicationBootstrap",
    "onApplicationShutdown",
    "beforeApplicationShutdown",
    "canActivate",
    "intercept",
    "transform",
    "catch",
    "use",
    "validate",
    "resolve",
];

fn called_by_nest(name: &str) -> bool {
    let factory = name.starts_with("create") && name.ends_with("Options");
    factory || CALLED_BY_NEST.contains(&name)
}

/// The place of each declaration that the outline holds, with the type that holds it.
fn declared_at(outline: &Outline, start: usize) -> Option<(&Item, Option<&Item>)> {
    outline.items.iter().find_map(|item| {
        if item.start == start {
            return Some((item, None));
        }
        item.members
            .iter()
            .find(|member| member.start == start)
            .map(|member| (member, Some(item)))
    })
}

/// The rule that covers a decorator, through the module its name was imported from.
fn rule_of<'r>(outline: &Outline, mark: &Mark) -> Option<&'r Rule> {
    let name = mark.name.as_deref()?;
    let (module, exported) = match &mark.module {
        Some(module) => (module.as_str(), name),
        None => imported(outline, name)?,
    };
    RULES
        .iter()
        .find(|rule| rule.module == module && (rule.names.is_empty() || rule.names.contains(&exported)))
}

/// The module and the exported name that a name of the file was imported as.
fn imported<'o>(outline: &'o Outline, local: &'o str) -> Option<(&'o str, &'o str)> {
    let import = outline
        .imports
        .iter()
        .find(|import| import.local == local && !import.type_only)?;
    let exported = import.imported.as_deref().unwrap_or(local);
    (!matches!(exported, "default" | "*")).then_some((import.from.as_str(), exported))
}

/// Whether a decorator written before a type says nothing about the members' names: the name of
/// the member is not one that Nest calls, and the type extends nothing, so nothing in a base class
/// or a mixin (`PassportStrategy(Strategy)`) can call a member by its name.
fn members_free(outline: &Outline, member: &Item, holder: &Item) -> bool {
    !called_by_nest(&member.name) && !outline.heritage.contains_key(&holder.start)
}

/// What a decorator must be for the table to account for it, by the kind of declaration, the
/// question and where the decorator stands.
enum Need {
    Never,
    Always,
    /// A rule whose role is `Free`.
    Free,
    /// A `Free` rule, on a type whose members no base class or protocol calls by name.
    FreeWithMembersFree,
}

const fn need(holder: Option<&Item>, purpose: Purpose, site: Site) -> Need {
    match (holder.is_some(), purpose, site) {
        (false, Purpose::Name, _) | (true, Purpose::Existence, Site::Member) => Need::Never,
        (false, Purpose::Existence, Site::Member) => Need::Always,
        (false, Purpose::Existence, Site::Type) | (true, Purpose::Name, Site::Member) => Need::Free,
        (true, _, Site::Type) => Need::FreeWithMembersFree,
    }
}

/// Whether the rule holds for this decorator in this project: a declared query needs its text, and
/// does not hold where Spring Data REST publishes the method by name.
const fn applies(rule: &Rule, mark: &Mark, accounting: Accounting) -> bool {
    (mark.literal || !rule.literal) && !(rule.published_by_rest && accounting.data_rest)
}

/// Whether the table accounts for one decorator of the declaration.
fn accounts(outline: &Outline, mark: &Mark, place: (&Item, Option<&Item>), accounting: Accounting) -> bool {
    rule_of(outline, mark)
        .filter(|rule| applies(rule, mark, accounting))
        .is_some_and(|rule| match rule.role {
            Role::Properties => {
                accounting.purpose == Purpose::Name && place.1.is_some() && mark.site == Site::Type && is_no_property(place.0)
            }
            Role::Free | Role::Named => permits(
                outline,
                rule.role == Role::Free,
                place,
                (mark.site, accounting.purpose),
            ),
        })
}

/// Whether a decorator of a rule that is `free` or not meets what its place and the question need.
fn permits(outline: &Outline, free: bool, (target, holder): (&Item, Option<&Item>), (site, purpose): (Site, Purpose)) -> bool {
    match need(holder, purpose, site) {
        Need::Never => false,
        Need::Always => true,
        Need::Free => free,
        Need::FreeWithMembersFree => free && holder.is_some_and(|holder| members_free(outline, target, holder)),
    }
}

/// The first byte of each decorator of the declaration that the table does not account for.
pub(crate) fn unaccounted(outline: &Outline, declaration: usize, accounting: Accounting) -> Vec<usize> {
    let Some(marked) = outline.decorators.get(&declaration) else {
        return Vec::new();
    };
    let Some(place) = declared_at(outline, declaration) else {
        return marked.clone();
    };
    marked
        .iter()
        .copied()
        .filter(|at| {
            !outline
                .marks
                .get(at)
                .is_some_and(|mark| accounts(outline, mark, place, accounting))
        })
        .collect()
}

/// Whether the declaration is a method that may be of a Spring Data repository and that no
/// annotation gives a query: Spring Data derives the query from the method's name, so the name is
/// the contract. An interface extends Spring Data directly, or through a supertype that this file
/// does not place (one of its own package, or of another file), which may.
pub(crate) fn derives_query(outline: &Outline, declaration: usize) -> bool {
    let Some((member, Some(holder))) = declared_at(outline, declaration) else {
        return false;
    };
    let repository = outline.heritage.get(&holder.start).is_some_and(|bases| {
        bases.iter().any(|module| {
            module
                .as_deref()
                .is_none_or(|module| module.starts_with("org.springframework.data."))
        })
    });
    let queried = outline.decorators.get(&member.start).is_some_and(|marked| {
        marked.iter().any(|at| {
            outline
                .marks
                .get(at)
                .is_some_and(|mark| mark.site == Site::Member && mark.literal && declared_query(outline, mark))
        })
    });
    holder.kind == code_contract::SymbolKind::Interface
        && repository
        && member.kind == code_contract::SymbolKind::Method
        && !queried
}

fn declared_query(outline: &Outline, mark: &Mark) -> bool {
    rule_of(outline, mark).is_some_and(|rule| DECLARED_QUERY_MODULES.contains(&rule.module) && rule.literal)
}

/// The modules whose imports mark a file that `TypeORM` loads by a glob or a path, with no reference
/// to name it: a migration or a subscriber is found by the glob of the data source's options
/// (<https://typeorm.io/docs/migrations/setup>), and the data source itself by the CLI's `-d` path
/// (<https://typeorm.io/docs/data-source/data-source-options>). Neither Fallow's `TypeORM` plugin
/// nor its dead-code report knows either, so a file that imports one of these names is a gap.
const LOADED_BY_PATH: [(&str, &[&str]); 1] = [(
    "typeorm",
    &[
        "DataSource",
        "MigrationInterface",
        "EntitySubscriberInterface",
    ],
)];

/// Whether the file imports a name that marks it as loaded by a path or a glob, so that nothing
/// refers to its declarations.
pub(crate) fn loaded_by_path(outline: &Outline) -> bool {
    outline.imports.iter().any(|import| {
        let name = import.imported.as_deref().unwrap_or(&import.local);
        LOADED_BY_PATH
            .iter()
            .any(|(module, names)| import.from == *module && names.contains(&name))
    })
}

/// The names of the build files of a Java project or module that declare its dependencies.
const BUILD_FILES: [&str; 3] = ["pom.xml", "build.gradle", "build.gradle.kts"];

/// Whether a build file anywhere in the workspace names Spring Data REST: a multi-module build
/// keeps its dependencies in the modules' own files.
pub(crate) fn data_rest(root: &std::path::Path) -> bool {
    any_names_data_rest(
        crate::workspace::entries(root)
            .into_iter()
            .filter_map(|entry| {
                let Ok(entry) = entry else { return Some(None) };
                let build = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| BUILD_FILES.contains(&name));
                build.then(|| std::fs::read_to_string(entry.path()).ok())
            }),
    )
}

/// Whether any build file names Spring Data REST. A build file that cannot be read (`None`)
/// counts as naming it: the guard only removes what the table would account for.
fn any_names_data_rest(builds: impl IntoIterator<Item = Option<String>>) -> bool {
    builds
        .into_iter()
        .any(|text| text.is_none_or(|text| names_data_rest(&text)))
}

/// Whether the text of a build file names a Spring Data REST dependency, such as
/// `spring-boot-starter-data-rest` or `spring-data-rest-webmvc`.
fn names_data_rest(text: &str) -> bool {
    text.contains("data-rest")
}

#[cfg(test)]
mod tests;
