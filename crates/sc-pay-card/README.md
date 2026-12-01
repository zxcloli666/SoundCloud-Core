# sc-pay-card

Sandboxed card runner for signed payment bundles (Lua 5.4 + Ed25519 + P-256 ECDH-ES JWE).

Kept separate from `sc-pay` so the Lua sandbox and card-handling cryptography stay isolated with no `sc-app`, `sc-net`, `sc-auth` or `sc-rpc` dependencies.

## Checks

```sh
cargo test -p sc-pay-card
```
