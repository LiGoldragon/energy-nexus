//! Level, redeem and settings, on the memory `matrix.datom` begins with.

use energy_nexus_core::*;
use meta_signal_energy_nexus::Set;
use signal_energy_nexus::*;
use translator::Worded;

/// The memory a place begins with.
fn begun() -> Memory {
    Memory::read(include_str!("../matrix.datom")).expect("a memory")
}

fn spend_by(hours: i64) -> Target {
    Target::SpendBy(signal_energy_nexus::SpendBy_Data {
        hours: Hours(hours),
        percent: Percent(100),
    })
}
fn reset(id: &str, expires: Option<i64>) -> Reset {
    Reset {
        reset_id: signal_energy_nexus::ResetId(id.into()),
        reset_status: ResetStatus::Available,
        expires: Expires(expires.map(Instant)),
    }
}
fn reading(allowed: bool, used: i64) -> Reading {
    Reading {
        provider: Provider::Codex,
        allowed: Allowed(Some(allowed)),
        window_vector: vec![Window {
            name: Name::Week,
            used: Used(Percent(used)),
            resets: Resets(Some(Instant(200))),
            duration: Duration(Minutes(10080)),
        }],
        reset_vector_option: Some(vec![reset("soon", Some(130))]),
        at: At(Instant(100)),
    }
}
#[test]
fn a_new_memory_spends_each_provider_a_day_before_its_reset() {
    let targets = begun().configuration.targets.0;
    assert_eq!(targets.len(), 2);
    for provider in [Provider::Claude, Provider::Codex] {
        let held = targets
            .iter()
            .find(|entry| entry.provider == provider)
            .unwrap_or_else(|| panic!("{provider:?} has a target"));
        assert_eq!(held.target, spend_by(24));
    }
}
#[test]
fn provider_denial_is_out() {
    assert_eq!(reading(false, 10).level(&begun().configuration), Level::Out)
}
#[test]
fn a_provider_that_says_nothing_of_it_is_not_out() {
    let mut silent = reading(true, 100);
    silent.allowed = Allowed(None);
    assert_eq!(silent.level(&begun().configuration), Level::Low)
}
#[test]
fn history_keeps_changes_per_provider_and_latest_keeps_the_new_time() {
    let mut memory = begun();
    let first = reading(true, 10);
    let claude = Reading {
        provider: Provider::Claude,
        ..first.clone()
    };
    let duplicate = Reading {
        at: At(Instant(101)),
        ..first.clone()
    };
    let last = reading(true, 90);
    memory.remember(first.clone());
    memory.remember(claude.clone());
    memory.remember(duplicate.clone());
    assert_eq!(memory.latest(&Provider::Codex).unwrap().reading, duplicate);
    let change = memory.remember(last.clone());
    assert_eq!(change.old.0, Some(Level::Plenty));
    assert_eq!(memory.latest_vector.len(), 2);
    let latest = memory.latest(&Provider::Codex).unwrap();
    assert_eq!(latest.level, Level::Low);
    assert_eq!(latest.reading, last);
    assert_eq!(memory.history.0, [first, claude, last]);
}
#[test]
fn a_redeem_spends_the_available_reset_soonest_to_expire() {
    let mut memory = begun();
    let held = |allowed, resets| Reading {
        reset_vector_option: resets,
        ..reading(allowed, 10)
    };
    let id = |memory: &Memory| {
        memory
            .requested(&Provider::Codex, 100, &Redemptions(vec![]))
            .map(|reset| reset.reset_id.0)
    };
    assert!(matches!(id(&memory), Err(Refused::RuleRefused(_))));
    // Refused by Codex: the soonest, and one that never expires is last.
    let two = vec![reset("never", None), reset("soon", Some(900_000))];
    memory.remember(held(false, Some(two)));
    assert_eq!(id(&memory), Ok("soon".into()));
    memory.remember(held(false, Some(vec![reset("never", None)])));
    assert_eq!(id(&memory), Ok("never".into()));
    // Allowed by Codex: only one that expires within the rule's minutes.
    memory.remember(held(true, Some(vec![reset("soon", Some(900_000))])));
    assert!(matches!(id(&memory), Err(Refused::RuleRefused(_))));
    memory.remember(held(true, Some(vec![reset("soon", Some(130))])));
    assert_eq!(id(&memory), Ok("soon".into()));
    // One already past its expiry is none.
    memory.remember(held(false, Some(vec![reset("past", Some(90))])));
    assert_eq!(id(&memory), Err(Refused::NoReset));
    memory.remember(held(false, None));
    assert!(matches!(id(&memory), Err(Refused::RuleRefused(_))));
}
#[test]
fn a_setting_that_changes_nothing_is_refused() {
    let mut memory = begun();
    let stretch = |until| signal_energy_nexus::Override {
        since: signal_energy_nexus::Since(Instant(10)),
        until: signal_energy_nexus::Until(Instant(until)),
        usefulness: signal_energy_nexus::Usefulness(Percent(0)),
    };
    let now = Instant(100);
    assert!(memory
        .configure(Set::RemoveOverride(stretch(200)), now)
        .is_err());
    assert!(memory.configure(Set::Override(stretch(100)), now).is_err());
    assert_eq!(memory.configuration, begun().configuration);
    assert!(memory.configure(Set::Override(stretch(200)), now).is_ok());
}
#[test]
fn pace_compares_week_usage_to_spend_by_target() {
    let mut value = reading(true, 92);
    value.at = At(Instant(50));
    value.window_vector[0].resets = Resets(Some(Instant(150)));
    value.window_vector[0].duration = Duration(Minutes(2));
    let configuration = Configuration {
        targets: Targets(vec![ProviderTarget {
            provider: Provider::Codex,
            target: spend_by(0),
        }]),
        ..begun().configuration
    };
    let pace = value
        .pace(&configuration, &jiff::tz::TimeZone::UTC)
        .remove(0);
    assert_eq!(pace.used, Used(Percent(92)));
    assert_eq!(pace.standing, Standing::Over);
    assert!(pace.expected.0 .0 < pace.used.0 .0);
}
#[test]
fn the_next_reset_is_the_soonest_from_now() {
    let mut value = reading(true, 10);
    value.window_vector.push(Window {
        name: Name::Session,
        used: Used(Percent(5)),
        resets: Resets(Some(Instant(150))),
        duration: Duration(Minutes(300)),
    });
    value.window_vector.push(Window {
        name: Name::FableWeek,
        used: Used(Percent(5)),
        resets: Resets(None),
        duration: Duration(Minutes(10080)),
    });
    assert_eq!(value.next_reset(150), Some(Instant(150)), "in its second");
    assert_eq!(value.next_reset(151), Some(Instant(200)));
    assert_eq!(value.next_reset(201), None);
}
#[test]
fn a_target_applies_to_both_week_windows_and_not_the_session() {
    let mut value = reading(true, 40);
    for (name, used, duration) in [(Name::FableWeek, 60, 10080), (Name::Session, 30, 300)] {
        value.window_vector.push(Window {
            name,
            used: Used(Percent(used)),
            resets: Resets(Some(Instant(200))),
            duration: Duration(Minutes(duration)),
        });
    }
    let configuration = Configuration {
        targets: Targets(vec![ProviderTarget {
            provider: Provider::Codex,
            target: spend_by(24),
        }]),
        ..begun().configuration
    };
    let pace = value.pace(&configuration, &jiff::tz::TimeZone::UTC);
    assert_eq!(pace.len(), 3);
    assert_eq!(pace[0].name, Name::Week);
    assert_eq!(pace[0].target, spend_by(24));
    assert_eq!(pace[1].name, Name::FableWeek);
    assert_eq!(pace[1].target, spend_by(24));
    assert_eq!(pace[2].name, Name::Session);
    assert_eq!(pace[2].target, Target::Even);
}
#[test]
fn a_configuration_that_breaks_a_rule_is_not_valid() {
    let mut configuration = begun().configuration;
    assert_eq!(configuration.validate(), Ok(()));
    configuration.redeem_expiring = RedeemExpiring(Minutes(0));
    assert!(configuration.validate().is_err());
}
