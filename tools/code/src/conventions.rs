//! Which frameworks a workspace uses, and which files the pinned Fallow reports that they reach.
//!
//! A framework is detected from the packages that `package.json` declares. Fallow reports the
//! files a framework reaches (an Expo route, a Next.js page, a Convex function) only when the
//! packages are installed and the framework's own files are present. So a detected framework
//! without a usable report is a gap of the answer, never an empty list.

use std::collections::BTreeSet;
use std::path::Path;

use code_contract::{EvidenceSource, FrameworkUse, Gap, Limit, Origin, Provider, WorkspacePath};

pub(crate) mod dead_code;
pub(crate) mod decorators;
pub(crate) mod django;
pub(crate) mod generated;
mod kept;
mod packages;
mod program;
mod rails;
pub(crate) use program::availability;
pub(crate) use rails::reaches;
pub(crate) mod reach;
mod report;
mod run;

/// The targets the package manifest declares for each public entry name.
pub(crate) fn package_entry_points(source: &[u8]) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    packages::entry_points(source)
}

/// The names of the packages whose manifests the workspace holds: an import of any other bare
/// package cannot reach a file of the workspace. None when a manifest cannot be read.
pub(crate) fn package_names(root: &Path, stop: &dyn Fn() -> bool) -> Option<BTreeSet<String>> {
    packages::package_names(root, stop)
}

/// Whether a `package.json` declares `package` among its dependencies.
pub(crate) fn declares_package(manifest: &[u8], package: &str) -> bool {
    packages::declares(manifest, package)
}

/// Mandatory plugin checks when a project declares a framework. This is not a
/// whitelist. The installed Fallow report owns discovery of all active plugins.
const FRAMEWORKS: &[Framework] = &[
    Framework {
        package: "expo-router",
        plugin: "expo-router",
        needs: Some(Needs { paths: &["app.json", "app.config.ts", "app.config.js"], install: "create app.json" }),
    },
    Framework::new("next", "nextjs"),
    Framework { package: "astro", plugin: "astro", needs: Some(Needs { paths: &[".astro"], install: "astro sync" }) },
    Framework::new("convex", "convex"),
    Framework::new("@sveltejs/kit", "sveltekit"),
    Framework::new("nuxt", "nuxt"),
    Framework::new("@remix-run/react", "remix"),
    Framework::new("@remix-run/node", "remix"),
    Framework::new("@react-router/dev", "react-router"),
    Framework::new("@tanstack/react-router", "tanstack-router"),
    Framework::new("@tanstack/solid-router", "tanstack-router"),
    Framework::new("@tanstack/react-start", "tanstack-router"),
    Framework::new("@tanstack/solid-start", "tanstack-router"),
    Framework::new("@solidjs/start", "solid-start"),
    Framework::new("@builder.io/qwik-city", "qwik"),
    Framework::new("gatsby", "gatsby"),
    Framework::new("@nestjs/core", "nestjs"),
    Framework::new("@angular/core", "angular"),
    Framework::new("@docusaurus/core", "docusaurus"),
    Framework::new("expo", "expo"),
];

/// The lock files that name a package manager, and the install command of each.
const INSTALLS: [(&str, &str); 4] = [
    ("bun.lock", "bun install"),
    ("bun.lockb", "bun install"),
    ("pnpm-lock.yaml", "pnpm install"),
    ("yarn.lock", "yarn install"),
];

struct Framework {
    package: &'static str,
    plugin: &'static str,
    needs: Option<Needs>,
}

impl Framework {
    const fn new(package: &'static str, plugin: &'static str) -> Self {
        Self { package, plugin, needs: None }
    }
}

/// The paths, any one of which a framework's plugin reads its files from. Without one Fallow
/// reports none, and it does not say so, so Code Belt names the first and the command that makes it.
struct Needs {
    paths: &'static [&'static str],
    install: &'static str,
}

/// What the convention source says the workspace's frameworks reach.
#[derive(Debug, Default)]
pub(crate) struct Frameworks {
    uses: Vec<FrameworkUse>,
    limits: Vec<Limit>,
    unread: Vec<Gap>,
}

impl Frameworks {
    /// The framework uses of the files that `keep` accepts, in the order of the report.
    pub(crate) fn uses_where(&self, keep: impl Fn(&WorkspacePath) -> bool) -> Vec<FrameworkUse> {
        self.uses
            .iter()
            .filter(|found| keep(&found.file))
            .cloned()
            .collect()
    }

    /// The gaps of a workspace that declares no framework Code Belt knows, when the program that
    /// would find another one, or the packages it reads, are missing. Only a verdict that nothing
    /// uses a declaration needs it.
    pub(crate) fn unread(&self) -> &[Gap] {
        &self.unread
    }

    /// The kinds of use that the answers name when a convention source was read.
    pub(crate) fn limits(&self) -> &[Limit] {
        &self.limits
    }
}

/// Consult JavaScript conventions for mixed scopes, but keep a Rust-only
/// declaration or impact question independent of package installation. The files that Rails
/// reaches by its conventions are uses too.
pub(crate) fn for_sources<'a>(
    root: &Path,
    files: impl IntoIterator<Item = &'a WorkspacePath>,
    stop: &dyn Fn() -> bool,
) -> (Frameworks, Vec<Gap>) {
    use crate::provider::Language;

    let files: Vec<&WorkspacePath> = files.into_iter().collect();
    if files
        .iter()
        .all(|file| Language::of(Path::new(file.as_str())) == Some(Language::Rust))
    {
        return (Frameworks::default(), Vec::new());
    }
    let (mut frameworks, mut gaps) = read(root, stop);
    gaps.append(&mut frameworks.unread);
    frameworks.uses.extend(rails::uses(root, files));
    (frameworks, gaps)
}

/// Reads what the convention sources say about the frameworks of the workspace, and the gaps that
/// keep an answer from being complete. A workspace with no framework, or with no `package.json`,
/// has no uses and no gap. What Fallow could not read is a gap of every answer where the project
/// declares a framework that Code Belt knows. Otherwise only a verdict that nothing uses a
/// declaration needs it: each place that spells a name has its own verdict or its own gap.
pub(crate) fn read(root: &Path, stop: &dyn Fn() -> bool) -> (Frameworks, Vec<Gap>) {
    let (declared, mut gaps) = packages::declared(root, stop);
    if stop() || (declared.required.is_empty() && !declared.dependencies) {
        return (Frameworks::default(), gaps);
    }
    let (mut frameworks, missing) =
        fallow(root, &declared.required, stop).unwrap_or_else(|missing| (Frameworks::default(), missing));
    if !declared.required.is_empty() {
        gaps.extend(missing);
    } else if !missing.is_empty() {
        frameworks.limits.push(Limit::FrameworkConventionsNotRead);
        frameworks.unread = missing;
    }
    (frameworks, gaps)
}

/// Runs the pinned Fallow for the frameworks when the packages and the program are present. `Err`
/// holds the gaps that keep it from running; `Ok` holds its uses and the gaps that it leaves.
fn fallow(root: &Path, frameworks: &[packages::Enabled], stop: &dyn Fn() -> bool) -> Result<(Frameworks, Vec<Gap>), Vec<Gap>> {
    let program::Fallow { path, provider } = program::resolve(root).map_err(|gap| vec![gap])?;
    let mut gaps = missing_needs(root, frameworks, &provider);
    let plugins = frameworks
        .iter()
        .map(|item| item.framework.plugin)
        .collect();
    match report(&path, root, &plugins, &provider, stop) {
        Ok((uses, more)) => {
            gaps.extend(more);
            let limits = (!uses.is_empty())
                .then_some(Limit::FrameworkExportsNotListed)
                .into_iter()
                .collect();
            Ok((Frameworks { uses, limits, unread: Vec::new() }, gaps))
        }
        Err(reason) => {
            gaps.push(unavailable(
                &format!(
                    "{} (its report could not be read: {reason})",
                    name_of(&provider)
                ),
                "fix the cause that the program names, then ask again".to_owned(),
            ));
            Ok((Frameworks::default(), gaps))
        }
    }
}

/// The framework uses that the pinned Fallow reports, and the gaps of a detected framework whose
/// plugin it does not activate. `Err` names why the report cannot be trusted.
fn report(
    program: &Path,
    root: &Path,
    frameworks: &BTreeSet<&str>,
    provider: &Provider,
    stop: &dyn Fn() -> bool,
) -> Result<(Vec<FrameworkUse>, Vec<Gap>), String> {
    let stdout = run::list(program, provider, root, stop)?;
    let report = report::parse(&stdout)?;
    let mut gaps = inactive(&report, frameworks, provider);
    gaps.extend(degraded(root, &report, provider));
    let origin = Origin { source: EvidenceSource::ConventionSource, program: provider.clone() };
    // Package exports, scripts and the default index are separate evidence.
    // Only attribute an entry to a plugin the very same report says is active.
    let plugins: BTreeSet<_> = report
        .plugins
        .iter()
        .map(|plugin| plugin.name.as_str())
        .collect();
    let mut uses = Vec::new();
    for entry in report
        .entry_points
        .into_iter()
        .filter(|entry| plugins.contains(entry.source.as_str()))
    {
        match entry.file(provider) {
            Ok(file) => uses.push(FrameworkUse { framework: entry.source, file, origin: origin.clone() }),
            Err(gap) => gaps.push(gap),
        }
    }
    Ok((uses, gaps))
}

/// The detected frameworks whose plugin the report does not name.
fn inactive(report: &report::Report, frameworks: &BTreeSet<&str>, provider: &Provider) -> Vec<Gap> {
    frameworks
        .iter()
        .filter(|plugin| !report.plugins.iter().any(|active| active.name == **plugin))
        .map(|plugin| {
            unavailable(
                &format!("{} (plugin {plugin} is not active)", name_of(provider)),
                "check the framework's package and configuration".to_owned(),
            )
        })
        .collect()
}

/// Fallow's diagnostics, by kind and reason, that degrade its unused-code report but cannot hide a
/// framework use. A hidden folder that Fallow does not traverse: Code Belt reads that folder's sources
/// and their imports itself. A plugin pattern that Fallow cannot translate (Playwright's
/// `testMatch` regular expression): Fallow then treats every script file below the folder as an
/// entry point, so it reports more uses, never fewer.
const WIDENS_ONLY: &[(&str, Option<&str>)] = &[
    ("skipped-source-dotdir", None),
    ("plugin-config-unreadable", Some("regex-not-translated")),
];

/// Whether a diagnostic of kind `kind` with `detail` as its reason only widens the uses Fallow reports.
fn widens_only(kind: &str, detail: Option<&str>) -> bool {
    WIDENS_ONLY
        .iter()
        .any(|(widening, reason)| *widening == kind && reason.is_none_or(|reason| detail == Some(reason)))
}

/// The gaps of what Fallow says degrades its analysis: without installed packages, a plugin that
/// activates on an installed package stays inactive, so its uses go unreported.
fn degraded<'r>(root: &'r Path, report: &'r report::Report, provider: &'r Provider) -> impl Iterator<Item = Gap> + 'r {
    report
        .workspace_diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.degrades_analysis && !widens_only(&diagnostic.kind, diagnostic.reason.as_deref()))
        .map(move |diagnostic| match diagnostic.kind.as_str() {
            "node-modules-missing" => unavailable(
                "node_modules",
                install_command(|lock| root.join(lock).is_file()).to_owned(),
            ),
            _ => unavailable(
                &format!("{} ({})", name_of(provider), diagnostic.message),
                "fix the cause that the program names, then ask again".to_owned(),
            ),
        })
}

/// The gaps of the frameworks whose plugin reads a path that the project does not have.
fn missing_needs(root: &Path, frameworks: &[packages::Enabled], provider: &Provider) -> Vec<Gap> {
    frameworks
        .iter()
        .filter_map(|item| {
            let needs = item.framework.needs.as_ref()?;
            let found = needs.paths.iter().any(|path| {
                root.join(item.directory.join(path))
                    .canonicalize()
                    .is_ok_and(|place| place.starts_with(root))
            });
            let first = item.directory.join(needs.paths.first()?);
            (!found).then_some((item.framework.plugin, first, needs.install))
        })
        .map(|(plugin, path, install)| {
            unavailable(
                &format!(
                    "{} (plugin {plugin} reads {}, which is missing)",
                    name_of(provider),
                    path.display()
                ),
                install.to_owned(),
            )
        })
        .collect()
}

fn name_of(provider: &Provider) -> String {
    format!("{} {}", provider.name, provider.version)
}

/// The gap of a source that could not give evidence: what is missing, and the command that gets it.
fn unavailable(program: &str, install: String) -> Gap {
    Gap::EvidenceSourceUnavailable { source: EvidenceSource::ConventionSource, program: program.to_owned(), install }
}

/// The install command of the package manager whose lock file the workspace keeps. Without one,
/// npm is the install that the manifest can always use.
fn install_command(has_lock: impl Fn(&str) -> bool) -> &'static str {
    INSTALLS
        .iter()
        .find(|(lock, _)| has_lock(lock))
        .map_or("npm install", |(_, command)| command)
}

#[cfg(test)]
mod tests;
