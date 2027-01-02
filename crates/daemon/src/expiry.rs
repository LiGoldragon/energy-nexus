//! One absolute wake-up, independent of the rate-limit windows.
use super::*;
use signal_energy_nexus::{Redemption, ResetId};

#[derive(Debug, PartialEq, Eq)]
struct Wake {
    reset: Reset,
    at: i64,
}

pub(super) struct Expiry {
    alarm: Arc<OwnedFd>,
    armed: Option<Wake>,
    pub(super) judged: Vec<(ResetId, Instant)>,
    retries: Vec<i64>,
    archive: Archive,
    pub(super) journal: Redemptions,
}

impl Expiry {
    pub(super) fn open(alarm: Arc<OwnedFd>) -> io::Result<Self> {
        Self::load(alarm, Archive("redemption.signal"))
    }

    fn load(alarm: Arc<OwnedFd>, archive: Archive) -> io::Result<Self> {
        let journal = match archive.read() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Redemptions(vec![]),
            other => other?,
        };
        let retries = include_str!("../retries.seconds")
            .split_whitespace()
            .map(|seconds| seconds.parse().map_err(io::Error::other))
            .collect::<io::Result<_>>()?;
        Ok(Self {
            alarm,
            armed: None,
            judged: vec![],
            retries,
            archive,
            journal,
        })
    }

    fn record(&mut self, reset: Reset, refused_option: Option<Refused>, instant: Instant) {
        self.journal.0.push(Redemption {
            reset,
            instant,
            refused_option,
        });
        self.archive
            .write(&self.journal)
            .expect("redemption persisted");
    }

    fn next(&self, memory: &Memory, time: i64) -> Option<Wake> {
        memory
            .available(&self.journal, time)
            .filter_map(|reset| {
                let expires = reset.expires.0?;
                let id = &reset.reset_id;
                if self.judged.contains(&(id.clone(), expires)) {
                    return None;
                }
                let mut at = memory.configuration.deadline(expires);
                let mut failures = self.journal.0.iter().filter_map(|entry| {
                    if &entry.reset.reset_id == id && entry.reset.expires == reset.expires {
                        let retry_after = match &entry.refused_option {
                            Some(Refused::ProviderDown(failure)) => failure.retry_after.0,
                            Some(Refused::NothingToReset) => None,
                            _ => return None,
                        };
                        return Some((entry.instant.0, retry_after));
                    }
                    None
                });
                if let Some((last, retry_after)) = failures.next_back() {
                    let wait = *self.retries.get(failures.count())?;
                    let remaining = expires.0.saturating_sub(last);
                    let delay = wait.min(remaining / 2).max(1);
                    let after = retry_after.map_or(delay, |seconds| seconds.0.max(delay));
                    at = at.max(last.saturating_add(after));
                }
                (at < expires.0).then(|| Wake {
                    reset: reset.clone(),
                    at,
                })
            })
            .min_by_key(|wake| wake.reset.expires.0.map(|at| at.0))
    }

    pub(super) fn schedule(&mut self, memory: &Memory, time: i64) {
        let next = self.next(memory, time);
        if next == self.armed {
            return;
        }
        let alarm = Itimerspec {
            it_interval: Timespec::default(),
            it_value: Timespec {
                tv_sec: next.as_ref().map_or(0, |wake| wake.at.max(1)),
                tv_nsec: 0,
            },
        };
        timerfd_settime(&self.alarm, TimerfdTimerFlags::ABSTIME, &alarm).expect("expiry alarm set");
        self.armed = next;
    }
}

impl Nexus {
    pub(super) fn spend(&mut self, reset: Reset) -> Output {
        match self.attempt(Operation::Redeeming(reset.clone())) {
            Outcome::Redeemed(spent) => {
                self.expiry.record(spent.clone(), None, Instant(now()));
                Output::Redeemed(spent)
            }
            other => {
                let reason = refused(other);
                self.expiry
                    .record(reset, Some(reason.clone()), Instant(now()));
                Output::Refused(reason)
            }
        }
    }

    pub(super) fn expire(&mut self) {
        if let Some(wake) = self.expiry.armed.take() {
            self.judge(wake);
        }
        self.expiry.schedule(&self.memory, now());
    }

    fn judge(&mut self, wake: Wake) {
        let time = now();
        if wake.at > time || self.expiry.next(&self.memory, time).as_ref() != Some(&wake) {
            return;
        }
        // The reading can move the deadline, replace the credit, or take
        // long enough for it to expire. Only a provider failure permits
        // consulting the held reading. Never infer waiting work here.
        let observed = self.observe(&Provider::Codex);
        if self.expiry.next(&self.memory, now()).as_ref() != Some(&wake) {
            return;
        }
        match observed {
            Ok(()) | Err(Refused::ProviderDown(_)) if self.memory.week_used() => {
                self.spend(wake.reset);
                return;
            }
            Ok(()) | Err(Refused::ProviderDown(_)) => {
                let floor = self.memory.configuration.redeem_used_at_least.0 .0;
                self.expiry.record(
                    wake.reset.clone(),
                    Some(Refused::RuleRefused(format!(
                        "Week usage has not reached {floor}%"
                    ))),
                    Instant(now()),
                );
            }
            Err(reason) => self
                .expiry
                .record(wake.reset.clone(), Some(reason), Instant(now())),
        }
        // Reconsider only on new evidence, never by rearming a past deadline.
        if let Some(expires) = wake.reset.expires.0 {
            self.expiry.judged.push((wake.reset.reset_id, expires));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use energy_nexus_core::{
        Configuration, History, RedeemExpiring, RedeemUsedAtLeast, Schedule, Targets,
    };
    use signal_energy_nexus::*;

    #[test]
    fn clock_moves_through_lead_change_expiry_and_bounded_retries() {
        let mut memory = Memory {
            latest_vector: vec![],
            history: History(vec![]),
            configuration: Configuration {
                threshold_vector: vec![],
                reminder_vector: vec![],
                redeem_expiring: RedeemExpiring(Minutes(60)),
                redeem_used_at_least: RedeemUsedAtLeast(Percent(1)),
                targets: Targets(vec![]),
                schedule: Schedule(vec![]),
                override_vector: vec![],
                baseline: Baseline(Percent(100)),
                time_zone_option: None,
            },
        };
        let alarm = timerfd_create(TimerfdClockId::Realtime, TimerfdFlags::CLOEXEC).unwrap();
        let place = tempfile::tempdir().unwrap();
        let path = place.path().join("log.signal");
        let mut plan = Expiry::load(
            Arc::new(alarm),
            Archive(path.to_str().unwrap().to_owned().leak()),
        )
        .unwrap();
        let mut clock = 100;
        assert_eq!(plan.next(&memory, clock), None);
        let credit = |name: &str, end: Option<i64>| Reset {
            reset_id: ResetId(name.into()),
            reset_status: ResetStatus::Available,
            expires: Expires(end.map(Instant)),
        };
        let listing = |end| Reading {
            provider: Provider::Codex,
            allowed: Allowed(Some(false)),
            window_vector: vec![],
            reset_vector_option: Some(vec![
                credit("later", Some(9000)),
                credit("never", None),
                credit("first", Some(end)),
            ]),
            at: At(Instant(100)),
        };
        memory.remember(listing(5000));
        let wake = plan.next(&memory, clock).unwrap();
        assert_eq!(wake.at, 1400);
        assert_eq!(wake.reset.reset_id.0, "first");
        memory.remember(listing(6000));
        assert_eq!(plan.next(&memory, clock).unwrap().at, 2400);
        memory.configuration.redeem_expiring = RedeemExpiring(Minutes(30));
        assert_eq!(plan.next(&memory, clock).unwrap().at, 4200);
        clock = 5980;
        assert!(plan.next(&memory, clock).unwrap().at < clock);
        let reset = credit("first", Some(6000));
        for attempt in 0..=plan.retries.len() {
            plan.journal.0.push(Redemption {
                instant: Instant(clock),
                reset: reset.clone(),
                refused_option: Some(Refused::ProviderDown(failed(Cause::Unreached(
                    "fake".into(),
                )))),
            });
            let next = plan.next(&memory, clock).unwrap();
            if attempt == plan.retries.len() {
                assert_eq!(next.reset.reset_id.0, "later");
            } else {
                assert!(clock < next.at && next.at < 6000);
                clock = next.at;
            }
        }
        assert_eq!(plan.next(&memory, 6000).unwrap().reset.reset_id.0, "later");
        assert_eq!(plan.next(&memory, 9000), None);
    }
}
