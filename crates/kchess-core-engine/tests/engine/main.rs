#![allow(
    clippy::disallowed_types,
    reason = "the engine services answer JSON; their tests write it so"
)]

#[path = "../support/mod.rs"]
mod support;

mod engine_analysis;
mod engine_analysis_pace;
mod engine_options;
mod engine_review;
mod engine_review_random;
mod engine_scheduler;
mod engine_search;
mod engine_services_stockfish;
mod engine_variant_fairy;
mod managed_install;
#[cfg(unix)]
mod uci_lifecycle;
