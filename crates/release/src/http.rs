//! The bounded HTTPS reads of this crate: a release archive and an upstream document.

use std::io::Read;
use std::time::Duration;

use ureq::config::RedirectAuthHeaders;

/// Opens one release URL as a readable stream.
///
/// The real one reads over HTTPS. A test gives one that reads files of a folder, so no test
/// uses the network.
pub trait Fetch {
    /// Opens the supplied archive URL and returns its bytes or a plain failure reason.
    fn open(&self, url: &str) -> Result<Box<dyn Read + Send>, String>;
}

/// Reads one document of an upstream service: its whole body, with request headers and a bound
/// on its size.
///
/// The real one is [`Https`]. A test gives one that answers from fixtures, so no test uses the
/// network.
pub trait Document {
    /// Returns the body of the address. A body longer than `limit` bytes is a failure, never a
    /// truncated answer.
    fn read(&self, url: &str, headers: &[(&str, &str)], limit: u64) -> Result<Vec<u8>, String>;
}

/// Uses HTTPS with bounded connection and whole-request times.
#[derive(Clone, Copy, Debug, Default)]
pub struct Https;

impl Https {
    /// Opens a GET of an HTTPS address and returns its body. The request headers are the only
    /// ones sent beyond the agent's own. A redirect never carries them to another host.
    fn get(url: &str, headers: &[(&str, &str)], whole_secs: u64) -> Result<Box<dyn Read + Send>, String> {
        if !url.starts_with("https://") {
            return Err(format!("release address {url} does not use HTTPS"));
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(CONNECT_TIMEOUT_SECS)))
            .timeout_global(Some(Duration::from_secs(whole_secs)))
            .max_redirects(10)
            .redirect_auth_headers(RedirectAuthHeaders::Never)
            .build()
            .into();
        let mut request = agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = request.call().map_err(|error| match error {
            ureq::Error::StatusCode(status) => format!("HTTP status {status} for {url}"),
            other => format!("request for {url} failed: {other}"),
        })?;
        if !response.status().is_success() {
            return Err(format!("HTTP status {} for {url}", response.status()));
        }
        let (_, body) = response.into_parts();
        Ok(Box::new(body.into_reader()))
    }
}

impl Fetch for Https {
    fn open(&self, url: &str) -> Result<Box<dyn Read + Send>, String> {
        Self::get(url, &[], READ_TIMEOUT_SECS)
    }
}

impl Document for Https {
    fn read(&self, url: &str, headers: &[(&str, &str)], limit: u64) -> Result<Vec<u8>, String> {
        bounded(Self::get(url, headers, DOCUMENT_TIMEOUT_SECS)?, limit)
    }
}

/// Reads all of `source`, or refuses it when it is longer than `limit` bytes. It reads at most
/// one byte more than the limit, so a longer body is never held whole.
fn bounded(source: impl Read, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    source
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if u64::try_from(bytes.len()).is_ok_and(|length| length <= limit) {
        Ok(bytes)
    } else {
        Err(format!("the document is longer than {limit} bytes"))
    }
}

/// Bounds DNS-independent connection setup to allow TLS handshakes on a slow link.
const CONNECT_TIMEOUT_SECS: u64 = 15;
/// Bounds redirects and the complete response read while allowing large pinned releases.
const READ_TIMEOUT_SECS: u64 = 300;
/// Bounds the whole read of an upstream document, which is small. A metadata check never waits
/// as long as an archive install.
const DOCUMENT_TIMEOUT_SECS: u64 = 60;

#[cfg(test)]
mod tests {
    use super::bounded;

    #[test]
    fn a_body_at_the_limit_is_read_whole() {
        assert_eq!(bounded(&b"abc"[..], 3), Ok(b"abc".to_vec()));
    }

    #[test]
    fn a_body_longer_than_the_limit_is_refused_not_truncated() {
        assert!(bounded(&b"abcd"[..], 3).is_err());
    }
}
