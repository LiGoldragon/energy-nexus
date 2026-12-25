//! The program that wrote `energy-v4-4c3a293.rkyv`: a Memory of envelope
//! format version 4, as energy-nexus 0.6.6 (4c3a293) writes it. It is not
//! built here: a version 4 file comes only from that build.
//!
//! How it was made, on the remote builder: `git archive 4c3a293` of
//! energy-nexus into a `mktemp -d` directory, on that revision's own pins
//! (signal-energy-nexus 3ff43e1 and meta-signal-energy-nexus a4f518f, whose
//! reminder recipient is signal-flow 0.90.0's `Address`); this file copied to
//! `crates/core/examples/writer.rs` there, and
//! `cargo run --example writer -- <directory>/energy.rkyv`. The tests of
//! `memory_admission.rs` read the file back with the current build and build
//! the same readings and settings through `readings` and `settings` below,
//! which they repeat.

use std::path::Path;

use energy_nexus_core::{Configuring, Memory, Remembering};
use energy_nexus_wire::Persisted;
use meta_signal_energy_nexus::{ProviderTarget, Set};
use signal_energy_nexus::{
    Address, Allowed, At, Baseline, Duration, Expires, Hour, Hours, Instant, Left, Level,
    Minutes, Name, Override, Percent, Provider, Reading, Recipient, Reminder, Reset, ResetId,
    ResetStatus, Resets, Since, Span, SpendBy_Data, Target, Threshold, TimeZone, Until, Used,
    Usefulness, Weekday, Window,
};

/// 2026-12-10 10:00:00 UTC, where the readings begin.
const BASE: i64 = 1_796_896_800;

fn window(name: Name, used: i64, resets: i64, minutes: i64) -> Window {
    Window {
        name,
        used: Used(Percent(used)),
        resets: Resets(Instant(resets)),
        duration: Duration(Minutes(minutes)),
    }
}

/// Four readings, in the order taken: each provider twice.
fn readings() -> Vec<Reading> {
    vec![
        Reading {
            provider: Provider::Claude,
            allowed: Allowed(true),
            window_vector: vec![
                window(Name::Session, 12, BASE + 3 * 3600, 300),
                window(Name::Week, 41, BASE + 2 * 86_400 + 5_400, 10_080),
                window(Name::FableWeek, 8, BASE + 2 * 86_400 + 5_400, 10_080),
            ],
            reset_vector: Vec::new(),
            at: At(Instant(BASE)),
        },
        Reading {
            provider: Provider::Codex,
            allowed: Allowed(true),
            window_vector: vec![
                window(Name::Session, 34, BASE + 4 * 3600 + 900, 300),
                window(Name::Week, 63, BASE + 4 * 86_400, 10_080),
            ],
            reset_vector: vec![Reset {
                reset_id: ResetId("reset-7f3a91".into()),
                reset_status: ResetStatus::Available,
                expires: Expires(Instant(BASE + 86_400 + 1_800)),
            }],
            at: At(Instant(BASE + 60)),
        },
        Reading {
            provider: Provider::Claude,
            allowed: Allowed(true),
            window_vector: vec![
                window(Name::Session, 47, BASE + 3 * 3600, 300),
                window(Name::Week, 44, BASE + 2 * 86_400 + 5_400, 10_080),
                window(Name::FableWeek, 8, BASE + 2 * 86_400 + 5_400, 10_080),
            ],
            reset_vector: Vec::new(),
            at: At(Instant(BASE + 2_400)),
        },
        Reading {
            provider: Provider::Codex,
            allowed: Allowed(false),
            window_vector: vec![
                window(Name::Session, 100, BASE + 4 * 3600 + 900, 300),
                window(Name::Week, 71, BASE + 4 * 86_400, 10_080),
            ],
            reset_vector: vec![Reset {
                reset_id: ResetId("reset-7f3a91".into()),
                reset_status: ResetStatus::Available,
                expires: Expires(Instant(BASE + 86_400 + 1_800)),
            }],
            at: At(Instant(BASE + 2_460)),
        },
    ]
}

/// Every setting the fixture holds but the reminder.
fn settings() -> Vec<Set> {
    vec![
        Set::Threshold(Threshold {
            level: Level::Fair,
            left: Left(Percent(35)),
        }),
        Set::RedeemExpiring(Minutes(720)),
        Set::RedeemUsedAtLeast(Percent(3)),
        Set::ProviderTarget(ProviderTarget {
            provider: Provider::Codex,
            target: Target::SpendBy(SpendBy_Data {
                hours: Hours(48),
                percent: Percent(92),
            }),
        }),
        Set::Span(Span {
            weekday_vector: vec![Weekday::Saturday, Weekday::Sunday],
            from: signal_energy_nexus::From(Hour(9)),
            to: signal_energy_nexus::To(Hour(13)),
            usefulness: Usefulness(Percent(50)),
        }),
        Set::Override(Override {
            since: Since(Instant(BASE + 86_400)),
            until: Until(Instant(BASE + 86_400 + 7_200)),
            usefulness: Usefulness(Percent(0)),
        }),
        Set::Baseline(Baseline(Percent(80))),
        Set::TimeZone(TimeZone("America/Mexico_City".into())),
    ]
}

/// The reminder: Codex at Low, to `{ Mind energyNexus Sol }`, an `Address`.
fn reminder() -> Reminder {
    Reminder {
        provider: Provider::Codex,
        level: Level::Low,
        recipient: Recipient(Address {
            aspect: signal_flow::Aspect::Mind,
            topic: signal_flow::Topic("energyNexus".into()),
            model: signal_flow::Model::Sol,
        }),
    }
}

fn main() {
    let path = std::env::args().nth(1).expect("the file to write");
    let mut memory = Memory::default();
    for reading in readings() {
        memory.remember(reading);
    }
    for set in settings() {
        memory.configure(set, Instant(BASE)).expect("a setting");
    }
    memory
        .configure(Set::Reminder(reminder()), Instant(BASE))
        .expect("the reminder");
    memory.save(Path::new(&path)).expect("written");
}
