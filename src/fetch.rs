//! HTTP(S) fetching for URL input (mirrors `gron`/`fastgron`'s ability to
//! read a JSON document directly from a URL).
//!
//! Uses [`ureq`](https://docs.rs/ureq), a small blocking HTTP client, with the
//! default (rustls) TLS stack. The response body is read with the same bounded
//! 1 MiB per-line limit used for files/stdin, so hostile responses fail cleanly.
//!
//! This module is only available when the `url` feature is enabled.
//! Build with `--features url` to enable URL input support.

#![cfg(feature = "url")]

use std::io::BufReader;

use crate::{read_line_limited, GronxError, EXIT_FETCH_URL};

/// User-Agent sent with URL requests.
const USER_AGENT: &str = concat!("gronx/", env!("CARGO_PKG_VERSION"));

/// Returns true if `s` looks like an `http://` or `https://` URL.
pub fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

/// Fetches a URL and returns its body as a string, enforcing the 1 MiB
/// per-line limit.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FETCH_URL` on network/TLS errors, a non-2xx
/// status, or an oversized line.
pub fn fetch_url(url: &str) -> Result<String, GronxError> {
    let agent = ureq::Agent::new();

    let resp = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| {
            GronxError::new(EXIT_FETCH_URL, format!("failed to fetch URL '{url}': {e}"))
        })?;

    if !(200..300).contains(&resp.status()) {
        return Err(GronxError::new(
            EXIT_FETCH_URL,
            format!("failed to fetch URL '{url}': HTTP {}", resp.status()),
        ));
    }

    // Read the body with the same bounded per-line limit as files/stdin.
    let mut reader = BufReader::new(resp.into_reader());
    let mut raw = Vec::new();
    let mut body = String::new();
    let mut is_first = true;
    while let Some(line) = read_line_limited(&mut reader, &mut raw, EXIT_FETCH_URL, is_first)? {
        is_first = false;
        body.push_str(&line);
        body.push('\n');
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_http_and_https_urls() {
        assert!(is_url("http://example.com"));
        assert!(is_url("https://example.com/a.json"));
        assert!(!is_url("example.com"));
        assert!(!is_url("example.com/repo.json"));
        assert!(!is_url("example.com"));
        assert!(!is_url("/tmp/file.json"));
        assert!(!is_url("-"));
        assert!(!is_url(""));
    }
}
