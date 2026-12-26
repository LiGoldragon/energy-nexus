mod schedule;
mod state_lock;

use energy_nexus_core::operation::{Operation, Outcome, Reminding_Data};
use energy_nexus_core::{
    Configuring, Levelling, Memory, OwnerZone, Pacing, Redeeming, Remembering, Reminding,
};
use energy_nexus_emission::{
    failed, ClaudeUsage, CodexConsumeReset, CodexRateLimits, Consumption, Delivery, Emission,
    Idempotency, Input as EmissionInput, Observation, Outcome as ExternalOutcome,
    Output as EmissionOutput, Send,
};
use energy_nexus_wire::{
    Admission, AnnouncesReadiness, Declared, Framing, Journal, MemoryPathing, MemoryRefusal,
    Persisted, Place, PlacesSocket, Readiness, ServesEach, SocketPathing,
};
use meta_signal_energy_nexus::ConfigureRefused;
use schedule::{Clock, Event, Reads, Schedule, WallClock};
use signal::{ByteViewable, Restorable, Signal, Signalizable};
use signal_energy_nexus::{
    Answerable, Call, Cause, Changed_Data, Failure, Instant, Output, Provider, Read_Data, Refused,
    Reset, ResetStatus, TurnEndSubscription,
};
use state_lock::StateLock;
use std::collections::HashMap;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::mpsc::UnboundedSender;

const JOURNAL: Journal = Journal::new(include_str!("journal-prefix.datom"));

struct Nexus {
    memory: Memory,
    subscribers: Vec<Arc<UnixStream>>,
    place: Place,
    /// Each provider that said to wait: the instant it may be read again, its
    /// `retry-after` from when it came, and the failure that said so.
    withheld: HashMap<Provider, (Instant, Failure)>,
    /// Unix seconds now: the wall clock, and in a test one it sets.
    now: fn() -> i64,
    /// Whether Flow's turn ends reach the Nexus, as the translator last
    /// told it; every read answers with it.
    turn_ends: TurnEndSubscription,
}
fn wall_now() -> i64 {
    WallClock::default().unix_now()
}
fn lock(nexus: &Mutex<Nexus>) -> MutexGuard<'_, Nexus> {
    nexus.lock().expect("a thread panicked on the Nexus")
}
/// The translator gave no outcome of the call, and what it gave.
fn unanswered(given: impl std::fmt::Debug) -> Failure {
    failed(Cause::Unreached(format!("the translator: {given:?}")))
}
impl Nexus {
    fn turn_ends(&mut self, mut told: TurnEndSubscription) {
        use TurnEndSubscription::Mismatched;
        // A refusal after a refusal keeps the first one's instant: no turn
        // end has come since.
        if let (Mismatched(first), Mismatched(again)) = (&self.turn_ends, &mut told) {
            again.since = first.since;
        }
        JOURNAL.write(format_args!("Flow's turn ends: {told:?}"));
        self.turn_ends = told;
    }
    /// One external call, through the translator.
    fn emit(&self, emission: Emission) -> Result<ExternalOutcome, Failure> {
        let call = EmissionInput::Emit(emission)
            .signalize()
            .map_err(unanswered)?;
        let answer = UnixStream::connect(self.place.emission()).and_then(|mut stream| {
            stream.write_frame(call.bytes())?;
            stream.read_frame()
        });
        match Signal::<EmissionOutput>::from(answer.map_err(unanswered)?).restore() {
            Ok(EmissionOutput::Emitted(outcome)) => Ok(outcome),
            other => Err(unanswered(other)),
        }
    }
    /// Saves the candidate memory and only then makes it the memory in use:
    /// the memory in use never runs ahead of the file, and a failed save
    /// leaves both as they were.
    fn commit(&mut self, candidate: Memory) -> Result<(), MemoryRefusal> {
        candidate.save(&self.place.memory())?;
        self.memory = candidate;
        Ok(())
    }
    fn attempt(&mut self, operation: Operation) -> Outcome {
        match operation {
            Operation::Reading(provider) => {
                let programs = &self.memory.configuration().programs;
                let emission = match provider {
                    Provider::Codex => programs.codex_program_option.clone().map(|codex_program| {
                        Emission::CodexRateLimits(CodexRateLimits { codex_program })
                    }),
                    Provider::Claude => {
                        programs
                            .claude_credentials_option
                            .clone()
                            .map(|claude_credentials| {
                                Emission::ClaudeUsage(ClaudeUsage { claude_credentials })
                            })
                    }
                };
                use ExternalOutcome::{ClaudeUsageObserved, CodexRateLimitsObserved};
                use Observation::{Down, Observed};
                let observed = emission
                    .ok_or_else(|| failed(Cause::Unset))
                    .and_then(|emission| self.emit(emission));
                Outcome::Failed(Refused::ProviderDown(match observed {
                    Ok(CodexRateLimitsObserved(Observed(reading)))
                    | Ok(ClaudeUsageObserved(Observed(reading))) => return Outcome::Read(reading),
                    Ok(CodexRateLimitsObserved(Down(failure)))
                    | Ok(ClaudeUsageObserved(Down(failure)))
                    | Err(failure) => failure,
                    Ok(other) => unanswered(other),
                }))
            }
            Operation::Levelling(reading) => {
                let mut candidate = self.memory.clone();
                let change = candidate.remember(reading);
                match self.commit(candidate) {
                    Ok(()) => Outcome::Levelled(change),
                    Err(refusal) => Outcome::Failed(Refused::RuleRefused(format!(
                        "memory not persisted: {refusal}"
                    ))),
                }
            }
            Operation::Reminding(Reminding_Data { reminder, reading }) => {
                let level = reading.level(self.memory.configuration());
                match self.emit(Emission::Send(Send {
                    recipient: reminder.recipient,
                    provider: reading.provider,
                    level,
                })) {
                    Ok(ExternalOutcome::ReminderSent(Delivery::Sent)) => Outcome::Reminded,
                    other => Outcome::Failed(Refused::RuleRefused(format!(
                        "reminder not delivered: {other:?}"
                    ))),
                }
            }
            Operation::Redeeming(provider) => {
                let now = (self.now)();
                let reset = match self.memory.redeemable(&provider, now) {
                    Ok(reset) => reset,
                    Err(refused) => return Outcome::Failed(refused),
                };
                let programs = &self.memory.configuration().programs;
                let consumed = programs
                    .codex_program_option
                    .clone()
                    .ok_or_else(|| failed(Cause::Unset))
                    .and_then(|codex_program| {
                        self.emit(Emission::CodexConsumeReset(CodexConsumeReset {
                            codex_program,
                            reset_id: reset.reset_id.clone(),
                            idempotency: Idempotency(format!("energy:{}:{now}", reset.reset_id.0)),
                        }))
                    });
                Outcome::Failed(match consumed {
                    Ok(ExternalOutcome::CodexResetConsumed(consumption)) => match consumption {
                        Consumption::Reset => {
                            return Outcome::Redeemed(Reset {
                                reset_status: ResetStatus::Redeemed,
                                ..reset
                            })
                        }
                        Consumption::NothingToReset => Refused::NothingToReset,
                        Consumption::NoCredit => Refused::NoCredit,
                        Consumption::AlreadyRedeemed => Refused::AlreadyRedeemed,
                        Consumption::Down(failure) => Refused::ProviderDown(failure),
                    },
                    Ok(other) => Refused::ProviderDown(unanswered(other)),
                    Err(failure) => Refused::ProviderDown(failure),
                })
            }
        }
    }
    /// The reading held, its own instant its age, with its pace, and why the
    /// provider was not read anew when it was to be; the failure alone when no
    /// reading is held.
    fn recall(&self, provider: &Provider, failure: Option<Failure>) -> Output {
        match (self.memory.latest(provider), failure) {
            (Some(latest), failure_option) => {
                let configuration = self.memory.configuration();
                Output::Read(Read_Data {
                    pace_vector: latest
                        .reading
                        .pace(configuration, &configuration.owner_zone()),
                    reading: latest.reading.clone(),
                    turn_end_subscription: self.turn_ends.clone(),
                    failure_option,
                })
            }
            (None, Some(failure)) => Output::Refused(Refused::ProviderDown(failure)),
            (None, None) => Output::Refused(Refused::RuleRefused("no reading is held".into())),
        }
    }
    /// Reads the provider now, unless it said to wait: levels the reading,
    /// pushes a level change and sends its reminders. Only the schedule asks
    /// for it.
    fn read(&mut self, provider: Provider) -> Output {
        let now = (self.now)();
        if let Some((until, failure)) = self.withheld.get(&provider) {
            if until.0 > now {
                return self.recall(&provider, Some(failure.clone()));
            }
        }
        let reading = match self.attempt(Operation::Reading(provider.clone())) {
            Outcome::Read(reading) => reading,
            Outcome::Failed(Refused::ProviderDown(failure)) => {
                if let Some(seconds) = &failure.retry_after.0 {
                    let until = Instant(now.saturating_add(seconds.0));
                    self.withheld
                        .insert(provider.clone(), (until, failure.clone()));
                }
                return self.recall(&provider, Some(failure));
            }
            other => return refused(other),
        };
        let change = match self.attempt(Operation::Levelling(reading.clone())) {
            Outcome::Levelled(change) => change,
            other => return refused(other),
        };
        if change.old.0.as_ref() != Some(&change.latest.level) {
            self.push(&Output::Changed(Changed_Data {
                provider: provider.clone(),
                level: change.latest.level.clone(),
                reading: reading.clone(),
            }));
            for reminder in self.memory.reminders_for(&provider, &change.latest.level) {
                let reading = reading.clone();
                let sent = self.attempt(Operation::Reminding(Reminding_Data { reminder, reading }));
                if let Outcome::Failed(refused) = sent {
                    JOURNAL.write(format_args!("{refused:?}"));
                }
            }
        }
        self.recall(&provider, None)
    }
    fn push(&mut self, output: &Output) {
        let Ok(signal) = output.signalize() else {
            return;
        };
        self.subscribers
            .retain(|stream| (&mut &**stream).write_frame(signal.bytes()).is_ok());
    }
}
/// An attempt that did not come to what it was for, answered.
fn refused(outcome: Outcome) -> Output {
    Output::Refused(match outcome {
        Outcome::Failed(refused) => refused,
        other => Refused::RuleRefused(format!("{other:?}")),
    })
}
/// The schedule's reads and answers, made on the Nexus off the schedule's
/// thread: a provider call blocks.
#[derive(Clone)]
struct Daemon(Arc<Mutex<Nexus>>);
impl Reads for Daemon {
    async fn read(&self, provider: Provider) -> Output {
        let nexus = Arc::clone(&self.0);
        let read = tokio::task::spawn_blocking(move || lock(&nexus).read(provider));
        read.await.expect("the read ran")
    }
    async fn recall(&self, provider: Provider) -> Output {
        let nexus = Arc::clone(&self.0);
        let recalled = tokio::task::spawn_blocking(move || lock(&nexus).recall(&provider, None));
        recalled.await.expect("the reading was recalled")
    }
}
/// Holds Flow's turn ends open through the translator, `TurnEnds`, and
/// hands each to the schedule. Flow going does not end it: the translator
/// says `Down`, waits for Flow's socket and subscribes again, and the new
/// opening comes on this same connection. It ends when the translator goes or
/// closes it.
fn subscribe(place: &Place, events: &UnboundedSender<Event>, nexus: &Mutex<Nexus>) {
    let subscribed = || -> Result<(), String> {
        let call = EmissionInput::TurnEnds.signalize();
        let call = call.map_err(|error| format!("{error:?}"))?;
        let words = |error: std::io::Error| error.to_string();
        let mut stream = UnixStream::connect(place.emission()).map_err(words)?;
        stream.write_frame(call.bytes()).map_err(words)?;
        loop {
            let told = Signal::<EmissionOutput>::from(stream.read_frame().map_err(words)?);
            match told.restore().map_err(|error| format!("{error:?}"))? {
                EmissionOutput::TurnEndsObserved(ends) => {
                    lock(nexus).turn_ends(TurnEndSubscription::Held);
                    let _ = events.send(Event::TurnEndsObserved(ends));
                }
                EmissionOutput::TurnEnded(end) => {
                    let _ = events.send(Event::TurnEnded(end));
                }
                EmissionOutput::Down => lock(nexus).turn_ends(TurnEndSubscription::Absent),
                EmissionOutput::TurnEndsRefused(mismatch) => {
                    lock(nexus).turn_ends(TurnEndSubscription::Mismatched(mismatch))
                }
                EmissionOutput::Emitted(outcome) => return Err(format!("{outcome:?}")),
            }
        }
    };
    if let Err(words) = subscribed() {
        JOURNAL.write(format_args!("the translator holds no turn ends: {words}"));
        lock(nexus).turn_ends(TurnEndSubscription::Absent);
    }
}
fn serve(place: Place) -> std::io::Result<()> {
    place.confirm()?;
    let _state_lock = StateLock::take(&place.memory_lock())?;
    // Memory first: a refused memory means no socket is placed.
    let memory = match Memory::admit(&place.memory())
        .map_err(|refusal| std::io::Error::other(refusal.to_string()))?
    {
        Admission::Absent => Memory::default(),
        Admission::Admitted(memory) => memory,
        Admission::Upgraded(memory) => {
            JOURNAL.write(format_args!(
                "{} is of the format before this one; the next change writes it in this one",
                place.memory().display()
            ));
            memory
        }
    };
    let public = place.public().place_socket()?;
    let meta = place.meta().place_socket()?;
    let latest = memory.latest_vector.iter();
    let latest = latest.map(|latest| latest.reading.clone()).collect();
    let nexus = Arc::new(Mutex::new(Nexus {
        memory,
        subscribers: Vec::new(),
        place: place.clone(),
        withheld: HashMap::new(),
        now: wall_now,
        turn_ends: TurnEndSubscription::Absent,
    }));
    // The schedule: every read Energy makes is its, on an event.
    let schedule = Schedule::new(Daemon(Arc::clone(&nexus)), WallClock::default(), latest);
    let events = schedule.sender();
    let runtime = tokio::runtime::Builder::new_current_thread().build()?;
    std::thread::spawn(move || runtime.block_on(schedule.run()));
    // Both sockets listen and Memory is loaded.
    if let Err(error) = Readiness::announce_ready() {
        JOURNAL.write(format_args!("readiness not announced: {error}"));
    }
    // The translator's unit is ordered before this one: its readiness came
    // first, so the subscription finds it, and its opening, the last turn end
    // on each provider, is the first reading's event.
    let (told, held) = (events.clone(), Arc::clone(&nexus));
    std::thread::spawn(move || subscribe(&place, &told, &held));
    let held = Arc::clone(&nexus);
    std::thread::spawn(move || meta.serve_each(JOURNAL, move |stream| serve_meta(stream, &held)));
    public.serve_each(JOURNAL, move |stream| serve_public(stream, &nexus, &events))
}
/// One public call, answered through the contract's generated dispatch: a
/// question is the schedule's, a redeem the Nexus's.
struct Public<'a> {
    nexus: &'a Mutex<Nexus>,
    events: &'a UnboundedSender<Event>,
}
impl signal_energy_nexus::Answering for Public<'_> {
    fn read(&self, provider: &Provider) -> Result<Read_Data, Output> {
        match schedule::ask(self.events, provider.clone()) {
            Output::Read(read) => Ok(read),
            other => Err(other),
        }
    }
    /// The subscriber is kept once its answer is written.
    fn subscribe(&self) -> Result<(), Output> {
        Ok(())
    }
    /// The reading held is of before the redeem, whatever came of it: the
    /// schedule is told, and the next question reads.
    fn redeem(&self, provider: &Provider) -> Result<Reset, Output> {
        let outcome = lock(self.nexus).attempt(Operation::Redeeming(provider.clone()));
        let _ = self.events.send(Event::Redeemed(provider.clone()));
        match outcome {
            Outcome::Redeemed(reset) => Ok(reset),
            other => Err(refused(other)),
        }
    }
}
fn serve_public(mut stream: UnixStream, nexus: &Mutex<Nexus>, events: &UnboundedSender<Event>) {
    let Ok(bytes) = stream.read_frame() else {
        return;
    };
    let Ok(call) = Signal::<Call>::from(bytes).restore() else {
        return;
    };
    let response = call.input.answer(&Public { nexus, events });
    let Ok(signal) = response.signalize() else {
        return;
    };
    if stream.write_frame(signal.bytes()).is_err() || response != Output::Subscribed {
        return;
    }
    let subscriber = Arc::new(stream);
    lock(nexus).subscribers.push(Arc::clone(&subscriber));
    // It says nothing more: this returns when it goes.
    let _ = (&*subscriber).read(&mut [0]);
    let mut nexus = lock(nexus);
    let subscribers = &mut nexus.subscribers;
    subscribers.retain(|known| !Arc::ptr_eq(known, &subscriber));
}
fn serve_meta(mut stream: UnixStream, nexus: &Mutex<Nexus>) {
    use meta_signal_energy_nexus::{Call, Input, Output};
    let Ok(bytes) = stream.read_frame() else {
        return;
    };
    let Ok(call) = Signal::<Call>::from(bytes).restore() else {
        return;
    };
    let Input::Configure(set) = call.input;
    let response = {
        let mut nexus = lock(nexus);
        let mut candidate = nexus.memory.clone();
        let configured =
            candidate
                .configure(set, Instant((nexus.now)()))
                .and_then(|set| match nexus.commit(candidate) {
                    Ok(()) => Ok(set),
                    Err(refusal) => Err(ConfigureRefused::RuleRefused(format!(
                        "memory not persisted: {refusal}"
                    ))),
                });
        configured.map_or_else(Output::ConfigureRefused, Output::Configured)
    };
    if let Ok(signal) = response.signalize() {
        let _ = stream.write_frame(signal.bytes());
    }
}
fn main() {
    let mut arguments = std::env::args().skip(1);
    let name = arguments
        .next()
        .expect("usage: energy-daemon NAME RUNTIME STATE");
    let runtime = arguments.next().expect("runtime").into();
    let state = arguments.next().expect("state").into();
    serve(Place {
        name: energy_nexus_wire::PlaceName(name),
        runtime,
        state,
    })
    .expect("serve energy nexus")
}
#[cfg(test)]
mod tests {
    use super::*;
    use signal_energy_nexus::{
        Allowed, At, ClaudeCredentials, CodexProgram, ContractMismatch, Duration, Expires,
        HttpStatus, Minutes, Name, Percent, Reading, ResetId, Resets, RetryAfter, Seconds, Status,
        Used, Window,
    };

    fn nexus(root: &std::path::Path) -> Nexus {
        std::fs::create_dir_all(root).unwrap();
        let mut memory = Memory::default();
        memory.configuration.programs = energy_nexus_core::Programs {
            codex_program_option: Some(CodexProgram("fixture-codex".into())),
            claude_credentials_option: Some(ClaudeCredentials("fixture-credentials".into())),
        };
        Nexus {
            memory,
            subscribers: Vec::new(),
            withheld: HashMap::new(),
            now: wall_now,
            turn_ends: TurnEndSubscription::Held,
            place: Place {
                name: energy_nexus_wire::PlaceName("test".into()),
                runtime: root.join("run"),
                state: root.to_owned(),
            },
        }
    }

    fn reading(used: i64) -> Reading {
        Reading {
            provider: Provider::Codex,
            allowed: Allowed(Some(true)),
            window_vector: vec![Window {
                name: Name::Week,
                used: Used(Percent(used)),
                resets: Resets(Some(Instant(1_000))),
                duration: Duration(Minutes(10_080)),
            }],
            reset_vector_option: None,
            at: At(Instant(1)),
        }
    }

    fn used(memory: &Memory) -> Percent {
        memory
            .latest(&Provider::Codex)
            .unwrap()
            .reading
            .window_vector[0]
            .used
            .0
    }

    fn on_disk(root: &std::path::Path) -> Memory {
        match Memory::admit(&root.join("energy.rkyv")).unwrap() {
            Admission::Admitted(memory) => memory,
            other => panic!("the committed file is current, got {other:?}"),
        }
    }

    thread_local! {
        static NOW: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    }
    fn fixed_now() -> i64 {
        NOW.with(|now| now.get())
    }
    fn at(now: i64) {
        NOW.with(|cell| cell.set(now));
    }

    /// The translator as the daemon meets it on the emission socket: it counts
    /// each call and answers every one with what the test last set.
    struct Translating {
        calls: Arc<Mutex<Vec<Emission>>>,
        answer: Arc<Mutex<ExternalOutcome>>,
    }
    impl Translating {
        fn at(nexus: &Nexus) -> Self {
            std::fs::create_dir_all(&nexus.place.runtime).unwrap();
            let listener = std::os::unix::net::UnixListener::bind(nexus.place.emission()).unwrap();
            let calls = Arc::new(Mutex::new(Vec::new()));
            let answer = Arc::new(Mutex::new(ExternalOutcome::CodexRateLimitsObserved(
                Observation::Down(failed(Cause::Unreached("nothing is set".into()))),
            )));
            let (recorded, answering) = (Arc::clone(&calls), Arc::clone(&answer));
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let Ok(bytes) = stream.read_frame() else {
                        continue;
                    };
                    let Ok(EmissionInput::Emit(emission)) =
                        Signal::<EmissionInput>::from(bytes).restore()
                    else {
                        continue;
                    };
                    // A reminder is delivered; every other call is answered
                    // with what the test set.
                    let outcome = match &emission {
                        Emission::Send(_) => ExternalOutcome::ReminderSent(Delivery::Sent),
                        _ => answering.lock().unwrap().clone(),
                    };
                    recorded.lock().unwrap().push(emission);
                    let signal = EmissionOutput::Emitted(outcome).signalize().unwrap();
                    let _ = stream.write_frame(signal.bytes());
                }
            });
            Self { calls, answer }
        }
        fn answers(&self, outcome: ExternalOutcome) {
            *self.answer.lock().unwrap() = outcome;
        }
        fn calls(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    /// One reset credit, that does not expire.
    fn credit() -> Reset {
        Reset {
            reset_id: ResetId("rc_1".into()),
            reset_status: ResetStatus::Available,
            expires: Expires(None),
        }
    }

    #[test]
    fn only_configured_provider_calls_emit_their_own_path() {
        let root = tempfile::tempdir().unwrap();
        let mut nexus = nexus(root.path());
        let translator = Translating::at(&nexus);
        nexus.memory.configuration.programs = energy_nexus_core::Programs {
            codex_program_option: None,
            claude_credentials_option: None,
        };
        for provider in [Provider::Claude, Provider::Codex] {
            assert_eq!(
                nexus.read(provider.clone()),
                Output::Refused(Refused::ProviderDown(failed(Cause::Unset)))
            );
        }
        let mut held = reading(99);
        held.allowed = Allowed(Some(false));
        held.reset_vector_option = Some(vec![credit()]);
        nexus.memory.remember(held);
        assert_eq!(
            nexus.attempt(Operation::Redeeming(Provider::Codex)),
            Outcome::Failed(Refused::ProviderDown(failed(Cause::Unset)))
        );
        assert_eq!(translator.calls(), 0);

        let codex_program = CodexProgram("new-codex".into());
        let claude_credentials = ClaudeCredentials("new-credentials".into());
        nexus.memory.configuration.programs = energy_nexus_core::Programs {
            codex_program_option: Some(codex_program.clone()),
            claude_credentials_option: Some(claude_credentials.clone()),
        };
        let _ = nexus.attempt(Operation::Reading(Provider::Codex));
        let _ = nexus.attempt(Operation::Reading(Provider::Claude));
        let _ = nexus.attempt(Operation::Redeeming(Provider::Codex));
        let calls = translator.calls.lock().unwrap();
        let [Emission::CodexRateLimits(read), Emission::ClaudeUsage(usage), Emission::CodexConsumeReset(consume)] =
            calls.as_slice()
        else {
            panic!("expected three provider emissions, got {calls:?}");
        };
        assert_eq!(read.codex_program, codex_program);
        assert_eq!(usage.claude_credentials, claude_credentials);
        assert_eq!(consume.codex_program, codex_program);
        assert_eq!(consume.reset_id, credit().reset_id);
    }

    #[test]
    fn a_redeem_is_answered_with_what_codex_said_of_it() {
        let root = tempfile::tempdir().unwrap();
        let mut nexus = nexus(root.path());
        let translator = Translating::at(&nexus);
        let mut held = reading(99);
        held.allowed = Allowed(Some(false));
        held.reset_vector_option = Some(vec![credit()]);
        nexus.memory.remember(held);
        let down = failed(Cause::AnswerUnreadable("outcome is consumed".into()));
        for (said, answered) in [
            (
                Consumption::Reset,
                Outcome::Redeemed(Reset {
                    reset_status: ResetStatus::Redeemed,
                    ..credit()
                }),
            ),
            (
                Consumption::NothingToReset,
                Outcome::Failed(Refused::NothingToReset),
            ),
            (Consumption::NoCredit, Outcome::Failed(Refused::NoCredit)),
            (
                Consumption::AlreadyRedeemed,
                Outcome::Failed(Refused::AlreadyRedeemed),
            ),
            (
                Consumption::Down(down.clone()),
                Outcome::Failed(Refused::ProviderDown(down)),
            ),
        ] {
            translator.answers(ExternalOutcome::CodexResetConsumed(said));
            let outcome = nexus.attempt(Operation::Redeeming(Provider::Codex));
            assert_eq!(outcome, answered);
        }
    }

    fn refusal(status: i64, retry_after: Option<i64>) -> Failure {
        Failure {
            cause: Cause::Refused,
            status: Status(Some(HttpStatus(status))),
            retry_after: RetryAfter(retry_after.map(Seconds)),
        }
    }
    fn down(status: i64, retry_after: Option<i64>) -> ExternalOutcome {
        ExternalOutcome::ClaudeUsageObserved(Observation::Down(refusal(status, retry_after)))
    }

    fn held_nexus(provider: Provider, used: i64, taken: i64) -> (Nexus, tempfile::TempDir) {
        let root = tempfile::tempdir().unwrap();
        let mut nexus = nexus(root.path());
        nexus.now = fixed_now;
        let mut held = reading(used);
        held.provider = provider;
        held.at = At(Instant(taken));
        assert!(matches!(
            nexus.attempt(Operation::Levelling(held)),
            Outcome::Levelled(_)
        ));
        (nexus, root)
    }

    #[test]
    fn a_failed_reading_is_answered_with_the_reading_held_and_why() {
        at(5_000);
        let (mut nexus, _root) = held_nexus(Provider::Claude, 10, 4_700);
        let translator = Translating::at(&nexus);
        translator.answers(down(429, None));
        let answer = nexus.read(Provider::Claude);
        let Output::Read(read) = answer else {
            panic!("the held reading answers, got {answer:?}");
        };
        assert_eq!(translator.calls(), 1, "the fresh reading was tried");
        assert_eq!(read.failure_option, Some(refusal(429, None)));
        assert_eq!(read.reading.provider, Provider::Claude);
        assert_eq!(
            read.reading.at.0,
            Instant(4_700),
            "its own instant is its age"
        );
        assert_eq!(
            used_by(&nexus.memory, &Provider::Claude),
            Percent(10),
            "nothing was levelled"
        );
    }

    #[test]
    fn every_read_says_whether_flows_turn_ends_reach_the_nexus() {
        let (mut nexus, _root) = held_nexus(Provider::Claude, 10, 4_700);
        let mismatch = |since: i64, flow: i64| {
            TurnEndSubscription::Mismatched(ContractMismatch {
                since: signal_energy_nexus::Since(Instant(since)),
                own_contract: signal_energy_nexus::OwnContract(signal::ContractDigest(63)),
                flow_contract: signal_energy_nexus::FlowContract(signal::ContractDigest(flow)),
            })
        };
        // A refusal after a refusal is one since the first.
        for (told, carried) in [
            (TurnEndSubscription::Absent, TurnEndSubscription::Absent),
            (mismatch(4_800, 64), mismatch(4_800, 64)),
            (mismatch(4_900, 65), mismatch(4_800, 65)),
            (TurnEndSubscription::Held, TurnEndSubscription::Held),
        ] {
            nexus.turn_ends(told);
            let answer = nexus.recall(&Provider::Claude, None);
            assert!(
                matches!(&answer, Output::Read(read) if read.turn_end_subscription == carried),
                "{answer:?}"
            );
        }
    }

    #[test]
    fn a_failed_reading_with_none_held_is_the_provider_down() {
        at(5_000);
        let (mut nexus, _root) = held_nexus(Provider::Codex, 10, 4_700);
        let translator = Translating::at(&nexus);
        translator.answers(down(500, None));
        assert_eq!(
            nexus.read(Provider::Claude),
            Output::Refused(Refused::ProviderDown(refusal(500, None))),
            "Codex is held, Claude is not"
        );
    }

    #[test]
    fn a_provider_that_said_to_wait_is_not_read_before_it_said_and_is_after() {
        at(1_000);
        let (mut nexus, _root) = held_nexus(Provider::Claude, 10, 900);
        let translator = Translating::at(&nexus);
        translator.answers(down(429, Some(60)));
        assert!(matches!(nexus.read(Provider::Claude), Output::Read(_)));
        assert_eq!(translator.calls(), 1);
        // not read again while the 60 seconds run, and answered from memory
        for now in [1_001, 1_030, 1_059] {
            at(now);
            let answer = nexus.read(Provider::Claude);
            assert!(
                matches!(&answer, Output::Read(read) if read.reading.at.0 == Instant(900)
                    && read.failure_option == Some(refusal(429, Some(60)))),
                "{answer:?}"
            );
            assert_eq!(translator.calls(), 1, "not read at {now}");
        }
        // once it has passed, read again, and a reading taken is the answer
        at(1_060);
        let mut fresh = reading(55);
        fresh.provider = Provider::Claude;
        fresh.at = At(Instant(1_060));
        translator.answers(ExternalOutcome::ClaudeUsageObserved(Observation::Observed(
            fresh.clone(),
        )));
        let answer = nexus.read(Provider::Claude);
        assert!(
            matches!(&answer, Output::Read(read) if read.reading == fresh
                && read.failure_option.is_none()),
            "{answer:?}"
        );
        assert_eq!(
            translator.calls(),
            2,
            "read once the retry-after had passed"
        );
        at(1_061);
        let _ = nexus.read(Provider::Claude);
        assert_eq!(translator.calls(), 3);
    }

    #[test]
    fn a_failure_that_names_no_retry_after_is_read_again_at_the_next_question() {
        at(1_000);
        let (mut nexus, _root) = held_nexus(Provider::Claude, 10, 900);
        let translator = Translating::at(&nexus);
        translator.answers(down(500, None));
        let _ = nexus.read(Provider::Claude);
        let _ = nexus.read(Provider::Claude);
        assert_eq!(translator.calls(), 2);
    }

    #[test]
    fn a_provider_that_said_to_wait_holds_back_that_provider_only() {
        at(1_000);
        let (mut nexus, _root) = held_nexus(Provider::Claude, 10, 900);
        let translator = Translating::at(&nexus);
        translator.answers(down(429, Some(600)));
        let _ = nexus.read(Provider::Claude);
        let mut codex = reading(20);
        codex.at = At(Instant(1_000));
        translator.answers(ExternalOutcome::CodexRateLimitsObserved(
            Observation::Observed(codex),
        ));
        let answer = nexus.read(Provider::Codex);
        assert!(matches!(&answer, Output::Read(read) if read.reading.provider == Provider::Codex));
        assert_eq!(translator.calls(), 2, "Codex was read while Claude waited");
    }

    fn used_by(memory: &Memory, provider: &Provider) -> Percent {
        memory.latest(provider).unwrap().reading.window_vector[0]
            .used
            .0
    }

    #[test]
    fn a_failed_save_leaves_the_memory_and_the_file_and_answers_the_failure() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let mut nexus = nexus(root);
        assert!(matches!(
            nexus.attempt(Operation::Levelling(reading(10))),
            Outcome::Levelled(_)
        ));
        let committed = std::fs::read(root.join("energy.rkyv")).unwrap();
        // the temporary name is taken by a directory: the next save fails
        std::fs::create_dir(root.join("energy.new")).unwrap();
        let outcome = nexus.attempt(Operation::Levelling(reading(95)));
        assert!(
            matches!(&outcome, Outcome::Failed(Refused::RuleRefused(reason)) if reason.starts_with("memory not persisted")),
        );
        assert_eq!(
            used(&nexus.memory),
            Percent(10),
            "the memory in use is the committed one"
        );
        assert_eq!(std::fs::read(root.join("energy.rkyv")).unwrap(), committed);
        // the next attempt is answered on its own: once the save succeeds, it commits
        std::fs::remove_dir(root.join("energy.new")).unwrap();
        assert!(matches!(
            nexus.attempt(Operation::Levelling(reading(95))),
            Outcome::Levelled(_)
        ));
        assert_eq!(used(&nexus.memory), Percent(95));
        assert_eq!(used(&on_disk(root)), Percent(95));
    }

    #[test]
    fn a_successful_save_replaces_the_memory_in_use() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let mut nexus = nexus(root);
        let outcome = nexus.attempt(Operation::Levelling(reading(10)));
        assert!(matches!(outcome, Outcome::Levelled(_)));
        assert_eq!(on_disk(root).configuration(), nexus.memory.configuration());
        assert_eq!(used(&on_disk(root)), Percent(10));
    }
}
