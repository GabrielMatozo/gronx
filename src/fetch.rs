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
use std::net::ToSocketAddrs;
use std::time::Duration;

use crate::{read_line_limited, GronxError, EXIT_FETCH_URL};

/// User-Agent sent with URL requests.
const USER_AGENT: &str = concat!("gronx/", env!("CARGO_PKG_VERSION"));

/// Maximum total response body size (10 MiB).
const MAX_TOTAL_BYTES: usize = 10 * 1024 * 1024;

/// Extracts the hostname (and port if present) from a URL and resolves it, blocking private IP ranges (SSRF protection).
///
/// # Note
///
/// This function performs DNS resolution to check for private IPs, but ureq
/// performs a **second** DNS resolution when making the actual request. A
/// malicious DNS server could return public IPs during the check then private
/// IPs during the fetch (DNS rebinding/TOCTOU). For a CLI tool, this risk is
/// limited to users with compromised DNS resolvers.
fn resolve_and_check_url(url: &str) -> Result<(), GronxError> {
    // Simple URL parsing - remove protocol and path
    let authority = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .ok_or_else(|| GronxError::new(EXIT_FETCH_URL, format!("invalid URL: {url}")))?
        .split('/')
        .next()
        .ok_or_else(|| GronxError::new(EXIT_FETCH_URL, format!("invalid URL: {url}")))?;

    // Handle host and port. If port is missing, default to 80 or 443 based on scheme.
    let default_port = if url.starts_with("https://") { 443 } else { 80 };
    let host_port = if authority.contains(':') {
        authority.to_string()
    } else {
        format!("{authority}:{default_port}")
    };

    let addrs = host_port
        .to_socket_addrs()
        .map_err(|e| GronxError::new(EXIT_FETCH_URL, format!("DNS resolution failed: {e}")))?;
    for addr in addrs {
        let ip = addr.ip();
        // IPv4 private ranges
        if let std::net::IpAddr::V4(v4) = ip {
            let octets = v4.octets();
            if octets[0] == 10
                || octets[0] == 127
                || (octets[0] == 172 && octets[1] >= 16 && octets[1] <= 31)
                || (octets[0] == 192 && octets[1] == 168)
                || (octets[0] == 169 && octets[1] == 254)
            {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("SSRF blocked: private IP address detected: {ip}"),
                ));
            }
        }
        // IPv6 private ranges
        if let std::net::IpAddr::V6(v6) = ip {
            if v6.is_loopback() {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("SSRF blocked: loopback address detected: {ip}"),
                ));
            }
            if v6.is_unicast_link_local() {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("SSRF blocked: private IPv6 address detected: {ip}"),
                ));
            }
            // IPv6 Unique Local Addresses (ULA) - fc00::/7 (RFC 4193)
            if v6.octets()[0] & 0xfe == 0xfc {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("SSRF blocked: private IPv6 address detected: {ip}"),
                ));
            }
            // IPv4-mapped IPv6 (e.g. ::ffff:127.0.0.1)
            if let Some(v4) = v6.to_ipv4() {
                if v4.is_loopback() || v4.is_private() {
                    return Err(GronxError::new(
                        EXIT_FETCH_URL,
                        format!("SSRF blocked: private IP address detected: {ip}"),
                    ));
                }
            }
        }
        // Unspecified addresses (0.0.0.0 / ::) - not routable
        if ip.is_unspecified() {
            return Err(GronxError::new(
                EXIT_FETCH_URL,
                format!("SSRF blocked: unspecified IP address detected: {ip}"),
            ));
        }
    }
    Ok(())
}

/// Returns true if `s` looks like an `http://` or `https://` URL.
#[must_use]
pub fn is_url(s: &str) -> bool {
    s.starts_with("http://") || s.starts_with("https://")
}

/// Fetches a URL and returns its body as a string, enforcing the 1 MiB
/// per-line limit and 10 MiB total body cap.
///
/// # Errors
///
/// Returns `GronxError` with `EXIT_FETCH_URL` on network/TLS errors, a non-2xx
/// status, an oversized line, or total response body exceeding 10 MiB.
pub fn fetch_url(url: &str) -> Result<String, GronxError> {
    // SSRF protection: resolve hostname and block private IP ranges
    resolve_and_check_url(url)?;

    // Cap the total request time and limit redirects (ureq defaults to 5
    // redirects already; we make it explicit and bounded).
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .redirects(5)
        .build();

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
        if body.len() > MAX_TOTAL_BYTES {
            return Err(GronxError::new(
                EXIT_FETCH_URL,
                "response body exceeds 10 MiB limit",
            ));
        }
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
