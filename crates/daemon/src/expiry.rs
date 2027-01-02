//! Absolute saved-credit alarm. This has no Flow subscription or polling loop.
//! Under the Nexus mutex, a wake must still name the same credit before and
//! after the observation. A question, an explicit redeem and a wake serialize.
use super::*;
use energy_nexus_wire::{Decision, Redemption, Redemptions};
use nix::sys::time::TimeSpec;
use nix::sys::timerfd::{ClockId, Expiration, TimerFd, TimerFlags, TimerSetTimeFlags};
use signal_energy_nexus::{Name, Reading, ResetStatus};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Wake {
    reset: Reset,
    at: i64,
}

pub(super) struct Expiry {
    timer: Arc<TimerFd>,
    armed: Option<Wake>,
    history: Redemptions,
    retries: Vec<i64>,
    pub(super) judged: Vec<Reset>,
}

impl Expiry {
    pub(super) fn open(place: &Place) -> std::io::Result<Self> {
        let history = place.redemption_history().map_err(std::io::Error::other)?;
        let retries = include_str!("../retries.seconds")
            .split_whitespace()
            .map(|number| number.parse().map_err(std::io::Error::other))
            .collect::<std::io::Result<_>>()?;
        let timer = TimerFd::new(ClockId::CLOCK_REALTIME, TimerFlags::TFD_CLOEXEC)?;
        Ok(Self {
            timer: Arc::new(timer),
            armed: None,
            history,
            retries,
            judged: vec![],
        })
    }

    pub(super) fn start(nexus: Arc<Mutex<Nexus>>) {
        let timer = {
            let mut held = nexus.lock().unwrap();
            held.rearm();
            Arc::clone(&held.expiry.timer)
        };
        std::thread::spawn(move || {
            while timer.wait().is_ok() {
                let Ok(mut held) = nexus.lock() else { break };
                held.expiry_tick();
            }
        });
    }

    fn terminal(&self, reset: &Reset) -> Option<&Decision> {
        self.history
            .0
            .iter()
            .rev()
            .find(|entry| {
                entry.id == reset.reset_id.0
                    && matches!(
                        entry.decision,
                        Decision::Redeemed | Decision::AlreadyRedeemed | Decision::NoCredit
                    )
            })
            .map(|entry| &entry.decision)
    }

    pub(super) fn retired(&self, reset: &Reset) -> bool {
        self.terminal(reset).is_some()
    }

    /// Keep the old Read contract. A lagging provider cannot resurrect a
    /// spent credit. Only the returned copy changes, never provider history.
    pub(super) fn report(&self, mut reading: Reading) -> Reading {
        if reading.provider == Provider::Codex {
            reading.reset_vector.retain_mut(|reset| {
                match self.terminal(reset) {
                    Some(Decision::NoCredit) => return false,
                    Some(Decision::Redeemed | Decision::AlreadyRedeemed) => {
                        reset.reset_status = ResetStatus::Redeemed
                    }
                    _ => (),
                }
                true
            });
        }
        reading
    }

    fn failures<'a>(&'a self, reset: &'a Reset) -> impl DoubleEndedIterator<Item = &'a Decision> {
        self.history
            .0
            .iter()
            .filter(move |entry| {
                entry.id == reset.reset_id.0
                    && entry.expires == reset.expires.0 .0
                    && matches!(entry.decision, Decision::RetryAt(_) | Decision::Failed)
            })
            .map(|entry| &entry.decision)
    }

    fn retry(&self, reset: &Reset, now: i64) -> Decision {
        let Some(wait) = self.retries.get(self.failures(reset).count()) else {
            return Decision::Failed;
        };
        let expires = reset.expires.0 .0;
        let delay = (*wait).min(expires.saturating_sub(now) / 2).max(1);
        let at = now.saturating_add(delay);
        if at < expires {
            Decision::RetryAt(at)
        } else {
            Decision::Failed
        }
    }

    fn next(&self, memory: &Memory, now: i64) -> Option<Wake> {
        let lead = memory.configuration.redeem_expiring.0 .0.saturating_mul(60);
        memory
            .latest(&Provider::Codex)?
            .reading
            .reset_vector
            .iter()
            .filter(|reset| {
                reset.reset_status == ResetStatus::Available
                    && reset.expires.0 .0 > now
                    && !self.retired(reset)
                    && !self.judged.contains(reset)
            })
            .filter_map(|reset| {
                let mut at = reset.expires.0 .0.saturating_sub(lead);
                match self.failures(reset).next_back() {
                    Some(Decision::Failed) => return None,
                    Some(Decision::RetryAt(retry)) => at = at.max(*retry),
                    _ => (),
                }
                Some(Wake {
                    reset: reset.clone(),
                    at,
                })
            })
            .min_by_key(|wake| wake.reset.expires.0 .0)
    }
}

impl Nexus {
    pub(super) fn rearm(&mut self) {
        let next = self.expiry.next(&self.memory, (self.now)());
        if self.expiry.armed == next {
            return;
        }
        let set = match &next {
            Some(wake) => self.expiry.timer.set(
                Expiration::OneShot(TimeSpec::new(wake.at.max(1), 0)),
                TimerSetTimeFlags::TFD_TIMER_ABSTIME,
            ),
            None => self.expiry.timer.unset(),
        };
        match set {
            Ok(()) => self.expiry.armed = next,
            Err(error) => JOURNAL.write(format_args!("cannot set expiry alarm: {error}")),
        }
    }

    fn record(&mut self, reset: &Reset, decision: Decision) {
        let at = (self.now)();
        self.expiry.history.0.push(Redemption {
            id: reset.reset_id.0.clone(),
            expires: reset.expires.0 .0,
            at,
            decision,
        });
        if let Err(error) = self.expiry.history.save(&self.place.redemptions()) {
            JOURNAL.write(error);
        }
        self.rearm();
    }

    pub(super) fn consume(&mut self, reset: Reset) -> OperationOutcome {
        let provider = Provider::Codex;
        let Some(codex_program) = self
            .memory
            .configuration
            .programs
            .codex_program_option
            .clone()
        else {
            report_missing_setting(&provider);
            self.record(&reset, self.expiry.retry(&reset, (self.now)()));
            return OperationOutcome::Failed(Refused::ProviderDown(provider));
        };
        let idempotency = Idempotency(format!("energy:{}", reset.reset_id.0));
        let result = self.emit(Emission::CodexConsumeReset(CodexConsumeReset {
            codex_program,
            reset_id: reset.reset_id.clone(),
            idempotency,
        }));
        let decision = match result {
            Ok(ExternalOutcome::CodexResetConsumed(Consumption::Reset(_))) => Decision::Redeemed,
            Ok(ExternalOutcome::CodexResetConsumed(Consumption::AlreadyRedeemed)) => {
                Decision::AlreadyRedeemed
            }
            Ok(ExternalOutcome::CodexResetConsumed(Consumption::NoCredit)) => Decision::NoCredit,
            _ => self.expiry.retry(&reset, (self.now)()),
        };
        self.record(&reset, decision.clone());
        match decision {
            Decision::Redeemed | Decision::AlreadyRedeemed => OperationOutcome::Redeemed(Reset {
                reset_status: ResetStatus::Redeemed,
                ..reset
            }),
            Decision::NoCredit => OperationOutcome::Failed(Refused::NoReset),
            _ => OperationOutcome::Failed(Refused::ProviderDown(provider)),
        }
    }

    pub(super) fn expiry_tick(&mut self) {
        if let Some(wake) = self.expiry.armed.take() {
            self.judge(wake);
        }
        self.rearm();
    }

    fn judge(&mut self, wake: Wake) {
        let now = (self.now)();
        if wake.at > now || self.expiry.next(&self.memory, now).as_ref() != Some(&wake) {
            return;
        }
        // Read follows the provider's retry-after. On ProviderDown alone it
        // recalls the held reading. A persistence refusal is not a reading.
        let response = self.read(Provider::Codex);
        if self.expiry.next(&self.memory, (self.now)()).as_ref() != Some(&wake) {
            return;
        }
        let Output::Read(read) = response else {
            self.expiry.judged.push(wake.reset.clone());
            self.record(&wake.reset, Decision::ObservationFailed);
            return;
        };
        if read.reading.window_vector.iter().any(|window| {
            window.name == Name::Week
                && window.used.0 .0 >= self.memory.configuration.redeem_used_at_least.0 .0
        }) {
            self.consume(wake.reset);
        } else {
            self.expiry.judged.push(wake.reset.clone());
            self.record(&wake.reset, Decision::BelowMinimum);
        }
    }
}
