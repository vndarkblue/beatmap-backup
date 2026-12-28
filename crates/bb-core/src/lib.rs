//! `bb-core`: Pure domain models, enums, status mappers, and error contracts.
//!
//! Zero OS I/O, zero SQLite, zero network, zero Tauri coupling.

pub mod dependency;
pub mod error;
pub mod models;
pub mod score_calc;
pub mod status;

pub use dependency::*;
pub use error::{CoreError, ErrorCode, IpcError};
pub use models::*;
pub use status::{
    lazer_status_label, stable_status_label, status_from_lazer_int, status_from_stable_byte,
    BeatmapStatus,
};
