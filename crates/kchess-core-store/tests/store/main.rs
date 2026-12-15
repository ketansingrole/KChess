#![allow(
    clippy::disallowed_types,
    reason = "the store keeps the profile as JSON; its tests write it so"
)]

mod support {
    pub use kchess_core_testkit::store;
}

mod store_accounts;
mod store_games;
mod store_insights;
mod store_library_scale;
mod store_profiles;
