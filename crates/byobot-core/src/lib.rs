//! The byobot core: the logbook, the schema/v1 contract and the commands that write to it.

#![forbid(unsafe_code)]

pub mod canonical;
pub mod commands;
pub mod contract;
pub mod error;
pub mod hlc;
pub mod ids;
pub mod index;
pub mod library;
pub mod mappers;
pub mod occurrences;
pub mod query;
pub mod reads;
pub mod reducers;
pub mod review;
pub mod sources;
pub mod store;
pub mod swaps;
pub mod table;
pub mod time;
pub mod views;
