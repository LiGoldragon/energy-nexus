//! What the Energy Nexus wants done in the world, generated from
//! `ethos/emission.ethos`, and, under `emit`, the call that does each, and
//! what the translator is tuned with, from `ethos/tuning.ethos`.

#[rustfmt::skip]
#[path = "generated/emission.rs"]
// What Flow answers a reminder is carried whole.
#[allow(clippy::large_enum_variant)]
mod generated;
#[cfg(feature = "emit")]
mod claude;
#[cfg(feature = "emit")]
mod codex;
#[cfg(feature = "emit")]
mod document;
#[cfg(feature = "emit")]
mod emit;
#[cfg(feature = "emit")]
#[rustfmt::skip]
#[path = "generated/tuning.rs"]
pub mod tuning;

pub use generated::*;
