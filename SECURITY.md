# Security Policy

## Supported Versions

Only the latest minor release receives security fixes. Older releases are
unsupported.

## Reporting a Vulnerability

Do not open a public issue for security bugs. Report privately through the
GitHub Security Advisory ("Report a vulnerability" on this repository) or by
email to the maintainer listed on crates.io.

Include: affected version, steps to reproduce, expected vs actual behaviour,
and whether the JSON input is untrusted.

## Scope

gronx handles potentially untrusted JSON. In scope:

- Memory safety: gronx uses `#![forbid(unsafe_code)]` in its own code.
- SSRF in URL fetch (`--features url`): the resolved address is validated
  before the request and revalidated on every redirect hop.
- Input-size and nesting limits (128 MiB input, 1 MiB line, depth and array
  index caps) and clean failures instead of panics or crashes.

## Known Limitations

- The URL guard blocks private/reserved address ranges and revalidates each
  redirect, but `ureq` 2.x may resolve DNS a second time at fetch time
  (DNS-rebinding / TOCTOU). Treat the tool's own DNS resolver as trusted.
- Flatten parse depth is bounded by `serde_json` (128 levels); ungron nesting
  depth by 512.

We do not guarantee protection against adversarial DNS.

## Response

You will get an acknowledgement within 5 business days, and a fix or triage
decision depending on severity.
