//! The byobot core: the logbook, the schema/v1 contract and the commands that write to it.

#![forbid(unsafe_code)]
#![warn(clippy::panic, clippy::print_stdout, clippy::print_stderr)]

pub mod canonical;
mod combine;
pub mod contract;
pub mod error;
mod hlc;
pub mod ids;
mod index;
pub(crate) mod key;
pub mod library;
mod live;
mod mappers;
mod older;
mod plans;
mod progress;
pub mod query;
pub mod reads;
mod reducers;
pub mod review;
#[cfg(test)]
mod scratch;
pub mod sources;
pub mod store;
pub mod sync;
pub mod table;
pub mod time;
mod views;
mod weights;
mod workouts;
pub mod writes;
