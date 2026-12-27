//! The referee: the core checked against the naive model in byobot-model, and each part against its own rules.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::dbg_macro,
    clippy::todo,
    clippy::unimplemented,
    reason = "clippy.toml's test allowances only reach paths starting with tests/, and this crate lives under crates/"
)]

mod scale;
mod scenarios;
mod world;

mod combine;
mod convergence;
mod crash;
mod durability;
mod exchange;
mod fixtures;
mod library;
mod live;
mod machine;
mod model;
mod progress;
mod repeat;
mod sources;
mod sync;
mod synth;
mod table;
mod traces;
mod versions;
mod views;
mod writes;
mod year;
