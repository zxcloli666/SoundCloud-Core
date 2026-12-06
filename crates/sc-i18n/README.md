# sc-i18n

Embedded user-facing string tables for Rust crates in 7 languages (`en`, `ru`, `tr`, `ko`, `pt`, `es`, `fr`) across 18 namespaces, with `{placeholder}` substitution, English fallback, and CLDR plural suffixes. Does not store active language state, persist settings, or register on `sc-app`.

## Wire it

- Needs: no other workspace crates.
- Ports: none.
- Module order: pure library, no `register` call; tables initialize lazily via `OnceLock`.

```rust
use sc_i18n::{plural_suffix, text, text_with, Lang};

let lang = Lang::parse("ru").unwrap_or(Lang::En);
let label = text(lang, "link.login_waiting");
let msg = text_with(lang, "local.imported", &[("count", "3")]);
let suffix = plural_suffix(lang, 3);
```

## Owns

- Embedded string tables for 7 languages across 18 namespaces: `chat`, `tray`, `dialog`, `netcheck`, `eq`, `discord`, `obs`, `themes`, `link`, `local`, `video`, `pay`, `import`, `app_icon`, `rooms`, `library`, `news`, `update` (looked up as `<namespace>.<key>`).
- No slices, families, RPC methods, events, streams, routes, or store docs.

## Runs on its own

None.

## Platforms

Builds on Windows, macOS, Linux, Android, and iOS with no platform-specific code or mobile ports.

## Test

```sh
cargo test -p sc-i18n
```
