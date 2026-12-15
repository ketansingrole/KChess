# 0025. Every HTTP client is built through kchess-host, with ring as the rustls provider

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
reqwest's TLS is rustls with the operating system's certificate store (`rustls-platform-verifier`) and takes its cryptography from the process-wide rustls provider. reqwest's default, aws-lc-rs, is a second crypto library compiled from C, while KChess already builds ring for its update patches. A client built without a provider installed panics when it first needs TLS.

## Decision
`client` installs ring as the default provider once, then returns `reqwest::Client::builder()`; an install error means a provider was already installed, which reqwest then uses. `tooling/xtask/src/boundaries.rs` refuses `reqwest::Client::builder()` and `reqwest::Client::new()` elsewhere.

## Consequences
Every HTTP client (Lichess, Chess.com, downloads, updater, Lichess pictures) starts at `kchess_host::http::client`.

rustls 0.23.48 deprecates `rustls::crypto::ring::default_provider` because ring has no post-quantum key exchange; `client` keeps ring under `#[expect(deprecated)]`, so connections use X25519, P-256 or P-384. Moving to aws-lc-rs, or a ring release with post-quantum groups, is the decision to revisit when rustls removes the ring provider.

## Where
- `crates/kchess-host/src/http.rs`: `module`
- `crates/kchess-host/src/http.rs`: `client`
