//! # kit-hlc
//!
//! The time and identity primitives every kit app builds on. Pure: no IO, no clock, no
//! randomness. Callers inject wall time and ids.
//!
//! * [`Id`]: a 128-bit UUID-shaped identifier (device ids, op ids, entity ids), no `uuid` dependency.
//! * [`Hlc`] / [`HlcClock`]: hybrid logical clock. Total order `(physical, counter, device)`;
//!   text order equals logical order.
//! * [`CivilDate`], [`UtcMs`] and the helpers [`date::local_date`], [`date::start_of_day`]:
//!   calendar dates without a time zone database (callers pass the UTC offset in force when the
//!   fact was written, so DST never rewrites history).
//!
//! Features: `schemars` (JSON Schema), `openapi` (utoipa `ToSchema`).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_lossless
)]

#[macro_use]
mod macros;

pub mod date;
pub mod hlc;
pub mod id;

pub use date::{CivilDate, UtcMs};
pub use hlc::{Hlc, HlcClock};
pub use id::Id;
