//! Credentials removed from text before a tool prints it.
//!
//! Text goes in, and the same text comes out with each credential replaced by
//! `[REDACTED:<LABEL>]`, together with the kind of each credential that was found. The secret
//! itself is never kept or returned.
//!
//! The scanners are those of leakguard 1.0.0, which reads the text once for each kind and never
//! backtracks, plus Anthropic, Linear and Infisical detectors. Only credentials
//! are redacted: an e-mail address, an IP address or a number that passes a checksum is a fact of
//! the source, and stays. A redaction is a floor, not a proof that no secret is left.

mod detectors;
#[cfg(test)]
mod tests;

use std::{borrow::Cow, fmt, sync::LazyLock};

use leakguard::{Redactor, detectors as built_in};

/// The kind of a credential that redaction finds.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Credential {
    /// An Anthropic key: `sk-ant-…`, such as an API key or an admin key.
    AnthropicKey,
    /// A Linear personal API key: `lin_api_…`.
    LinearKey,
    /// A Linear OAuth access token: `lin_oauth_…`.
    LinearOauthToken,
    /// An Infisical service token (`st.<id>.<secret>`), or the value given to a variable whose
    /// name starts `INFISICAL_` and holds `SECRET` or `TOKEN`.
    InfisicalSecret,
    /// A PEM private key, from its `BEGIN` line to its `END` line.
    PrivateKey,
    /// An Azure storage connection string with its account key.
    AzureConnectionString,
    /// A Telegram bot token.
    TelegramToken,
    /// A Discord bot, user or MFA token.
    DiscordToken,
    /// A JSON Web Token, such as an Infisical access token.
    Jwt,
    /// A GitHub token: `ghp_…`, `github_pat_…` and the others.
    GitHubToken,
    /// A Slack token: `xoxb-…` and the others.
    SlackToken,
    /// A Stripe key: `sk_live_…` and the others.
    StripeKey,
    /// An `OpenAI` key: `sk-…`.
    OpenAiKey,
    /// A Google API key: `AIza…`.
    GoogleApiKey,
    /// An AWS access key id: `AKIA…` and the others.
    AwsAccessKey,
    /// The user and password inside a URL: `https://user:password@host`.
    UrlCredentials,
}

/// Each kind with the label that stands in its place. A label of leakguard's own kinds is
/// leakguard's label, by which a match is read back.
const LABELS: [(Credential, &str); 16] = [
    (Credential::AnthropicKey, "ANTHROPIC_KEY"),
    (Credential::LinearKey, "LINEAR_KEY"),
    (Credential::LinearOauthToken, "LINEAR_OAUTH_TOKEN"),
    (Credential::InfisicalSecret, "INFISICAL_SECRET"),
    (Credential::PrivateKey, "PRIVATE_KEY"),
    (Credential::AzureConnectionString, "AZURE_CONNECTION_STRING"),
    (Credential::TelegramToken, "TELEGRAM_TOKEN"),
    (Credential::DiscordToken, "DISCORD_TOKEN"),
    (Credential::Jwt, "JWT"),
    (Credential::GitHubToken, "GITHUB_TOKEN"),
    (Credential::SlackToken, "SLACK_TOKEN"),
    (Credential::StripeKey, "STRIPE_KEY"),
    (Credential::OpenAiKey, "OPENAI_KEY"),
    (Credential::GoogleApiKey, "GOOGLE_API_KEY"),
    (Credential::AwsAccessKey, "AWS_ACCESS_KEY"),
    (Credential::UrlCredentials, "URL_CREDENTIALS"),
];

impl Credential {
    /// The label that stands in the text where this kind of credential was.
    fn label(self) -> &'static str {
        LABELS
            .iter()
            .find(|(kind, _)| *kind == self)
            .map_or("CREDENTIAL", |&(_, label)| label)
    }

    fn of(label: &str) -> Option<Self> {
        LABELS
            .iter()
            .find(|&&(_, known)| known == label)
            .map(|&(kind, _)| kind)
    }
}

impl fmt::Display for Credential {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(self.label())
    }
}

/// A text with its credentials replaced, and the kind of each one, in the order of the text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Redacted<'a> {
    text: Cow<'a, str>,
    found: Vec<Credential>,
}

impl Redacted<'_> {
    /// The text with each credential replaced by `[REDACTED:<LABEL>]`. It is the text that was
    /// given, borrowed, when nothing was found.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The kind of each credential that was replaced, one for each, in the order of the text.
    pub fn found(&self) -> &[Credential] {
        &self.found
    }
}

// Specific detectors precede broader ones: the first overlapping match wins, preventing
// Anthropic keys from becoming OpenAI keys and embedded matches from splitting a credential.
static REDACTOR: LazyLock<Redactor> = LazyLock::new(|| {
    Redactor::empty()
        .with_detector(detectors::ANTHROPIC)
        .with_detector(detectors::LINEAR)
        .with_detector(detectors::LINEAR_OAUTH)
        .with_detector(detectors::INFISICAL_SERVICE_TOKEN)
        .with_detector(detectors::InfisicalVariable)
        .with_detector(built_in::PrivateKey)
        .with_detector(built_in::AzureConnectionString)
        .with_detector(built_in::TelegramToken)
        .with_detector(built_in::DiscordToken)
        .with_detector(built_in::Jwt)
        .with_detector(built_in::GitHubToken)
        .with_detector(built_in::SlackToken)
        .with_detector(built_in::StripeKey)
        .with_detector(built_in::OpenAiKey)
        .with_detector(built_in::GoogleApiKey)
        .with_detector(built_in::AwsAccessKey)
        .with_detector(built_in::UrlCredentials)
});

/// The text with every credential found in it replaced, and the kind of each.
pub fn redact(text: &str) -> Redacted<'_> {
    // leakguard 1.0.0 reads one byte past the end of a text that ends with `://`, and panics. A
    // separator at the end has no authority after it, so it holds no credential, and the text
    // before it is scanned instead; every match lies in that text.
    let matches = REDACTOR.find(text.trim_end_matches("://"));
    if matches.is_empty() {
        return Redacted { text: Cow::Borrowed(text), found: Vec::new() };
    }
    let mut out = String::with_capacity(text.len());
    let mut found = Vec::with_capacity(matches.len());
    let mut cursor = 0;
    for matched in matches {
        let credential = Credential::of(matched.kind.label());
        found.extend(credential);
        out.push_str(text.get(cursor..matched.start).unwrap_or_default());
        out.push_str("[REDACTED:");
        out.push_str(credential.map_or("CREDENTIAL", Credential::label));
        out.push(']');
        cursor = matched.end;
    }
    out.push_str(text.get(cursor..).unwrap_or_default());
    Redacted { text: Cow::Owned(out), found }
}
