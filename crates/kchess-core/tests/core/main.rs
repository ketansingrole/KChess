#![allow(
    clippy::disallowed_types,
    reason = "the core reads Lichess and Chess.com, and keeps the profile, as JSON; its tests write them so"
)]

use kchess_core_testkit::lichess_http as fixtures;
#[path = "../support/lichess_sim.rs"]
mod lichess_sim;
#[path = "../support/signed_in.rs"]
mod signed_in;
#[path = "../support/mod.rs"]
mod support;

mod ai_connection;
mod broadcast_alerts;
mod core_close;
mod core_migration;
mod core_startup;
mod core_wiring;
mod delete_all_data;
mod engine_admission;
mod explorer_assistance;
mod facade_accounts;
mod facade_dispatch;
mod facade_effects;
mod facade_gamedb;
mod facade_online_play;
mod facade_puzzles;
mod facade_studies;
mod facade_tournaments;
mod gamedb_edit;
mod gamedb_event;
mod gamedb_lichess;
mod gamedb_lookups;
mod gamedb_master;
mod gamedb_novelty;
mod gamedb_player;
mod gamedb_tcec;
mod gamedb_tidy;
mod gamedb_tournament;
mod human_model;
mod jobs;
mod lichess_bulk_pairing;
mod lichess_external_engine;
mod lichess_permissions;
mod own_pictures;
mod profile_lock;
mod settings_backup;
mod simulation;
mod store_import;
mod store_reviews;
mod tablebase;
mod voice_model_facade;
mod wire_accounts;
mod wire_library;
mod wire_play;
