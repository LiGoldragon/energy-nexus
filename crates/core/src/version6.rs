//! The layout of format version 6, written by energy-nexus 0.9.1 to 0.9.20:
//! a history of every reading, an `Allowed` that was always said, and the
//! instant 0 for a window's reset or a credit's expiry that was not named. The configuration and the latest
//! readings are carried; the history is not kept.
use crate::{Configuration, Latest};
use signal_energy_nexus::{
    Allowed, At, Duration, Expires, Instant, Level, Name, Provider, ResetId, ResetStatus, Resets,
    Used,
};

#[derive(rkyv::Archive, rkyv::Deserialize)]
pub struct Memory {
    latest_vector: Vec<LatestReading>,
    history: Vec<Reading>,
    configuration: Configuration,
}
#[derive(rkyv::Archive, rkyv::Deserialize)]
struct LatestReading {
    provider: Provider,
    reading: Reading,
    level: Level,
}
#[derive(rkyv::Archive, rkyv::Deserialize)]
struct Reading {
    provider: Provider,
    allowed: bool,
    window_vector: Vec<Window>,
    reset_vector: Vec<Reset>,
    at: At,
}
#[derive(rkyv::Archive, rkyv::Deserialize)]
struct Window {
    name: Name,
    used: Used,
    resets: Instant,
    duration: Duration,
}
#[derive(rkyv::Archive, rkyv::Deserialize)]
struct Reset {
    reset_id: ResetId,
    reset_status: ResetStatus,
    expires: Instant,
}
impl From<Memory> for crate::Memory {
    fn from(old: Memory) -> Self {
        Self {
            latest_vector: old.latest_vector.into_iter().map(Latest::from).collect(),
            configuration: old.configuration,
        }
    }
}
impl From<LatestReading> for Latest {
    fn from(old: LatestReading) -> Self {
        Self {
            provider: old.provider,
            reading: old.reading.into(),
            level: old.level,
        }
    }
}
impl From<Reading> for signal_energy_nexus::Reading {
    /// Claude says neither whether usage is allowed nor which resets there
    /// are: version 6 wrote `true` and an empty list for it.
    fn from(old: Reading) -> Self {
        let codex = old.provider == Provider::Codex;
        Self {
            provider: old.provider,
            allowed: Allowed(codex.then_some(old.allowed)),
            window_vector: old.window_vector.into_iter().map(Into::into).collect(),
            reset_vector_option: codex
                .then(|| old.reset_vector.into_iter().map(Into::into).collect()),
            at: old.at,
        }
    }
}
/// 0 was written where the provider named no instant.
fn named(instant: Instant) -> Option<Instant> {
    (instant.0 != 0).then_some(instant)
}
impl From<Window> for signal_energy_nexus::Window {
    fn from(old: Window) -> Self {
        Self {
            name: old.name,
            used: old.used,
            resets: Resets(named(old.resets)),
            duration: old.duration,
        }
    }
}
impl From<Reset> for signal_energy_nexus::Reset {
    fn from(old: Reset) -> Self {
        Self {
            reset_id: old.reset_id,
            reset_status: old.reset_status,
            expires: Expires(named(old.expires)),
        }
    }
}
