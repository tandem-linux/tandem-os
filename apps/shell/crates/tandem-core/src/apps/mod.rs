//! Domain backends for TandemOS first-party built-in applications.
//!
//! All modules under `tandem_core::apps` are pure safe Rust (`#![forbid(unsafe_code)]`),
//! completely decoupled from GPUI, and unit-tested against synthetic fixtures as well as
//! real Debian 13 Linux interfaces.

pub mod archive;
pub mod assistant;
pub mod audit;
pub mod capture;
pub mod clock;
pub mod disks;
pub mod editor;
pub mod keyring;
pub mod models;
pub mod monitor;
pub mod preview;
pub mod software;
pub mod tasks;
pub mod videos;
