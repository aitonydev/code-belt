//! The text and the JSON that `refs` prints hold no credential of a line of source, and still
//! name the place. Every credential is synthetic and is made when
//! the test runs, so no text of this file has the shape of a key for the secret scan of a commit.

use crate::asking::{assert_pinned_tsrs, code};
use crate::keys::workspace;

/// `length` letters and digits, the same on every run.
fn body(length: usize) -> String {
    "Vr4Kc8Np2Wd6Hs1Mx9Bt3Lq7Zf5Jg0Ya"
        .chars()
        .cycle()
        .take(length)
        .collect()
}

/// For each kind: the text inside the string of a call, and the text that must be printed in its
/// place, written out by hand from each format.
fn planted() -> Vec<(String, String)> {
    let alone = |label: &str, key: String| (key, format!("[REDACTED:{label}]"));
    let hex = "0123456789abcdef".repeat(4);
    vec![
        alone("ANTHROPIC_KEY", format!("sk-ant-api03-{}AA", body(93))),
        alone("LINEAR_KEY", format!("lin_api_{}", body(40))),
        alone(
            "INFISICAL_SECRET",
            format!("st.6f1c2a9e-4b7d-4e2a-9c3f-1a2b3c4d5e6f.{}", &hex[..32]),
        ),
        (
            format!("INFISICAL_CLIENT_SECRET={hex}"),
            "INFISICAL_CLIENT_SECRET=[REDACTED:INFISICAL_SECRET]".to_owned(),
        ),
        alone(
            "PRIVATE_KEY",
            format!(
                "-----BEGIN EC PRIVATE KEY-----\\n{}\\n-----END EC PRIVATE KEY-----",
                body(64)
            ),
        ),
        alone(
            "AZURE_CONNECTION_STRING",
            format!(
                "DefaultEndpointsProtocol=https;AccountName=example;AccountKey={}==;",
                body(40)
            ),
        ),
        alone("TELEGRAM_TOKEN", format!("987654321:{}", body(35))),
        alone("DISCORD_TOKEN", format!("mfa.{}", body(84))),
        alone(
            "JWT",
            format!("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiI1Njc4In0.{}", body(22)),
        ),
        alone("GITHUB_TOKEN", format!("ghp_{}", body(36))),
        alone(
            "SLACK_TOKEN",
            format!(
                "xox{}-{}-{}-{}",
                'p',
                "3".repeat(12),
                "4".repeat(13),
                body(24)
            ),
        ),
        alone("STRIPE_KEY", format!("rk_live_{}", body(24))),
        alone("OPENAI_KEY", format!("sk-proj-{}", body(48))),
        alone("GOOGLE_API_KEY", format!("AIza{}", body(35))),
        alone("AWS_ACCESS_KEY", format!("ASIA{}", body(16).to_uppercase())),
        (
            "https://deploy:hunter2hunter2@db.example.internal/app".to_owned(),
            "https://[REDACTED:URL_CREDENTIALS]@db.example.internal/app".to_owned(),
        ),
    ]
}

#[test]
fn refs_prints_each_place_without_the_credential_on_its_line() {
    assert_pinned_tsrs();
    let planted = planted();
    let calls = planted
        .iter()
        .map(|(key, _)| format!("connect(\"{key}\");\n"));
    let uses: String = std::iter::once("import { connect } from \"./config\";\n".to_owned())
        .chain(calls)
        .collect();
    let root = workspace(
        &[
            (
                "src/config.ts",
                "export function connect(key: string) { return key; }\n",
            ),
            ("src/use.ts", &uses),
        ],
        true,
    );
    let output = code(root.path(), &["refs", "src/config.ts#connect"]);
    let printed = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{printed}");
    assert!(printed.starts_with("answered: 17 references"), "{printed}");
    for (line, (key, shown)) in (2..).zip(&planted) {
        assert!(
            !printed.contains(key.as_str()),
            "line {line} leaked: {printed}"
        );
        let expected = format!("\n    {line}:1  call  connect(\"{shown}\");\n");
        assert!(printed.contains(&expected), "{expected}\n{printed}");
    }
    // The JSON form holds the same redacted line for each reference.
    let output = code(root.path(), &["refs", "src/config.ts#connect", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let answer: serde_json::Value = serde_json::from_slice(&output.stdout).expect("one JSON line");
    let lines: Vec<&str> = answer["value"]["references"]
        .as_array()
        .expect("the references")
        .iter()
        .skip(1)
        .map(|reference| reference["lineText"].as_str().expect("a line"))
        .collect();
    let expected: Vec<String> = planted
        .iter()
        .map(|(_, shown)| format!("connect(\"{shown}\");"))
        .collect();
    assert_eq!(lines, expected);
}
