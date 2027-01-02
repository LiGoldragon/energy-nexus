//! What the Energy Nexus remembers, generated from `logos/matrix.logos`, what
//! it attempts, from `logos/operation.logos`, and its rules.

#[rustfmt::skip]
#[path = "generated/matrix.rs"]
mod matrix;
#[rustfmt::skip]
#[path = "generated/operation.rs"]
pub mod operation;

pub use matrix::*;
pub use operation::{LevelChange, Old};

mod usefulness;
pub use usefulness::{ScheduleChecking, SpanReading, UsefulTime};

use meta_signal_energy_nexus::{ConfigureRefused, Set};
use signal_energy_nexus::{
    Expected, Hours, HoursLeft, Instant, Level, Name, Pace, PerUsefulHour, Percent, Provider,
    Reading, Refused, Reminder, Reset, ResetStatus, Standing, Target, Used, UsefulLeft,
};

/// The rules a record's content keeps.
pub trait Validating {
    fn validate(&self) -> Result<(), String>;
}
impl Validating for Target {
    /// A target short of whole spends between none and all of its window, and
    /// falls a whole number of hours, none or more, before the window resets;
    /// a window shorter than that is known only where the pace is computed.
    fn validate(&self) -> Result<(), String> {
        match self {
            Target::Even => Ok(()),
            Target::SpendBy(spend) if spend.hours.0 < 0 => {
                Err("a target's hours before the reset must not be negative".into())
            }
            Target::SpendBy(spend) if !(0..=100).contains(&spend.percent.0) => {
                Err("a target's percent must be between 0 and 100".into())
            }
            Target::SpendBy(_) => Ok(()),
        }
    }
}
impl Validating for signal_energy_nexus::TimeZone {
    /// A configured zone is a name the zone database knows.
    fn validate(&self) -> Result<(), String> {
        jiff::tz::TimeZone::get(&self.0)
            .map(|_| ())
            .map_err(|error| format!("{} is no time zone: {error}", self.0))
    }
}
impl Validating for Configuration {
    /// The rules `Memory::configure` enforces, kept by every memory the Nexus
    /// starts with.
    fn validate(&self) -> Result<(), String> {
        if self.redeem_expiring.0 .0 <= 0 {
            return Err("minutes must be positive".into());
        }
        if !(0..=100).contains(&self.redeem_used_at_least.0 .0) {
            return Err("percent must be between 0 and 100".into());
        }
        for threshold in &self.threshold_vector {
            if threshold.level == Level::Out || !(0..=100).contains(&threshold.left.0 .0) {
                return Err(
                    "Out follows provider allowance; threshold percent must be between 0 and 100"
                        .into(),
                );
            }
        }
        for target in &self.targets.0 {
            target.target.validate()?;
        }
        for span in &self.schedule.0 {
            span.check()?;
        }
        for stretch in &self.override_vector {
            stretch.check()?;
        }
        if let Some(zone) = &self.time_zone_option {
            zone.validate()?;
        }
        self.baseline.check()
    }
}
/// The zone the owner's hours are read in.
pub trait OwnerZone {
    fn owner_zone(&self) -> jiff::tz::TimeZone;
}
impl OwnerZone for Configuration {
    /// The configured zone, or the system's while none is set. A configured
    /// name resolves (`Validating`), and the zone database is bundled.
    fn owner_zone(&self) -> jiff::tz::TimeZone {
        match &self.time_zone_option {
            Some(zone) => jiff::tz::TimeZone::get(&zone.0).expect("a configured zone resolves"),
            None => jiff::tz::TimeZone::system(),
        }
    }
}

/// Pace counts time in useful hours: each hour of a window at the
/// usefulness its owner gave it (vision energy-nexus, "Pace").
pub trait Pacing {
    /// The pace at the reading's instant of each window whose reset is named,
    /// the owner's hours read in `zone` (`OwnerZone::owner_zone` of the
    /// configuration).
    fn pace(&self, configuration: &Configuration, zone: &jiff::tz::TimeZone) -> Vec<Pace>;
}
impl Pacing for Reading {
    fn pace(&self, configuration: &Configuration, zone: &jiff::tz::TimeZone) -> Vec<Pace> {
        let useful = UsefulTime::new(configuration, zone);
        self.window_vector
            .iter()
            .filter_map(|window| {
                let resets = window.resets.0.as_ref()?.0;
                // A provider's target paces both week windows, Week and
                // FableWeek; the Session takes none and is paced evenly.
                let target = match window.name {
                    Name::Week | Name::FableWeek => configuration
                        .targets
                        .0
                        .iter()
                        .find(|configured| configured.provider == self.provider)
                        .map(|configured| configured.target.clone())
                        .unwrap_or(Target::Even),
                    Name::Session => Target::Even,
                };
                let used = window.used.0 .0.clamp(0, 100);
                let start = resets - window.duration.0 .0 * 60;
                // The instant the target ends at and how much of the window
                // it spends by then: the whole window by its reset, or a
                // percent of it by so many hours before this window's reset,
                // which recurs with every reset. A target of more hours than
                // the window lasts does not reach it: this window is paced
                // as Even.
                let (deadline, goal, target) = match target {
                    Target::SpendBy(spend)
                        if (0..=window.duration.0 .0 * 60 / 3_600).contains(&spend.hours.0) =>
                    {
                        (
                            resets - spend.hours.0 * 3_600,
                            spend.percent.0.clamp(0, 100),
                            Target::SpendBy(spend),
                        )
                    }
                    Target::SpendBy(_) | Target::Even => (resets, 100, Target::Even),
                };
                let at = self.at.0 .0;
                let now = at.clamp(start.min(deadline), deadline.max(start));
                let spent = useful.weight(start, now);
                let left = useful.weight(now, deadline);
                let expected = match spent + left {
                    0 => {
                        // No useful time in the whole window: time counts plainly.
                        let whole = (deadline - start).max(0);
                        let elapsed = i128::from((at - start).clamp(0, whole));
                        let whole = i128::from(whole.max(1));
                        (elapsed * i128::from(goal) + whole / 2) / whole
                    }
                    whole => (spent * i128::from(goal) + whole / 2) / whole,
                } as i64;
                let expected = expected.clamp(0, 100);
                let seconds_left = (deadline - at).max(0);
                Some(Pace {
                    provider: self.provider.clone(),
                    name: window.name.clone(),
                    target,
                    expected: Expected(Percent(expected)),
                    used: Used(Percent(used)),
                    // The session is a ceiling on the rate of work: spent out,
                    // it is a fault in the pace, whatever it was expected to be.
                    standing: match used.cmp(&expected) {
                        _ if window.name == Name::Session && used >= 100 => Standing::Spent,
                        std::cmp::Ordering::Greater => Standing::Over,
                        std::cmp::Ordering::Less => Standing::Under,
                        std::cmp::Ordering::Equal => Standing::On,
                    },
                    hours_left: HoursLeft(Hours((seconds_left + 1_800) / 3_600)),
                    useful_left: UsefulLeft(UsefulTime::hours(left)),
                    per_useful_hour: PerUsefulHour(UsefulTime::per_useful_hour(goal - used, left)),
                })
            })
            .collect()
    }
}

/// When a reading says its provider's next window resets.
pub trait Resetting {
    /// The soonest window reset no earlier than `now`; none when no window
    /// names one.
    fn next_reset(&self, now: i64) -> Option<Instant>;
    /// Whether a window the reading holds has reset by `now`: what it says of
    /// that window is over.
    fn has_reset(&self, now: i64) -> bool;
}
impl Resetting for Reading {
    fn next_reset(&self, now: i64) -> Option<Instant> {
        let resets = self.window_vector.iter();
        resets
            .filter_map(|window| window.resets.0)
            .filter(|resets| resets.0 >= now)
            .min_by_key(|resets| resets.0)
    }
    fn has_reset(&self, now: i64) -> bool {
        let mut resets = self.window_vector.iter();
        resets.any(|window| window.resets.0.as_ref().is_some_and(|at| at.0 <= now))
    }
}

pub trait Levelling {
    fn level(&self, configuration: &Configuration) -> Level;
}
impl Levelling for Reading {
    fn level(&self, configuration: &Configuration) -> Level {
        if self.allowed.0 == Some(false) {
            return Level::Out;
        }
        let left = 100
            - self
                .window_vector
                .iter()
                .map(|window| window.used.0 .0)
                .max()
                .unwrap_or(0);
        configuration
            .threshold_vector
            .iter()
            .filter(|threshold| threshold.level != Level::Out && left >= threshold.left.0 .0)
            .max_by_key(|threshold| threshold.left.0 .0)
            .map(|threshold| threshold.level.clone())
            .unwrap_or(Level::Low)
    }
}
pub trait Remembering {
    fn remember(&mut self, reading: Reading) -> LevelChange;
    fn latest(&self, provider: &Provider) -> Option<&Latest>;
}
impl Remembering for Memory {
    fn remember(&mut self, reading: Reading) -> LevelChange {
        let level = reading.level(&self.configuration);
        let previous = self.latest(&reading.provider);
        let changed = previous.is_none_or(|latest| {
            let held = &latest.reading;
            held.allowed != reading.allowed
                || held.window_vector != reading.window_vector
                || held.reset_vector_option != reading.reset_vector_option
        });
        let old = previous.map(|latest| latest.level.clone());
        if changed {
            self.history.0.push(reading.clone());
        }
        self.latest_vector
            .retain(|latest| latest.provider != reading.provider);
        let latest = Latest {
            provider: reading.provider.clone(),
            reading,
            level,
        };
        self.latest_vector.push(latest.clone());
        LevelChange {
            old: Old(old),
            latest,
        }
    }
    fn latest(&self, provider: &Provider) -> Option<&Latest> {
        self.latest_vector
            .iter()
            .find(|latest| &latest.provider == provider)
    }
}
pub trait Configuring {
    /// Applies one setting at `now`; a change of the schedule removes every
    /// override whose Until has passed.
    fn configure(&mut self, set: Set, now: Instant) -> Result<Set, ConfigureRefused>;
    fn configuration(&self) -> &Configuration;
}
/// A refusal in words.
fn rule(words: impl Into<String>) -> ConfigureRefused {
    ConfigureRefused(words.into())
}
/// A setting that is one of many: added once, and removed only when there.
fn add<T: PartialEq>(held: &mut Vec<T>, value: T) {
    if !held.contains(&value) {
        held.push(value)
    }
}
fn remove<T: PartialEq>(held: &mut Vec<T>, value: &T) -> Result<(), ConfigureRefused> {
    let at = held
        .iter()
        .position(|known| known == value)
        .ok_or_else(|| rule("nothing was removed: no such setting is held"))?;
    held.remove(at);
    Ok(())
}
impl Configuring for Memory {
    fn configure(&mut self, set: Set, now: Instant) -> Result<Set, ConfigureRefused> {
        let set = match set {
            Set::Span(span) => Set::Span(span.normalized()),
            Set::RemoveSpan(span) => Set::RemoveSpan(span.normalized()),
            other => other,
        };
        let mut next = self.configuration.clone();
        match set.clone() {
            Set::Threshold(value) => {
                next.threshold_vector
                    .retain(|known| known.level != value.level);
                next.threshold_vector.push(value)
            }
            Set::Reminder(value) => add(&mut next.reminder_vector, value),
            Set::RemoveReminder(value) => remove(&mut next.reminder_vector, &value)?,
            Set::RedeemExpiring(value) => next.redeem_expiring = RedeemExpiring(value),
            Set::RedeemUsedAtLeast(value) => next.redeem_used_at_least = RedeemUsedAtLeast(value),
            Set::Target(value) => {
                next.targets
                    .0
                    .retain(|known| known.provider != value.provider);
                next.targets.0.push(value)
            }
            Set::Span(value) => add(&mut next.schedule.0, value),
            Set::RemoveSpan(value) => remove(&mut next.schedule.0, &value)?,
            Set::Override(value) => {
                if value.until.0 .0 <= now.0 {
                    return Err(rule("the override has already ended"));
                }
                add(&mut next.override_vector, value)
            }
            Set::RemoveOverride(value) => remove(&mut next.override_vector, &value)?,
            Set::Baseline(value) => next.baseline = value,
            Set::TimeZone(value) => next.time_zone_option = Some(value),
        }
        if matches!(
            set,
            Set::Span(_)
                | Set::RemoveSpan(_)
                | Set::Override(_)
                | Set::RemoveOverride(_)
                | Set::Baseline(_)
                | Set::TimeZone(_)
        ) {
            next.override_vector
                .retain(|stretch| stretch.until.0 .0 > now.0);
        }
        next.validate().map_err(rule)?;
        self.configuration = next;
        Ok(set)
    }
    fn configuration(&self) -> &Configuration {
        &self.configuration
    }
}
impl Configuration {
    pub fn deadline(&self, expires: Instant) -> i64 {
        expires
            .0
            .saturating_sub(self.redeem_expiring.0 .0.saturating_mul(60))
    }
}
impl Redemptions {
    /// A later stale listing cannot bring back a credit already spent.
    pub fn retired(&self, reset: &Reset) -> bool {
        self.0.iter().any(|entry| {
            entry.reset.reset_id == reset.reset_id
                && matches!(
                    entry.refused_option,
                    None | Some(Refused::AlreadyRedeemed | Refused::NoCredit)
                )
        })
    }
}
impl Memory {
    pub fn available<'a>(
        &'a self,
        journal: &'a Redemptions,
        now: i64,
    ) -> impl Iterator<Item = &'a Reset> {
        self.latest(&Provider::Codex)
            .and_then(|latest| latest.reading.reset_vector_option.as_ref())
            .into_iter()
            .flatten()
            .filter(move |reset| {
                reset.reset_status == ResetStatus::Available
                    && reset.expires.0.is_none_or(|at| at.0 > now)
                    && !journal.retired(reset)
            })
    }
    pub fn week_used(&self) -> bool {
        self.latest(&Provider::Codex).is_some_and(|latest| {
            latest.reading.window_vector.iter().any(|window| {
                window.name == Name::Week
                    && window.used.0 .0 >= self.configuration.redeem_used_at_least.0 .0
            })
        })
    }
    pub fn requested(
        &self,
        provider: &Provider,
        now: i64,
        journal: &Redemptions,
    ) -> Result<Reset, Refused> {
        let refused = |words: &str| Err(Refused::RuleRefused(words.into()));
        if provider != &Provider::Codex {
            return refused("only Codex supplies resets");
        }
        let Some(latest) = self.latest(provider) else {
            return refused("no reading is held");
        };
        if latest.reading.reset_vector_option.is_none() {
            return refused("the reading held does not list the resets");
        }
        let reset = self
            .available(journal, now)
            .min_by_key(|reset| reset.expires.0.map_or(i64::MAX, |at| at.0))
            .ok_or(Refused::NoReset)?;
        let expiring = reset
            .expires
            .0
            .is_some_and(|at| self.configuration.deadline(at) <= now);
        if latest.reading.allowed.0 == Some(false) || (expiring && self.week_used()) {
            Ok(reset.clone())
        } else {
            refused("neither usage denial nor the expiry rule permits redemption")
        }
    }
}
pub trait Reminding {
    fn reminders_for(&self, provider: &Provider, level: &Level) -> Vec<Reminder>;
}
impl Reminding for Memory {
    fn reminders_for(&self, provider: &Provider, level: &Level) -> Vec<Reminder> {
        self.configuration
            .reminder_vector
            .iter()
            .filter(|r| &r.provider == provider && &r.level == level)
            .cloned()
            .collect()
    }
}

/// User units are ready once every socket owned by this process is serving.
/// The protocol is shared by the daemon and translator, not by their clients.
pub fn ready() -> std::io::Result<()> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram};
    let Some(path) = std::env::var_os("NOTIFY_SOCKET") else {
        return Ok(());
    };
    let address = match path.as_encoded_bytes().strip_prefix(b"@") {
        Some(name) => SocketAddr::from_abstract_name(name),
        None => SocketAddr::from_pathname(std::path::Path::new(&path)),
    }?;
    UnixDatagram::unbound()?.send_to_addr(b"READY=1", &address)?;
    Ok(())
}
