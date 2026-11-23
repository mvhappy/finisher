//! The index of the feature modules (#323): one `mod` line and one `ALL` entry per feature,
//! sorted by feature name. Hand-written until the registries plan's emitter writes it (its
//! Task 2); a new code is a row in its feature's file, never a line here.

use crate::Entry;

pub mod agent;
pub mod analysis;
pub mod auth;
pub mod cli;
pub mod core;
pub mod devices;
pub mod jobs;
pub mod library;
pub mod media;
pub mod plugins;
pub mod registry;
pub mod review;
pub mod server;
pub mod store;

/// Every feature's rows, by feature name.
pub const ALL: &[&[Entry]] = &[
    agent::CODES,
    analysis::CODES,
    auth::CODES,
    cli::CODES,
    core::CODES,
    devices::CODES,
    jobs::CODES,
    library::CODES,
    media::CODES,
    plugins::CODES,
    registry::CODES,
    review::CODES,
    server::CODES,
    store::CODES,
];
