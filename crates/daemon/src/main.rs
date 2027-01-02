//! The Energy Nexus, on its two sockets, in the place it is started in.
//!
//! A provider is read when somebody asks for it, before a redeem, and a
//! second after a window its held reading names has reset. Codex is also read at the
//! configured lead before a saved reset expires.

mod expiry;
mod observing;

use expiry::Expiry;
use observing::Questions;

use std::io;
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::UNIX_EPOCH;
use translator_contract::{Connection, CLASSIC_STOCK_LIMITS as LIMITS};

use energy_nexus_core::operation::{Operation, Outcome, Reminding_Data};
use energy_nexus_core::{
    Configuring, Levelling, Memory, OwnerZone, Pacing, Redemptions, Remembering, Reminding,
    Resetting, Validating,
};
use energy_nexus_emission::{
    CodexConsumeReset, Consumption, Delivery, Emission, Idempotency, Outcome as Emitted, Send,
};
use meta_signal_energy_nexus as meta;
use nexus::Unobserved;
use rustix::time::{
    timerfd_create, timerfd_settime, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags,
    Timespec,
};
use signal_energy_nexus::{
    failed, Cause, Changed_Data, Failure, Input, Instant, Output, Provider, Read_Data, Refused,
    Reset, ResetStatus,
};
use translator_contract::{
    Archive, Dialing, Resting, Serving, Speaking, MATRIX, NEXUS, NEXUS_META, TRANSLATOR,
};

fn now() -> i64 {
    UNIX_EPOCH
        .elapsed()
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
/// The translator gave no outcome of the call, and what it gave.
fn unanswered(given: impl std::fmt::Debug) -> Failure {
    failed(Cause::Unreached(format!("the translator: {given:?}")))
}

struct Nexus {
    memory: Memory,
    subscribers: Vec<Connection>,
    /// Goes off at the next window reset a held reading names.
    alarm: Arc<OwnedFd>,
    expiry: Expiry,
    questions: Arc<Questions>,
    withheld: Vec<(Provider, i64, Failure)>,
}

impl Nexus {
    fn emit(&self, emission: Emission) -> Result<Emitted, Failure> {
        TRANSLATOR
            .with_limits(LIMITS)
            .ask::<Result<Emitted, Unobserved>>(&emission)
            .and_then(|outcome| outcome)
            .map_err(unanswered)
    }
    /// The memory in use never runs ahead of the one at rest.
    fn hold(&mut self, memory: Memory) -> Result<(), String> {
        MATRIX
            .write(&memory)
            .map_err(|error| format!("memory not persisted: {error}"))?;
        self.memory = memory;
        Ok(())
    }
    fn attempt(&mut self, operation: Operation) -> Outcome {
        match operation {
            Operation::Reading(provider) => {
                let read = match self.emit(match provider {
                    Provider::Codex => Emission::CodexRateLimits,
                    Provider::Claude => Emission::ClaudeUsage,
                }) {
                    Ok(Emitted::CodexRateLimitsObserved(read))
                    | Ok(Emitted::ClaudeUsageObserved(read)) => read,
                    Ok(other) => Err(unanswered(other)),
                    Err(failure) => Err(failure),
                };
                read.map_or_else(
                    |failure| Outcome::Failed(Refused::ProviderDown(failure)),
                    Outcome::Read,
                )
            }
            Operation::Levelling(reading) => {
                let mut memory = self.memory.clone();
                let change = memory.remember(reading);
                match self.hold(memory) {
                    Ok(()) => Outcome::Levelled(change),
                    Err(words) => Outcome::Failed(Refused::RuleRefused(words)),
                }
            }
            Operation::Reminding(Reminding_Data { reminder, reading }) => {
                let level = reading.level(self.memory.configuration());
                match self.emit(Emission::Send(Send {
                    recipient: reminder.recipient,
                    provider: reading.provider,
                    level,
                })) {
                    Ok(Emitted::ReminderSent(Delivery::Sent)) => Outcome::Reminded,
                    other => Outcome::Untaken(format!("{other:?}")),
                }
            }
            Operation::Redeeming(reset) => {
                let consumed = self.emit(Emission::CodexConsumeReset(CodexConsumeReset {
                    reset_id: reset.reset_id.clone(),
                    idempotency: Idempotency(format!("energy:{}", reset.reset_id.0)),
                }));
                Outcome::Failed(match consumed {
                    Ok(Emitted::CodexResetConsumed(Ok(consumption))) => match consumption {
                        Consumption::Reset => {
                            return Outcome::Redeemed(Reset {
                                reset_status: ResetStatus::Redeemed,
                                ..reset
                            })
                        }
                        Consumption::NothingToReset => Refused::NothingToReset,
                        Consumption::NoCredit => Refused::NoCredit,
                        Consumption::AlreadyRedeemed => Refused::AlreadyRedeemed,
                    },
                    Ok(Emitted::CodexResetConsumed(Err(failure))) | Err(failure) => {
                        Refused::ProviderDown(failure)
                    }
                    Ok(other) => Refused::ProviderDown(unanswered(other)),
                })
            }
        }
    }
    /// Reads the provider: levels the reading, pushes a level change, and
    /// sends its reminders.
    fn observe(&mut self, provider: &Provider) -> Result<(), Refused> {
        let reading = self.fresh(provider)?;
        let previous = self
            .memory
            .latest(provider)
            .map(|latest| latest.reading.clone());
        let change = match self.attempt(Operation::Levelling(reading.clone())) {
            Outcome::Levelled(change) => change,
            other => return Err(refused(other)),
        };
        if provider == &Provider::Codex {
            let eligible = self.memory.week_used();
            self.expiry.judged.retain(|(id, expires)| {
                !eligible
                    && reading.reset_vector_option.iter().flatten().any(|reset| {
                        &reset.reset_id == id
                            && reset.expires.0 == Some(*expires)
                            && reset.reset_status == ResetStatus::Available
                    })
            });
        }
        self.set_alarm();
        self.fault(&reading, previous.as_ref());
        let level = change.latest.level;
        if change.old.0.as_ref() == Some(&level) {
            return Ok(());
        }
        let changed = Output::Changed(Changed_Data {
            provider: provider.clone(),
            level: level.clone(),
            reading: reading.clone(),
        });
        self.subscribers
            .retain_mut(|stream| stream.say(&changed).is_ok());
        for reminder in self.memory.reminders_for(provider, &level) {
            let reading = reading.clone();
            let operation = Operation::Reminding(Reminding_Data { reminder, reading });
            eprintln!("{level:?}: {:?}", self.attempt(operation));
        }
        Ok(())
    }
    /// What is read now; where the provider gives nothing, the reading held
    /// from before, its own instant its age, and why.
    fn read(&mut self, provider: Provider) -> Output {
        let observed = self.observe(&provider);
        self.answer(&provider, observed)
    }
    fn answer(&self, provider: &Provider, observed: Result<(), Refused>) -> Output {
        let failure_option = match observed {
            Ok(()) => None,
            Err(Refused::ProviderDown(failure)) => Some(failure),
            Err(refused) => return Output::Refused(refused),
        };
        let configuration = self.memory.configuration();
        match (self.memory.latest(provider), failure_option) {
            (Some(latest), failure_option) => Output::Read(Read_Data {
                reading: latest.reading.clone(),
                pace_vector: latest
                    .reading
                    .pace(configuration, &configuration.owner_zone()),
                failure_option,
                redemption_option: self
                    .expiry
                    .journal
                    .0
                    .last()
                    .filter(|_| provider == &Provider::Codex)
                    .cloned(),
            }),
            (None, failure) => Output::Refused(Refused::ProviderDown(
                failure.expect("a reading that did not fail is held"),
            )),
        }
    }
    /// Spends a reset by the rule, on what the provider says now.
    fn redeem(&mut self, provider: Provider) -> Output {
        let observed = self.observe(&provider);
        self.questions
            .answer(&provider, self.answer(&provider, observed.clone()));
        if let Err(refused) = observed {
            return Output::Refused(refused);
        }
        match self
            .memory
            .requested(&provider, now(), &self.expiry.journal)
        {
            Ok(reset) => self.spend(reset),
            Err(reason) => Output::Refused(reason),
        }
    }
    fn configure(&mut self, set: meta::Set) -> meta::Output {
        let mut memory = self.memory.clone();
        let configured = memory.configure(set, Instant(now())).and_then(|set| {
            self.hold(memory)
                .map(|()| {
                    if matches!(
                        set,
                        meta::Set::RedeemExpiring(_) | meta::Set::RedeemUsedAtLeast(_)
                    ) {
                        self.expiry.judged.clear();
                        self.expiry.schedule(&self.memory, now());
                    }
                    set
                })
                .map_err(meta::ConfigureRefused)
        });
        configured.map_or_else(meta::Output::ConfigureRefused, meta::Output::Configured)
    }
    /// Every provider whose held reading names a window that has reset.
    fn read_reset(&mut self) {
        for latest in self.memory.latest_vector.clone() {
            if latest.reading.has_reset(now()) {
                let answer = self.read(latest.provider.clone());
                self.questions.answer(&latest.provider, answer);
            }
        }
        self.set_alarm();
    }
    /// A provider's window reads as reset a second after its instant.
    fn set_alarm(&self) {
        let held = self.memory.latest_vector.iter();
        let next = held.filter_map(|latest| latest.reading.next_reset(now()));
        let zero = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let alarm = Itimerspec {
            it_interval: zero,
            it_value: Timespec {
                tv_sec: next.map(|reset| reset.0 + 1).min().unwrap_or(0),
                tv_nsec: 0,
            },
        };
        timerfd_settime(&self.alarm, TimerfdTimerFlags::ABSTIME, &alarm).expect("the alarm is set");
    }
}

/// An attempt that did not come to what it was for.
fn refused(outcome: Outcome) -> Refused {
    match outcome {
        Outcome::Failed(refused) => refused,
        other => Refused::RuleRefused(format!("{other:?}")),
    }
}

fn hold(nexus: &Mutex<Nexus>) -> MutexGuard<'_, Nexus> {
    nexus.lock().expect("a thread panicked on the Nexus")
}

fn main() -> io::Result<()> {
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open("matrix.lock")?;
    lock.try_lock().map_err(io::Error::other)?;
    let memory: Memory = MATRIX.read()?;
    memory
        .configuration()
        .validate()
        .map_err(io::Error::other)?;
    let alarm = timerfd_create(TimerfdClockId::Realtime, TimerfdFlags::CLOEXEC)?;
    let alarm = Arc::new(alarm);
    let credit = Arc::new(timerfd_create(
        TimerfdClockId::Realtime,
        TimerfdFlags::CLOEXEC,
    )?);
    let mut expiry = Expiry::open(Arc::clone(&credit))?;
    expiry.schedule(&memory, now());
    let questions = Arc::new(Questions::default());
    let nexus = Arc::new(Mutex::new(Nexus {
        questions: Arc::clone(&questions),
        withheld: Vec::new(),
        expiry,
        memory,
        subscribers: Vec::new(),
        alarm: Arc::clone(&alarm),
    }));
    let automatic = Arc::clone(&nexus);
    thread::spawn(move || loop {
        rustix::io::read(&*credit, &mut [0u8; 8]).expect("the expiry alarm is read");
        hold(&automatic).expire();
    });
    let set = Arc::clone(&nexus);
    NEXUS_META.with_limits(LIMITS).serve(move |mut stream| {
        let meta::Input::Configure(value) = stream.hear()?;
        let output = hold(&set).configure(value);
        stream.say(&output)
    })?;
    let asked = Arc::clone(&nexus);
    let serving = NEXUS.with_limits(LIMITS).serve(move |mut stream| {
        let input = stream.hear()?;
        if let Input::Read(provider) = input {
            return stream.say(&questions.ask(&asked, provider)?);
        }
        let mut nexus = hold(&asked);
        let output = match input {
            Input::Read(_) => unreachable!(),
            Input::Redeem(provider) => nexus.redeem(provider),
            // Told under the hold: no change falls between.
            Input::Subscribe => {
                stream.say(&Output::Subscribed)?;
                nexus.subscribers.push(stream);
                return Ok(());
            }
        };
        let Nexus { expiry, memory, .. } = &mut *nexus;
        expiry.schedule(memory, now());
        drop(nexus);
        stream.say(&output)
    })?;
    thread::spawn(move || loop {
        {
            let mut nexus = hold(&nexus);
            nexus.read_reset();
            let Nexus { expiry, memory, .. } = &mut *nexus;
            expiry.schedule(memory, now());
        }
        rustix::io::read(&*alarm, &mut [0u8; 8]).expect("the alarm is read");
    });
    energy_nexus_core::ready()?;
    serving.join().map_err(|_| io::Error::other("nexus"))
}
