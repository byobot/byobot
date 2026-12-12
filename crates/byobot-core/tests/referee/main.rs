//! The referee: the core checked against the naive model in byobot-model, and each part against its own rules.

// This crate lives under crates/, and Clippy only treats a path starting with tests/ as an integration test.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::dbg_macro, clippy::todo, clippy::unimplemented)]

mod scale;
mod scenarios;
mod world;

mod convergence;
mod crash;
mod durability;
mod exchange;
mod fixtures;
mod library;
mod machine;
mod model;
mod sources;
mod sync;
mod synth;
mod table;
mod traces;
mod versions;
mod views;
mod writes;
mod year;
