use energy_nexus_wire::{Admission, Earlier, Envelope, Framing, Persisted, Upgrade};
use energy_v1_read_contract::{
    Answerable, Answering, Attempt, CodexRateLimits, CodexRoute, CommitSequence, CreditPresence,
    Input, NativeObservation, NativeOutcome, OperationId, Outcome, Output, Pipes, Read_Data,
    Refused, Reply, Request, RpcId, Store,
};
use nix::fcntl::{Flock, FlockArg};
use nix::unistd::Uid;
use signal::{
    ByteViewable, Contracted, Handshake, HandshakeReceipt, Restorable, Signal, Signalizable,
};
use signal_energy_nexus::{
    Decimating, Expected, FiniteDecimal, Hours, HoursLeft, Name, Pace, PerUsefulHour, Percent,
    Provider, Reading, Standing, Target, Used, UsefulLeft,
};
use std::cell::RefCell;
use std::error::Error;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const COMMIT_SEQUENCE: i64 = 3; // Route, attempt, then observation.

struct Memory(Store);

impl Persisted for Memory {
    const ENVELOPE: Envelope = Envelope {
        magic: *b"ENV1READ",
        version: 1,
    };
    type Uncarried = std::convert::Infallible;

    fn from_archive(archive: &[u8]) -> Result<Self, String> {
        rkyv::from_bytes::<Store, rkyv::rancor::Error>(archive)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    fn upgrade(_: Earlier, _: &[u8]) -> Result<Upgrade<Self>, String> {
        Err("no earlier private Read store".into())
    }

    fn to_archive(&self) -> Result<rkyv::util::AlignedVec, String> {
        rkyv::to_bytes::<rkyv::rancor::Error>(&self.0).map_err(|error| error.to_string())
    }

    fn validate(&self) -> Result<(), String> {
        let valid = match &self.0 {
            Store::Ready(_) => true,
            Store::Pending(attempt) => valid_attempt(attempt),
            Store::Failed(failure) => valid_attempt(&failure.attempt),
            Store::Committed(last) => {
                last.commit_sequence == CommitSequence(COMMIT_SEQUENCE)
                    && valid_observation(&last.native_observation)
                    && last.pace_vector == even_pace(&last.native_observation.reading)
            }
        };
        valid
            .then_some(())
            .ok_or_else(|| "invalid private Read state".into())
    }
}

fn valid_attempt(attempt: &Attempt) -> bool {
    attempt.operation_id.0 > 0
        && (2..(1_i64 << 53)).contains(&attempt.rpc_id.0)
        && attempt.rpc_id.0 == attempt.operation_id.0 % ((1_i64 << 53) - 2) + 2
}

fn valid_observation(native: &NativeObservation) -> bool {
    let reading = &native.reading;
    valid_attempt(&native.attempt)
        && reading.provider == Provider::Codex
        && reading.at.0 .0 >= 0
        && (1..=2).contains(&reading.window_vector.len())
        && reading.window_vector.len() == native.native_window_vector.len()
        && (native.credit_presence == CreditPresence::Present || reading.reset_vector.is_empty())
        && reading
            .window_vector
            .iter()
            .zip(&native.native_window_vector)
            .all(|(w, n)| {
                let used = n.native_used.0.float();
                let minutes = n.duration.0 .0;
                (0.0..=100.0).contains(&used)
                    && (1..=10_080).contains(&minutes)
                    && n.reset_at.0 .0 >= 0
                    && w.name
                        == if minutes == 10_080 {
                            Name::Week
                        } else {
                            Name::Session
                        }
                    && w.name == n.name
                    && w.used.0 .0 == used.round() as i64
                    && w.duration.0 == n.duration.0
                    && w.resets.0 == n.reset_at.0
            })
}

fn even_pace(reading: &Reading) -> Vec<Pace> {
    reading
        .window_vector
        .iter()
        // A Session is a ceiling, not a target. It stays in Reading.
        .filter(|window| match window.name {
            Name::Session => false,
            Name::Week | Name::FableWeek => true,
        })
        .map(|window| {
            // Eligible windows use Even, no owner overrides, and baseline 100.
            // The integer rounding matches the default Even policy.
            let duration = window.duration.0 .0 * 60;
            let left = window.resets.0 .0.saturating_sub(reading.at.0 .0).max(0);
            let useful = left.min(duration);
            let elapsed = duration - useful;
            let expected = (elapsed * 100 + duration / 2) / duration;
            let used = window.used.0 .0;
            let remaining = 100 - used;
            let hundredths = if useful == 0 {
                remaining * 100
            } else {
                (remaining * 360_000 + useful / 2) / useful
            };
            Pace {
                provider: reading.provider.clone(),
                name: window.name.clone(),
                target: Target::Even,
                expected: Expected(Percent(expected)),
                used: Used(Percent(used)),
                standing: if used > expected {
                    Standing::Over
                } else if used < expected {
                    Standing::Under
                } else {
                    Standing::On
                },
                hours_left: HoursLeft(Hours(left.saturating_add(1_800) / 3_600)),
                useful_left: UsefulLeft(
                    FiniteDecimal::try_from(((useful * 10 + 1_800) / 3_600) as f64 / 10.0)
                        .expect("bounded useful time"),
                ),
                per_useful_hour: PerUsefulHour(
                    FiniteDecimal::try_from(hundredths as f64 / 100.0).expect("bounded pace"),
                ),
            }
        })
        .collect()
}

struct Actor<T> {
    state_dir: PathBuf,
    state: RefCell<Option<Store>>,
    channel: RefCell<T>,
    _owner: Flock<File>,
}

impl<T: Read + Write> Actor<T> {
    fn open(state_dir: &Path, channel: T) -> Result<Self, Box<dyn Error>> {
        let meta = fs::symlink_metadata(state_dir)?;
        if !state_dir.is_absolute()
            || !meta.is_dir()
            || meta.uid() != Uid::current().as_raw()
            || meta.mode() & 0o777 != 0o700
        {
            return Err("state must be an absolute, private directory of the actor UID".into());
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(state_dir.join("actor.lock"))?;
        let owner =
            Flock::lock(file, FlockArg::LockExclusiveNonblock).map_err(|(_, error)| error)?;
        let state = match Memory::admit(&state_dir.join("codex-read.v1.rkyv"))? {
            Admission::Absent => None,
            Admission::Admitted(memory) => Some(memory.0),
            Admission::Upgraded(..) => return Err("unexpected upgrade".into()),
        };
        eprintln!(
            "actor-open pid={} dev={} ino={}",
            std::process::id(),
            meta.dev(),
            meta.ino()
        );
        Ok(Self {
            state_dir: state_dir.to_owned(),
            state: RefCell::new(state),
            channel: RefCell::new(channel),
            _owner: owner,
        })
    }

    fn commit(&self, state: Store) -> Result<(), Output> {
        let memory = Memory(state);
        memory
            .save(&self.state_dir.join("codex-read.v1.rkyv"))
            .map_err(|_| Output::Refused(Refused::StoreFailed))?;
        File::open(&self.state_dir)
            .and_then(|file| file.sync_all())
            .map_err(|_| Output::Refused(Refused::StoreFailed))?;
        self.state.replace(Some(memory.0));
        Ok(())
    }

    fn send(&self, reply: Reply) -> Result<(), Box<dyn Error>> {
        let frame = reply.signalize().map_err(|_| "encode reply")?;
        self.channel.borrow_mut().write_frame(frame.bytes())?;
        Ok(())
    }

    fn receive(&self) -> Result<Request, Box<dyn Error>> {
        let bytes = self.channel.borrow_mut().read_frame()?;
        Signal::<Request>::from(bytes)
            .restore()
            .map_err(|_| "invalid actor request".into())
    }

    fn answer(&self) -> Result<(), Box<dyn Error>> {
        let hello = self.channel.borrow_mut().read_frame()?;
        let greeting = Signal::<Handshake>::from(hello)
            .restore()
            .map_err(|_| "invalid greeting")?;
        let receipt = Input::receipt(&greeting);
        let frame = receipt.signalize().map_err(|_| "encode greeting receipt")?;
        self.channel.borrow_mut().write_frame(frame.bytes())?;
        if !matches!(receipt, HandshakeReceipt::Greeted(_)) {
            return Ok(());
        }
        let reply = match self.receive()? {
            Request::Install(route) => {
                let unconfigured = self.state.borrow().is_none();
                if unconfigured && self.commit(Store::Ready(route)).is_ok() {
                    Reply::Installed
                } else {
                    Reply::InstallRefused
                }
            }
            Request::Inspect => Reply::Inspected(self.state.borrow().clone()),
            Request::Invoke(input) => Reply::Answered(input.answer(self)),
            Request::Return(_) => Reply::Answered(Output::Refused(Refused::Mismatched)),
        };
        self.send(reply)
    }
}

impl<T: Read + Write> Answering for Actor<T> {
    fn read(&self, provider: &Provider) -> Result<Read_Data, Output> {
        if *provider != Provider::Codex {
            return Err(Output::Refused(Refused::NotCodex));
        }
        let state = self.state.borrow().clone();
        let route = match state {
            None => return Err(Output::Refused(Refused::NotConfigured)),
            Some(Store::Pending(_)) => return Err(Output::Refused(Refused::Unanswered)),
            Some(Store::Failed(failure)) => return Err(Output::Refused(failure.refused)),
            Some(Store::Committed(last)) => {
                return Ok(Read_Data {
                    reading: last.native_observation.reading,
                    pace_vector: last.pace_vector,
                })
            }
            Some(Store::Ready(route)) => route,
        };

        let mut bytes = [0; 8];
        File::open("/dev/urandom")
            .and_then(|mut file| file.read_exact(&mut bytes))
            .map_err(|_| Output::Refused(Refused::Unsubmitted))?;
        let operation = (i64::from_le_bytes(bytes) & i64::MAX).max(1);
        let attempt = Attempt {
            operation_id: OperationId(operation),
            rpc_id: RpcId(operation % ((1_i64 << 53) - 2) + 2),
            codex_route: route,
        };
        // Persist the one-use intent before revealing a real emission.
        self.commit(Store::Pending(attempt.clone()))?;
        self.send(Reply::Emitted(CodexRateLimits {
            attempt: attempt.clone(),
        }))
        .map_err(|_| Output::Refused(Refused::Unanswered))?;
        let returned = self
            .receive()
            .map_err(|_| Output::Refused(Refused::Unanswered))?;

        // This pipe belongs to the admitted child exchange. Provider release
        // and the one-use native claim belong solely to Field, not the actor.
        match returned {
            Request::Return(Outcome::CodexRateLimitsObserved(NativeOutcome::Observed(native)))
                if native.attempt == attempt && valid_observation(&native) =>
            {
                let reading = native.reading.clone();
                let pace_vector = even_pace(&reading);
                self.commit(Store::Committed(energy_v1_read_contract::LastRead {
                    commit_sequence: CommitSequence(COMMIT_SEQUENCE),
                    native_observation: native,
                    pace_vector: pace_vector.clone(),
                }))?;
                eprintln!(
                    "actor-commit pid={} operation={} rpc={} sequence={}",
                    std::process::id(),
                    attempt.operation_id.0,
                    attempt.rpc_id.0,
                    COMMIT_SEQUENCE
                );
                Ok(Read_Data {
                    reading,
                    pace_vector,
                })
            }
            Request::Return(Outcome::CodexRateLimitsObserved(NativeOutcome::Failed(failure)))
                if failure.attempt == attempt
                    && matches!(
                        failure.refused,
                        Refused::Unsubmitted
                            | Refused::Unanswered
                            | Refused::Malformed
                            | Refused::Mismatched
                    ) =>
            {
                let refused = failure.refused.clone();
                self.commit(Store::Failed(failure))?;
                Err(Output::Refused(refused))
            }
            _ => Err(Output::Refused(Refused::Mismatched)),
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let state = PathBuf::from(args.next().ok_or("usage: energy-v1-read-actor STATE")?);
    if args.next().is_some() {
        return Err("unexpected actor argument".into());
    }
    Actor::open(&state, Pipes(io::stdin().lock(), io::stdout().lock()))?.answer()
}
