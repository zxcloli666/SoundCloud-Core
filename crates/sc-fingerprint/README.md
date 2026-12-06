# sc-fingerprint

Browser TLS and HTTP/2 fingerprint emulation over `wreq` and `wreq-util`, with 44 supported profiles (default `chrome_137`), legacy HTTP/2 priority and key-share setup, call-site-first header ordering (`CallSiteFirst`), and a process-wide cached `Arc<wreq::Client>` pool. Does not implement edge routing, DoH, proxies, or retries (those live in `sc-net`).

## Wire it

- Needs: no other workspace crates (re-exports `wreq`).
- Ports: none.
- Module order: standalone library, no `register` call; optional `SC_IMPERSONATE` env var overrides the default profile.

```rust
let client = sc_fingerprint::client(None)?;
let custom = sc_fingerprint::builder(Some("chrome_137")).build()?;
```

## Owns

- Env var: `SC_IMPERSONATE` (`PROFILE_ENV`) selecting an impersonation profile from `supported_profiles()`.
- No slices, families, RPC methods, events, streams, routes, or store docs.

## Runs on its own

None.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-fingerprint
```
