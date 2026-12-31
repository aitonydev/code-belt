use super::packages::detected;
use super::*;

#[test]
fn a_manifest_names_each_known_framework_it_declares_and_no_other() {
    let manifest = r#"{
        "dependencies": { "expo-router": "4.0.0", "react": "18.3.1" },
        "devDependencies": { "astro": "5.0.0", "left-pad": "1.0.0" }
    }"#;
    assert_eq!(detected(manifest).ok(), Some(vec!["expo-router", "astro"]));
}

#[test]
fn expo_router_replaces_the_plain_expo_plugin_only_in_the_same_package() {
    let both = r#"{"dependencies":{"expo":"57"},"devDependencies":{"expo-router":"57"}}"#;
    assert_eq!(detected(both).ok(), Some(vec!["expo-router"]));
    assert_eq!(
        detected(r#"{"dependencies":{"expo":"57"}}"#).ok(),
        Some(vec!["expo"])
    );
}

#[test]
fn a_manifest_without_a_framework_detects_none() {
    let manifest = r#"{ "dependencies": { "react": "18.3.1" } }"#;
    assert_eq!(detected(manifest).ok(), Some(Vec::new()));
}

#[test]
fn a_manifest_that_is_not_json_is_an_error_and_detects_nothing() {
    assert!(detected("{ \"dependencies\": ").is_err());
}

#[test]
fn the_install_command_follows_the_lock_file_and_defaults_to_npm() {
    assert_eq!(install_command(|_| false), "npm install");
    assert_eq!(install_command(|lock| lock == "bun.lock"), "bun install");
    assert_eq!(install_command(|lock| lock == "yarn.lock"), "yarn install");
}

#[test]
fn a_diagnostic_that_only_widens_entry_points_leaves_framework_answers_complete() {
    let report: report::Report = serde_json::from_str(
        r#"{"plugins":[],"entry_point_count":0,"entry_points":[],"workspace_diagnostics":[
            {"kind":"plugin-config-unreadable","reason":"regex-not-translated","message":"every script below testDir is an entry point","degrades_analysis":true},
            {"kind":"plugin-config-unreadable","reason":"config-not-evaluated","message":"the plugin read nothing","degrades_analysis":true},
            {"kind":"skipped-source-dotdir","message":"a hidden folder","degrades_analysis":true},
            {"kind":"boundaries-not-configured","message":"nothing measured"}
        ]}"#,
    )
    .expect("a list report");
    let provider = Provider { name: "fallow".to_owned(), version: "3.58.0".to_owned() };
    let gaps: Vec<Gap> = degraded(Path::new("/workspace"), &report, &provider).collect();
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert!(
        format!("{gaps:?}").contains("the plugin read nothing"),
        "{gaps:?}"
    );
}
