//! HTTP(S) fetching for URL input (mirrors `gron`/`fastgron`'s ability to
//! read a JSON document directly from a URL).
//!
//! Uses [`ureq`](https://docs.rs/ureq), a small blocking HTTP client, with the
//! default (rustls) TLS stack. The response body is read with the same bounded
//! 1 MiB per-line limit used for files/stdin, so hostile responses fail cleanly.
//!
//! SSRF protection is enforced before every request, including each redirect
//! hop: the URL is parsed, the scheme must be `http`/`https`, and the resolved
//! IPs are checked against a broad blocklist of private, link-local, reserved
//! and documentation ranges.
//!
//! This module is only available when the `url` feature is enabled.
//! Build with `--features url` to enable URL input support.

#![cfg(feature = "url")]

use std::io::BufReader;
use std::net::{IpAddr, ToSocketAddrs};
use std::time::{Duration, Instant};

use url::{Host, Url};

use crate::{read_line_limited, GronxError, EXIT_FETCH_URL};

/// User-Agent sent with URL requests.
/// Returns the URL with any `user:password@` userinfo removed, for safe use in
/// error messages and logs.
fn redact(url: &Url) -> String {
    if url.username().is_empty() && url.password().is_none() {
        return url.as_str().to_string();
    }
    let mut out = url.clone();
    let _ = out.set_username("");
    let _ = out.set_password(None);
    out.to_string()
}

const USER_AGENT: &str = concat!("gronx/", env!("CARGO_PKG_VERSION"));

/// Maximum total response body size (10 MiB).
const MAX_TOTAL_BYTES: usize = 10 * 1024 * 1024;

/// Maximum number of redirect hops to follow (up to 6 total requests).
const MAX_REDIRECTS: usize = 5;

/// Overall deadline for fetching a URL, including all redirects.
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);

/// Default port used for DNS resolution when the URL has no explicit port.
const fn default_port(https: bool) -> u16 {
    if https {
        443
    } else {
        80
    }
}

/// Returns a human-readable reason if `ip` is in a blocked SSRF range.
///
/// This is the single source of truth for what counts as "blocked" and also
/// produces the message shown to the user (which tests/assertions rely on).
fn blocked_reason(ip: IpAddr) -> Option<&'static str> {
    match ip {
        IpAddr::V4(v4) => {
            // Well-known stdlib predicates first.
            if v4.is_unspecified() {
                return Some("unspecified address");
            }
            if v4.is_loopback() {
                return Some("loopback address");
            }
            if v4.is_private() {
                return Some("private IP");
            }
            if v4.is_link_local() {
                return Some("link-local address");
            }
            if v4.is_broadcast() {
                return Some("broadcast address");
            }
            if v4.is_multicast() {
                return Some("multicast address");
            }
            let o = v4.octets();
            // Carrier-grade NAT (RFC 6598): 100.64.0.0/10.
            if o[0] == 100 && o[1] & 0xc0 == 0x40 {
                return Some("carrier-grade NAT address (100.64.0.0/10)");
            }
            // Current network (RFC 6890): 0.0.0.0/8.
            if o[0] == 0 {
                return Some("reserved address (0.0.0.0/8)");
            }
            // IETF protocol assignments (RFC 6890): 192.0.0.0/24.
            if o[0] == 192 && o[1] == 0 && o[2] == 0 {
                return Some("reserved address (192.0.0.0/24)");
            }
            // Benchmarking (RFC 2544): 198.18.0.0/15.
            if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
                return Some("benchmarking address (198.18.0.0/15)");
            }
            // Documentation (RFC 5737): 192.0.2.0/24, 198.51.100.0/24, 203.0.113.0/24.
            if (o[0] == 192 && o[1] == 0 && o[2] == 2)
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)
                || (o[0] == 203 && o[1] == 0 && o[2] == 113)
            {
                return Some("documentation address");
            }
            // Reserved for future use (RFC 6890): 240.0.0.0/4 (incl. 255.255.255.255).
            if o[0] >= 240 {
                return Some("reserved address (240.0.0.0/4)");
            }
            None
        }
        IpAddr::V6(v6) => {
            // IPv4-mapped IPv6 (e.g. ::ffff:169.254.169.254): apply the full
            // IPv4 rule so these also get blocked.
            if let Some(v4) = v6.to_ipv4() {
                if let Some(reason) = blocked_reason(IpAddr::V4(v4)) {
                    return Some(reason);
                }
            }
            if v6.is_unspecified() {
                return Some("unspecified address");
            }
            if v6.is_loopback() {
                return Some("loopback address");
            }
            if v6.is_unicast_link_local() {
                return Some("link-local address");
            }
            let o = v6.segments();
            // Unique Local Addresses (RFC 4193): fc00::/7.
            if o[0] & 0xfe00 == 0xfc00 {
                return Some("private IPv6 (fc00::/7)");
            }
            // Site-local (RFC 3879, deprecated): fec0::/10.
            if o[0] & 0xffc0 == 0xfec0 {
                return Some("site-local address (fec0::/10)");
            }
            // Multicast: ff00::/8.
            if o[0] & 0xff00 == 0xff00 {
                return Some("multicast address (ff00::/8)");
            }
            // Documentation (RFC 3849): 2001:db8::/32.
            if o[0] == 0x2001 && o[1] == 0x0db8 {
                return Some("documentation address (2001:db8::/32)");
            }
            None
        }
    }
}

/// Returns true if `ip` falls into a blocked (non-routable / sensitive) range.
#[must_use]
pub fn is_blocked_ip(ip: IpAddr) -> bool {
    blocked_reason(ip).is_some()
}

/// Builds the `host:port` string used for DNS resolution.
fn socket_addr_string(host: &str, https: bool, explicit_port: Option<u16>) -> String {
    let port = explicit_port.unwrap_or_else(|| default_port(https));
    format!("{host}:{port}")
}

/// Parses an http(s) URL, rejecting inputs with an empty authority before
/// `Url::parse` can normalize them into a different host (e.g. `http:///path`
/// becomes `http://path/`).
fn parse_url(input: &str) -> Result<Url, GronxError> {
    let rest = input
        .strip_prefix("http://")
        .or_else(|| input.strip_prefix("https://"))
        .ok_or_else(|| GronxError::new(EXIT_FETCH_URL, format!("invalid URL: {input}")))?;
    if rest.is_empty() || rest.starts_with(['/', '?', '#']) {
        return Err(GronxError::new(EXIT_FETCH_URL, "invalid URL: missing host"));
    }
    Url::parse(input)
        .map_err(|e| GronxError::new(EXIT_FETCH_URL, format!("invalid URL '{input}': {e}")))
}

/// Parses `url` and validates its host (scheme + SSRF check on resolved IPs).
///
/// This does DNS resolution, so it should not be called in tests that need to
/// be hermetic. The redirect logic uses [`validate_url`] before every request.
fn validate_url(url: &Url) -> Result<(), GronxError> {
    let scheme = url.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(GronxError::new(
            EXIT_FETCH_URL,
            format!("invalid URL scheme '{scheme}': only http and https are allowed"),
        ));
    }
    let https = scheme == "https";

    // Reject missing authority. `Url::parse("http:///path")` silently puts
    // "path" in the host, so look at the raw text between "://" and the next
    // `/`, `?` or `#`.
    let rest = &url.as_str()[url.scheme().len() + 3..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    if authority_end == 0 || rest.as_bytes()[0] == b'/' {
        return Err(GronxError::new(EXIT_FETCH_URL, "invalid URL: missing host"));
    }

    match url.host() {
        Some(Host::Ipv4(ip)) => check_ip(IpAddr::from(ip)),
        Some(Host::Ipv6(ip)) => check_ip(IpAddr::from(ip)),
        Some(Host::Domain(domain)) => {
            let addrs_str = socket_addr_string(domain, https, url.port());
            let addrs = addrs_str.to_socket_addrs().map_err(|e| {
                GronxError::new(
                    EXIT_FETCH_URL,
                    format!("DNS resolution failed for '{domain}': {e}"),
                )
            })?;
            for addr in addrs {
                check_ip(addr.ip())?;
            }
            Ok(())
        }
        None => Err(GronxError::new(EXIT_FETCH_URL, "invalid URL: missing host")),
    }
}

/// Returns an SSRF error for a blocked IP.
fn check_ip(ip: IpAddr) -> Result<(), GronxError> {
    if let Some(reason) = blocked_reason(ip) {
        return Err(GronxError::new(
            EXIT_FETCH_URL,
            format!("SSRF blocked: {reason}: {ip}"),
        ));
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
    let deadline = Instant::now() + FETCH_TIMEOUT;

    // Validate the initial URL (scheme + DNS + SSRF check) before any request.
    let mut current = parse_url(url)?;
    validate_url(&current)?;

    let agent = ureq::AgentBuilder::new().redirects(0).build();

    let mut hops = 0usize;
    loop {
        if Instant::now() >= deadline {
            return Err(GronxError::new(
                EXIT_FETCH_URL,
                "request timed out (15 s deadline)",
            ));
        }
        let remaining = deadline.saturating_duration_since(Instant::now());

        // Re-validate the current URL on every hop, before requesting it.
        validate_url(&current)?;

        let resp = agent
            .get(current.as_str())
            .set("User-Agent", USER_AGENT)
            .timeout(remaining)
            .call();

        let resp = match resp {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _r)) => {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("failed to fetch URL '{}': HTTP {code}", redact(&current)),
                ));
            }
            Err(e) => {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("failed to fetch URL '{}': {e}", redact(&current)),
                ));
            }
        };

        let status = resp.status();
        if (300..400).contains(&status) {
            // Only follow the standard redirects.
            if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!(
                        "unsupported redirect status {status} for '{}'",
                        redact(&current)
                    ),
                ));
            }
            let location = resp.header("Location").ok_or_else(|| {
                GronxError::new(
                    EXIT_FETCH_URL,
                    format!(
                        "redirect status {status} with no Location header for '{}'",
                        redact(&current)
                    ),
                )
            })?;

            // Resolve relative Location against the current URL.
            let next = current.join(location).map_err(|e| {
                GronxError::new(
                    EXIT_FETCH_URL,
                    format!("invalid redirect target '{location}': {e}"),
                )
            })?;

            // Reject non-http(s) schemes and https -> http downgrades.
            let next_scheme = next.scheme();
            if next_scheme != "http" && next_scheme != "https" {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("redirect to unsupported scheme '{next_scheme}'"),
                ));
            }
            if current.scheme() == "https" && next_scheme == "http" {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    "redirect downgrade https -> http blocked",
                ));
            }

            hops += 1;
            if hops > MAX_REDIRECTS {
                return Err(GronxError::new(
                    EXIT_FETCH_URL,
                    format!("too many redirects (max {MAX_REDIRECTS})"),
                ));
            }
            current = next;
            continue;
        }

        if !(200..300).contains(&status) {
            return Err(GronxError::new(
                EXIT_FETCH_URL,
                format!("failed to fetch URL '{}': HTTP {status}", redact(&current)),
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
        return Ok(body);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn ipv4(s: &str) -> IpAddr {
        IpAddr::V4(s.parse::<Ipv4Addr>().unwrap())
    }
    fn ipv6(s: &str) -> IpAddr {
        IpAddr::V6(s.parse::<Ipv6Addr>().unwrap())
    }

    #[test]
    fn detects_http_and_https_urls() {
        assert!(is_url("http://example.com"));
        assert!(is_url("https://example.com/a.json"));
        assert!(!is_url("example.com"));
        assert!(!is_url("example.com/repo.json"));
        assert!(!is_url("/tmp/file.json"));
        assert!(!is_url("-"));
        assert!(!is_url(""));
    }

    #[test]
    fn blocks_private_and_reserved_ipv4() {
        for s in [
            "10.0.0.1",
            "127.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.100.100.200",
            "0.0.0.0",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
        ] {
            assert!(is_blocked_ip(ipv4(s)), "expected {s} to be blocked");
        }
    }

    #[test]
    fn blocks_private_and_reserved_ipv6() {
        for s in [
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fec0::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:100.100.100.200",
        ] {
            assert!(is_blocked_ip(ipv6(s)), "expected {s} to be blocked");
        }
    }

    #[test]
    fn allows_public_ips() {
        for s in ["8.8.8.8", "1.1.1.1", "93.184.216.34"] {
            assert!(!is_blocked_ip(ipv4(s)), "expected {s} to be allowed");
        }
        assert!(!is_blocked_ip(ipv6("2606:4700:4700::1111")));
    }

    #[test]
    fn allows_public_ips_v6() {
        assert!(!is_blocked_ip(ipv6("2606:4700:4700::1111")));
    }

    // Host/scheme validation without touching the network. We use the
    // `Host::Ipv4`/`Ipv6` branches so no DNS resolution is triggered.
    #[test]
    fn validate_rejects_blocked_ip_urls() {
        let cases = [
            "http://127.0.0.1/",
            "http://[::ffff:169.254.169.254]/",
            "http://100.100.100.200/",
        ];
        for u in cases {
            let parsed = Url::parse(u).unwrap();
            let err = validate_url(&parsed).unwrap_err();
            assert!(
                err.message.contains("SSRF blocked"),
                "url={u}, msg={}",
                err.message
            );
        }
    }

    #[test]
    fn validate_rejects_non_http_scheme() {
        let parsed = Url::parse("ftp://example.com/").unwrap();
        let err = validate_url(&parsed).unwrap_err();
        assert!(
            err.message.contains("only http and https"),
            "{}",
            err.message
        );
    }

    #[test]
    fn validate_accepts_public_ip() {
        // Literal public IP, no DNS involved.
        let parsed = Url::parse("http://93.184.216.34/").unwrap();
        assert!(validate_url(&parsed).is_ok());
    }

    #[test]
    fn validate_accepts_public_v6_ip() {
        let parsed = Url::parse("http://[2606:4700:4700::1111]/").unwrap();
        assert!(validate_url(&parsed).is_ok());
    }

    #[test]
    fn validate_rejects_missing_host() {
        let err = parse_url("http:///path").unwrap_err();
        assert!(err.message.contains("missing host"), "{}", err.message);
    }

    #[test]
    fn redact_removes_userinfo() {
        let u = Url::parse("http://alice:hunter2@example.com/path?q=1").unwrap();
        let r = redact(&u);
        assert!(!r.contains("alice"), "{r}");
        assert!(!r.contains("hunter2"), "{r}");
        assert!(r.contains("example.com"), "{r}");
    }

    #[test]
    fn redact_keeps_plain_url() {
        let u = Url::parse("https://example.com/a?b=1").unwrap();
        assert_eq!(redact(&u), "https://example.com/a?b=1");
    }
}
