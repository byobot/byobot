//! The byobot core: the logbook, the schema/v1 contract and the commands that write to it.

#![forbid(unsafe_code)]

pub mod canonical;
pub mod commands;
pub mod contract;
pub mod hlc;
pub mod ids;
pub mod index;
pub mod iso;
pub mod library;
pub mod mappers;
pub mod num;
pub mod occurrences;
pub mod query;
pub mod reducers;
pub mod relay;
pub mod sources;
pub mod store;
pub mod views;
pub mod wall;
