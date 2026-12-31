//! Every credential here is synthetic and is made when the test runs, so no text of this file has
//! the shape of a key for the secret scan of a commit.
use std::time::Instant;

use super::{Credential, redact};

/// `length` letters and digits, the same on every run.
fn body(length: usize) -> String {
    "q7Xm2Rk9Lb4Tw8Zc3Nv6Hp1Jd5Fs0Gy"
        .chars()
        .cycle()
        .take(length)
        .collect()
}

fn hex(length: usize) -> String {
    "0123456789abcdef"
        .chars()
        .cycle()
        .skip(3)
        .take(length)
        .collect()
}

/// A planted credential as it stands in a line of source, with the line that must be printed in
/// its place. The expected lines are written out by hand from each format.
type Plant = (Credential, String, String);

/// A key in a string of source.
fn quoted(kind: Credential, key: &str) -> Plant {
    (
        kind,
        format!("const key = \"{key}\";"),
        format!("const key = \"[REDACTED:{}]\";", kind.label()),
    )
}

fn custom_plants() -> Vec<Plant> {
    vec![
        quoted(
            Credential::AnthropicKey,
            &format!("sk-ant-api03-{}AA", body(93)),
        ),
        quoted(
            Credential::AnthropicKey,
            &format!("sk-ant-admin01-{}AA", body(93)),
        ),
        quoted(Credential::LinearKey, &format!("lin_api_{}", body(40))),
        quoted(
            Credential::LinearOauthToken,
            &format!("lin_oauth_{}", hex(64)),
        ),
        (
            Credential::LinearOauthToken,
            format!("Authorization: Bearer lin_oauth_{}", hex(64)),
            "Authorization: Bearer [REDACTED:LINEAR_OAUTH_TOKEN]".to_owned(),
        ),
        quoted(
            Credential::InfisicalSecret,
            &format!("st.6f1c2a9e-4b7d-4e2a-9c3f-1a2b3c4d5e6f.{}", hex(32)),
        ),
        (
            Credential::InfisicalSecret,
            format!("INFISICAL_CLIENT_SECRET={}", hex(64)),
            "INFISICAL_CLIENT_SECRET=[REDACTED:INFISICAL_SECRET]".to_owned(),
        ),
        (
            Credential::InfisicalSecret,
            format!("  INFISICAL_TOKEN: \"{}\"", body(48)),
            "  INFISICAL_TOKEN: \"[REDACTED:INFISICAL_SECRET]\"".to_owned(),
        ),
    ]
}

/// One of each kind of leakguard's that redaction runs.
fn built_in_plants() -> Vec<Plant> {
    vec![
        quoted(
            Credential::PrivateKey,
            &format!(
                "-----BEGIN RSA PRIVATE KEY-----\\n{}\\n-----END RSA PRIVATE KEY-----",
                body(64)
            ),
        ),
        (
            Credential::AzureConnectionString,
            format!(
                "conn = DefaultEndpointsProtocol=https;AccountName=example;AccountKey={}==;",
                body(40)
            ),
            "conn = [REDACTED:AZURE_CONNECTION_STRING]".to_owned(),
        ),
        quoted(
            Credential::TelegramToken,
            &format!("123456789:{}", body(35)),
        ),
        quoted(Credential::DiscordToken, &format!("mfa.{}", body(84))),
        quoted(
            Credential::Jwt,
            &format!("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0In0.{}", body(22)),
        ),
        quoted(Credential::GitHubToken, &format!("ghp_{}", body(36))),
        quoted(
            Credential::SlackToken,
            // The prefix is put together so that this file holds no Slack token for the scan.
            &format!(
                "xox{}-{}-{}-{}",
                'b',
                "1".repeat(12),
                "2".repeat(13),
                body(24)
            ),
        ),
        quoted(Credential::StripeKey, &format!("sk_live_{}", body(24))),
        quoted(Credential::OpenAiKey, &format!("sk-proj-{}", body(48))),
        quoted(Credential::GoogleApiKey, &format!("AIza{}", body(35))),
        quoted(
            Credential::AwsAccessKey,
            &format!("AKIA{}", body(16).to_uppercase()),
        ),
        (
            Credential::UrlCredentials,
            "fetch(\"https://deploy:hunter2hunter2@db.example.internal/app\")".to_owned(),
            "fetch(\"https://[REDACTED:URL_CREDENTIALS]@db.example.internal/app\")".to_owned(),
        ),
    ]
}

#[test]
fn a_credential_of_each_kind_is_replaced_by_its_label() {
    let planted: Vec<Plant> = custom_plants()
        .into_iter()
        .chain(built_in_plants())
        .collect();
    let kinds: std::collections::BTreeSet<Credential> = planted.iter().map(|(kind, ..)| *kind).collect();
    assert_eq!(kinds.len(), 16, "each of the sixteen kinds is planted");
    for (kind, line, expected) in planted {
        let redacted = redact(&line);
        assert_eq!(redacted.text(), expected, "{kind}");
        assert_eq!(redacted.found(), [kind], "{kind}");
    }
}

#[test]
fn a_near_miss_is_left_as_it_is_and_borrowed() {
    let near_misses = [
        // A lock file: a SHA-256 digest has the shape of an Infisical client secret.
        format!("checksum = \"{}\"", hex(64)),
        format!("\"integrity\": \"sha512-{}==\"", body(86)),
        // A prefix with too short a body, or inside a longer word.
        "const prefix = \"sk-ant-\";".to_owned(),
        format!("let task-ant-{} = 1;", body(40)),
        format!("lin_api_{}", body(12)),
        format!("lin_api_{}_suffix", body(40)),
        format!("lin_oauth_{}", hex(12)),
        format!("lin_oauth_{}zz", hex(64)),
        "the prefix lin_oauth_ alone".to_owned(),
        // A variable of Infisical that holds no secret, and a name with no value.
        "INFISICAL_SITE_URL=https://infisical.example.internal".to_owned(),
        "INFISICAL_PROJECT_ID=6f1c2a9e-4b7d-4e2a-9c3f-1a2b3c4d5e6f".to_owned(),
        "read INFISICAL_CLIENT_SECRET from the environment".to_owned(),
        // Facts of the source that are not credentials.
        "mail admin@example.com at 10.0.0.1, card 4111 1111 1111 1111".to_owned(),
        String::new(),
    ];
    for line in near_misses {
        let redacted = redact(&line);
        assert!(redacted.found().is_empty(), "{line}");
        // Nothing found: the text is the one that was given, not a copy.
        assert!(
            std::ptr::eq(redacted.text().as_ptr(), line.as_ptr()),
            "{line}"
        );
    }
}

#[test]
fn an_anthropic_key_is_not_read_as_an_openai_key() {
    let key = format!("sk-ant-oat01-{}", body(80));
    assert_eq!(redact(&key).found(), [Credential::AnthropicKey]);
}

#[test]
fn a_built_in_match_inside_a_linear_key_does_not_split_it() {
    // The last twenty-one characters of this Linear key are also an AWS access key id.
    let key = format!("lin_api_{}1AKIA{}", body(19), body(16).to_uppercase());
    let redacted = redact(&key);
    assert_eq!(redacted.text(), "[REDACTED:LINEAR_KEY]");
    assert_eq!(redacted.found(), [Credential::LinearKey]);
}

#[test]
fn several_credentials_on_a_line_are_found_in_order() {
    let line = format!("a=ghp_{} b=lin_api_{}", body(36), body(40));
    let redacted = redact(&line);
    assert_eq!(
        redacted.text(),
        "a=[REDACTED:GITHUB_TOKEN] b=[REDACTED:LINEAR_KEY]"
    );
    assert_eq!(
        redacted.found(),
        [Credential::GitHubToken, Credential::LinearKey]
    );
}

/// The median of three timings of one redaction of `text`, in microseconds.
fn median_micros(text: &str) -> u128 {
    let mut times: Vec<u128> = (0..3)
        .map(|_| {
            let started = Instant::now();
            std::hint::black_box(redact(std::hint::black_box(text)));
            started.elapsed().as_micros()
        })
        .collect();
    times.sort_unstable();
    times.get(1).copied().unwrap_or_default()
}

/// `block` repeated to at least `bytes` bytes.
fn repeated(block: &str, bytes: usize) -> String {
    block.repeat(bytes.div_ceil(block.len()))
}

#[test]
fn the_time_on_400_kb_stays_in_proportion_to_40_kb() {
    // Packed prefixes and unbroken words expose quadratic suffix rescanning.
    let source = format!(
        "const key = \"lin_api_{}\";\nchecksum = \"{}\"\nINFISICAL_TOKEN={}\nlet s = 'sk-ant-';\n",
        body(40),
        hex(64),
        body(32)
    );
    let packed = format!(
        "sk-ant-sk-ant-lin_api_st.INFISICAL_TOKEN=st.ghp_AKIAeyJ.sk-ant-api03-{} ",
        body(30)
    );
    let word = "sk-ant-lin_api_INFISICAL_TOKEN_ghp_".to_owned();
    for (shape, block) in [("source", source), ("packed", packed), ("one word", word)] {
        let small = median_micros(&repeated(&block, 40_000));
        let large = median_micros(&repeated(&block, 400_000));
        eprintln!("redact {shape}: 40 KB {small} µs, 400 KB {large} µs (medians of three)");
        assert!(
            large < small.max(1) * 25,
            "{shape}: 400 KB took {large} µs against {small} µs for 40 KB"
        );
    }
}

#[test]
fn text_that_ends_at_the_separator_of_a_url_is_returned_as_it_is() {
    // leakguard 1.0.0 reads one byte past the end of a text that ends with `://`. Code Belt gives
    // redaction the text before a name, which ends so when the name is the user of a URL.
    for text in [
        "const db = \"https://",
        "://",
        "a://://",
        "see http://example.org and https://",
    ] {
        let redacted = redact(text);
        assert_eq!(
            (redacted.text(), redacted.found()),
            (text, &[][..]),
            "{text}"
        );
    }
    let key = format!("https://admin:{}@db.internal/ and https://", body(16));
    assert_eq!(
        redact(&key).text(),
        "https://[REDACTED:URL_CREDENTIALS]@db.internal/ and https://"
    );
}
