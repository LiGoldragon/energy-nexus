//! The Nexus in a place of its own, beside a translator the test plays.

use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Child, Command};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration as Wait, UNIX_EPOCH};

use energy_nexus_core::{
    Configuration, History, Memory, RedeemExpiring, RedeemUsedAtLeast, Schedule, Targets,
};
use energy_nexus_emission::{Consumption, Delivery, Emission, Outcome};
use nexus::Unobserved;
use signal_energy_nexus::*;
use translator_contract::{Archive, Resting, Speaking, MATRIX};

/// A second or two for what comes by itself.
const SOON: Wait = Wait::from_secs(5);

fn now() -> i64 {
    UNIX_EPOCH.elapsed().unwrap().as_secs() as i64
}
fn reading(used: i64, resets: i64) -> Reading {
    Reading {
        provider: Provider::Codex,
        allowed: Allowed(Some(true)),
        window_vector: vec![Window {
            name: Name::Week,
            used: Used(Percent(used)),
            resets: Resets(Some(Instant(resets))),
            duration: Duration(Minutes(10_080)),
        }],
        reset_vector_option: Some(vec![Reset {
            reset_id: ResetId("rc_1".into()),
            reset_status: ResetStatus::Available,
            expires: Expires(Some(Instant(now() + 7200))),
        }]),
        at: At(Instant(now())),
    }
}

struct Place {
    directory: tempfile::TempDir,
    archive: Archive,
    nexus: Child,
    /// What the translator says a provider gives, and what it was asked.
    gives: Arc<Mutex<Result<Reading, Failure>>>,
    emitted: Receiver<Emission>,
    consumption: Arc<Mutex<Result<Consumption, Failure>>>,
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = self.nexus.kill();
        let _ = self.nexus.wait();
    }
}
impl Place {
    fn new(gives: Result<Reading, Failure>) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let recipient = Recipient(signal_flow::Address {
            role: signal_flow::Role("Code".into()),
            domain: signal_flow::Domain("Energy".into()),
        });
        let memory = Memory {
            latest_vector: vec![],
            history: History(vec![]),
            configuration: Configuration {
                threshold_vector: vec![Threshold {
                    level: Level::Plenty,
                    left: Left(Percent(50)),
                }],
                reminder_vector: vec![Reminder {
                    provider: Provider::Codex,
                    level: Level::Low,
                    recipient,
                }],
                redeem_expiring: RedeemExpiring(Minutes(60)),
                redeem_used_at_least: RedeemUsedAtLeast(Percent(50)),
                targets: Targets(vec![]),
                schedule: Schedule(vec![]),
                override_vector: vec![],
                baseline: Baseline(Percent(100)),
                time_zone_option: None,
            },
        };
        let archive = directory.path().join(MATRIX.0);
        let archive = Archive(archive.to_str().unwrap().to_owned().leak());
        archive.write(&memory).unwrap();
        let listener = UnixListener::bind(directory.path().join("translator")).unwrap();
        let gives = Arc::new(Mutex::new(gives));
        let (told, emitted) = channel();
        let given = Arc::clone(&gives);
        let consumption = Arc::new(Mutex::new(Ok(Consumption::Reset)));
        let reply = Arc::clone(&consumption);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let emission: Emission = stream.hear().unwrap();
                let given = given.lock().unwrap().clone();
                let outcome: Result<Outcome, Unobserved> = Ok(match &emission {
                    Emission::CodexRateLimits => Outcome::CodexRateLimitsObserved(given),
                    Emission::ClaudeUsage => Outcome::ClaudeUsageObserved(given),
                    Emission::CodexConsumeReset(_) => {
                        Outcome::CodexResetConsumed(reply.lock().unwrap().clone())
                    }
                    Emission::Send(_) => Outcome::ReminderSent(Delivery::Sent),
                    Emission::Spent(_) => Outcome::FaultSent(Delivery::Sent),
                });
                stream.say(&outcome).unwrap();
                told.send(emission).unwrap();
            }
        });
        let nexus = Self::start(directory.path());
        Self {
            directory,
            archive,
            nexus,
            gives,
            emitted,
            consumption,
        }
    }
    fn start(directory: &std::path::Path) -> Child {
        Command::new(env!("CARGO_BIN_EXE_energy-nexus-daemon"))
            .current_dir(directory)
            .spawn()
            .unwrap()
    }
    fn stop(&mut self) {
        self.nexus.kill().unwrap();
        self.nexus.wait().unwrap();
        for socket in ["nexus", "nexus-meta"] {
            std::fs::remove_file(self.directory.path().join(socket)).unwrap();
        }
    }
    fn give(&self, given: Result<Reading, Failure>) {
        *self.gives.lock().unwrap() = given;
    }
    fn say(&self, input: Input) -> UnixStream {
        let socket = self.directory.path().join("nexus");
        let mut stream = loop {
            match UnixStream::connect(&socket) {
                Ok(stream) => break stream,
                Err(_) => thread::sleep(Wait::from_millis(10)),
            }
        };
        stream.say(&input).unwrap();
        stream
    }
    fn ask(&self, input: Input) -> Output {
        self.say(input).hear().unwrap()
    }
    fn next(&self) -> Result<Emission, RecvTimeoutError> {
        self.emitted.recv_timeout(SOON)
    }
}

#[test]
fn a_question_always_reads_and_a_change_is_told() {
    let place = Place::new(Ok(reading(10, now() + 600)));
    let mut subscriber = place.say(Input::Subscribe);
    assert_eq!(subscriber.hear::<Output>().unwrap(), Output::Subscribed);
    for used in [10, 11, 90] {
        place.give(Ok(reading(used, now() + 600)));
        let Output::Read(read) = place.ask(Input::Read(Provider::Codex)) else {
            panic!("a Read")
        };
        assert_eq!(read.reading.window_vector[0].used, Used(Percent(used)));
        assert_eq!((read.pace_vector.len(), read.failure_option), (1, None));
        assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    }
    // From none to Plenty, and from Plenty to Low, where a reminder is set.
    for level in [Level::Plenty, Level::Low] {
        let Output::Changed(changed) = subscriber.hear().unwrap() else {
            panic!("a Changed")
        };
        assert_eq!(changed.level, level);
    }
    let Ok(Emission::Send(sent)) = place.next() else {
        panic!("a Send")
    };
    assert_eq!((sent.provider, sent.level), (Provider::Codex, Level::Low));
}

#[test]
fn history_survives_restart_and_a_failed_read_does_not_add_to_it() {
    let failure = failed(Cause::Unreached("no way".into()));
    let mut place = Place::new(Err(failure.clone()));
    assert_eq!(
        place.ask(Input::Read(Provider::Codex)),
        Output::Refused(Refused::ProviderDown(failure.clone()))
    );
    let history = [reading(10, now() + 600), reading(11, now() + 600)];
    let latest = Reading {
        at: At(Instant(history[1].at.0 .0 + 1)),
        ..history[1].clone()
    };
    for reading in history.iter().chain([&latest]) {
        place.give(Ok(reading.clone()));
        let Output::Read(read) = place.ask(Input::Read(Provider::Codex)) else {
            panic!("a Read")
        };
        assert_eq!(&read.reading, reading);
        assert_eq!(read.failure_option, None);
    }
    assert_eq!(place.archive.read::<Memory>().unwrap().history.0, history);
    place.stop();
    place.give(Err(failure.clone()));
    place.nexus = Place::start(place.directory.path());
    let Output::Read(read) = place.ask(Input::Read(Provider::Codex)) else {
        panic!("a Read")
    };
    assert_eq!(read.reading, latest);
    assert_eq!(read.failure_option, Some(failure));
    assert_eq!(place.archive.read::<Memory>().unwrap().history.0, history);
}

#[test]
fn a_reset_is_read_with_nobody_asking_and_after_a_start() {
    let mut place = Place::new(Ok(reading(10, now() + 1)));
    place.ask(Input::Read(Provider::Codex));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    let resets = now() + 2;
    place.give(Ok(reading(10, resets)));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits), "at the reset");
    // Stopped before the next reset, and started after it.
    place.stop();
    while now() <= resets {
        thread::sleep(Wait::from_millis(100));
    }
    place.give(Ok(reading(10, now() + 600)));
    place.nexus = Place::start(place.directory.path());
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits), "at the start");
    assert!(place.emitted.recv_timeout(Wait::from_secs(2)).is_err());
}

#[test]
fn a_redeem_reads_first_and_spends_one_reset_under_one_key() {
    let place = Place::new(Ok(reading(10, now() + 600)));
    let redeem = || place.ask(Input::Redeem(Provider::Codex));
    assert!(matches!(redeem(), Output::Refused(Refused::RuleRefused(_))));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    let mut due = reading(60, now() + 600);
    due.reset_vector_option.as_mut().unwrap()[0].expires = Expires(Some(Instant(now() + 600)));
    place.give(Ok(due));
    let Output::Redeemed(reset) = redeem() else {
        panic!("a Redeemed")
    };
    assert_eq!(reset.reset_status, ResetStatus::Redeemed);
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    let Ok(Emission::Send(_)) = place.next() else {
        panic!("60 used is Low, and reminded")
    };
    let Ok(Emission::CodexConsumeReset(consume)) = place.next() else {
        panic!("a consume")
    };
    assert_eq!(consume.reset_id, ResetId("rc_1".into()));
    assert_eq!(consume.idempotency.0, "energy:rc_1");
}

fn due(used: i64) -> Reading {
    let mut held = reading(used, now() + 7200);
    held.reset_vector_option.as_mut().unwrap()[0].expires = Expires(Some(Instant(now() + 600)));
    held
}

impl Place {
    fn restart_with(&mut self, held: Reading) {
        self.ask(Input::Subscribe);
        self.stop();
        let mut memory: Memory = self.archive.read().unwrap();
        energy_nexus_core::Remembering::remember(&mut memory, held);
        self.archive.write(&memory).unwrap();
        self.nexus = Self::start(self.directory.path());
    }
}

#[test]
fn overdue_on_start_reads_first_and_retires_even_against_a_stale_listing() {
    let fresh = due(60);
    let mut held = fresh.clone();
    held.window_vector[0].used = Used(Percent(10));
    let mut place = Place::new(Ok(fresh.clone()));
    place.restart_with(held);
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert!(matches!(place.next(), Ok(Emission::Send(_))));
    assert!(matches!(place.next(), Ok(Emission::CodexConsumeReset(_))));
    let Output::Read(read) = place.ask(Input::Read(Provider::Codex)) else {
        panic!("read")
    };
    assert_eq!(
        read.redemption_option.unwrap().reset.reset_status,
        ResetStatus::Redeemed
    );
    // A question arriving during consumption joins that observation.
    assert!(matches!(
        place.emitted.recv_timeout(Wait::from_millis(120)),
        Ok(Emission::CodexRateLimits) | Err(RecvTimeoutError::Timeout)
    ));
    place.restart_with(fresh);
    assert!(place.emitted.recv_timeout(Wait::from_millis(300)).is_err());
}

#[test]
fn denial_is_not_waiting_work_and_the_floor_does_not_spin() {
    let mut fresh = due(10);
    fresh.allowed = Allowed(Some(false));
    let mut place = Place::new(Ok(fresh.clone()));
    let mut held = fresh.clone();
    held.window_vector[0].used = Used(Percent(80));
    place.restart_with(held);
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert!(place.emitted.recv_timeout(Wait::from_millis(300)).is_err());
    assert!(matches!(
        place.ask(Input::Redeem(Provider::Codex)),
        Output::Redeemed(_)
    ));
}

#[test]
fn provider_down_keeps_the_credit_and_reports_a_failed_attempt() {
    let failure = failed(Cause::Unreached("stand-in".into()));
    let mut place = Place::new(Err(failure.clone()));
    *place.consumption.lock().unwrap() = Err(failure.clone());
    place.restart_with(due(80));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert!(matches!(place.next(), Ok(Emission::CodexConsumeReset(_))));
    let Output::Read(read) = place.ask(Input::Read(Provider::Codex)) else {
        panic!("read")
    };
    assert_eq!(read.failure_option, Some(failure.clone()));
    assert!(
        matches!(read.redemption_option.unwrap().refused_option,Some(Refused::RetryAt(at)) if at.0 > now())
    );
    assert!(matches!(
        place.emitted.recv_timeout(Wait::from_millis(120)),
        Ok(Emission::CodexRateLimits) | Err(RecvTimeoutError::Timeout)
    ));
    assert!(place.emitted.recv_timeout(Wait::from_millis(300)).is_err());
}

#[test]
fn fresh_withdrawal_cancels_the_spend() {
    let mut fresh = due(60);
    fresh.reset_vector_option = Some(vec![]);
    let mut place = Place::new(Ok(fresh));
    place.restart_with(due(60));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert!(place.emitted.recv_timeout(Wait::from_millis(300)).is_err());
}

#[test]
fn provider_backoff_answers_with_the_held_reading_and_does_not_ask_early() {
    let held = reading(12, now() + 7200);
    let place = Place::new(Ok(held.clone()));
    place.ask(Input::Read(Provider::Codex));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    let mut reason = failed(Cause::Refused);
    reason.retry_after = RetryAfter(Some(Seconds(3600)));
    place.give(Err(reason));
    for _ in 0..2 {
        let Output::Read(data) = place.ask(Input::Read(Provider::Codex)) else {
            panic!("held Read")
        };
        assert_eq!(data.reading, held);
        assert!(data.failure_option.unwrap().retry_after.0.is_some());
    }
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert_eq!(
        place.emitted.recv_timeout(Wait::from_millis(150)),
        Err(RecvTimeoutError::Timeout)
    );
}

#[test]
fn a_spent_session_is_notified_once_even_at_the_same_level() {
    let mut held = reading(90, now() + 7200);
    let mut session = held.window_vector[0].clone();
    session.name = Name::Session;
    session.used = Used(Percent(99));
    held.window_vector.push(session);
    let place = Place::new(Ok(held.clone()));
    place.ask(Input::Read(Provider::Codex));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert!(matches!(place.next(), Ok(Emission::Send(_))));
    held.window_vector[1].used = Used(Percent(100));
    place.give(Ok(held));
    place.ask(Input::Read(Provider::Codex));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    let Ok(Emission::Spent(session)) = place.next() else {
        panic!("the spent session")
    };
    assert_eq!(session.provider, Provider::Codex);
    place.ask(Input::Read(Provider::Codex));
    assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
    assert_eq!(
        place.emitted.recv_timeout(Wait::from_millis(150)),
        Err(RecvTimeoutError::Timeout)
    );
}

#[test]
fn no_credit_and_future_retries_do_not_fire_early_on_reopening() {
    let accounts = [
        Ok(Consumption::NoCredit),
        Err(failed(Cause::Unreached("stand-in".into()))),
    ];
    for result in accounts {
        let credit = due(65);
        let mut place = Place::new(Ok(credit.clone()));
        *place.consumption.lock().unwrap() = result.clone();
        place.restart_with(credit.clone());
        assert_eq!(place.next(), Ok(Emission::CodexRateLimits));
        assert!(matches!(place.next(), Ok(Emission::CodexConsumeReset(_))));
        let Output::Read(observed) = place.ask(Input::Read(Provider::Codex)) else {
            panic!("Read")
        };
        let last = observed.redemption_option.unwrap();
        match result {
            Ok(Consumption::NoCredit) => assert_eq!(last.refused_option, Some(Refused::NoCredit)),
            Err(_) => assert!(matches!(last.refused_option, Some(Refused::RetryAt(_)))),
            _ => unreachable!(),
        }
        place.restart_with(credit);
        while let Ok(call) = place.emitted.recv_timeout(Wait::from_millis(200)) {
            assert_eq!(call, Emission::CodexRateLimits);
        }
    }
}
