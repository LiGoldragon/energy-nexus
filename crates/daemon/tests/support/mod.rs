#![allow(
    dead_code,
    reason = "Each integration test uses a subset of this module"
)]

use energy_nexus_wire::{Framing, Place, PlaceName, SocketPathing};
use running_flow as signal_flow;
use signal::{ByteViewable, Restorable, Signal, Signalizable};
use signal_energy_nexus::{Call, Caller, Input, Output, ProcessId, UserId};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

/// How long a test waits for any one event before it fails.
pub const EVENT_WAIT: Duration = Duration::from_secs(60);

/// A place of a test's own, its two directories made.
pub fn declared(directory: &Path) -> Place {
    let place = Place {
        name: PlaceName("main".into()),
        runtime: directory.join("runtime"),
        state: directory.join("state"),
    };
    std::fs::create_dir(&place.runtime).unwrap();
    std::fs::create_dir(&place.state).unwrap();
    place
}

/// The daemon at a place, killed and reaped when it is dropped.
pub struct Daemon(pub Child);
impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Daemon {
    pub fn spawn(place: &Place, notify: &Path, stderr: Stdio) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_energy-nexus-daemon"));
        command
            .arg(&place.name.0)
            .arg(&place.runtime)
            .arg(&place.state)
            .env("NOTIFY_SOCKET", notify)
            .stdin(Stdio::null())
            .stderr(stderr);
        Self(command.spawn().expect("start the test daemon"))
    }
    /// The daemon once it has announced READY=1, as systemd starts it.
    pub fn ready(place: &Place, stderr: Stdio) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("notify.sock");
        let notify = UnixDatagram::bind(&path).unwrap();
        notify.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let daemon = Self::spawn(place, &path, stderr);
        let mut message = [0_u8; 64];
        let length = notify
            .recv(&mut message)
            .expect("the daemon announced no readiness");
        assert_eq!(&message[..length], b"READY=1");
        daemon
    }
    /// What a daemon that does not start says.
    pub fn refused(place: &Place) -> String {
        let mut daemon = Self::spawn(place, Path::new("/dev/null"), Stdio::piped());
        assert!(!daemon.0.wait().unwrap().success());
        daemon.journal()
    }
    /// What it wrote to standard error, once it is stopped.
    pub fn journal(mut self) -> String {
        let _ = self.0.kill();
        let mut journal = String::new();
        let mut errors = self.0.stderr.take().unwrap();
        errors.read_to_string(&mut journal).unwrap();
        journal
    }
}

/// Execute the checked-in script via a per-test link. The log is written
/// next to the link, not into the shared fixture directory.
pub struct CodexFixture {
    pub program: PathBuf,
    pub log: PathBuf,
}
impl CodexFixture {
    pub fn at(directory: &Path) -> Self {
        let program = directory.join("codex.sh");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex.sh");
        std::os::unix::fs::symlink(script, &program).unwrap();
        let output = Command::new(&program).arg("log-path").output().unwrap();
        assert!(output.status.success());
        let log = PathBuf::from(OsString::from_vec(output.stdout));
        Self { program, log }
    }
    pub fn reads(&self) -> usize {
        std::fs::read_to_string(&self.log).map_or(0, |text| text.lines().count())
    }
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// One question to the daemon, its connection open.
pub fn asked(place: &Place, input: Input) -> UnixStream {
    let caller = Caller {
        process_id: ProcessId(std::process::id() as i64),
        user_id: UserId(0),
    };
    let call = Call { caller, input }.signalize().unwrap();
    let mut stream = UnixStream::connect(place.public()).unwrap();
    stream.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    stream.write_frame(call.bytes()).unwrap();
    stream
}
pub fn response(stream: &mut UnixStream) -> Output {
    Signal::<Output>::from(stream.read_frame().unwrap())
        .restore()
        .unwrap()
}

fn flow_frame(stream: &mut UnixStream) -> Vec<u8> {
    let mut head = [0u8; 4];
    stream.read_exact(&mut head).unwrap();
    let mut bytes = vec![0; u32::from_be_bytes(head) as usize];
    stream.read_exact(&mut bytes).unwrap();
    bytes
}
fn write_flow_frame(stream: &mut UnixStream, bytes: &[u8]) {
    stream
        .write_all(&(bytes.len() as u32).to_be_bytes())
        .unwrap();
    stream.write_all(bytes).unwrap();
}
/// One subscription Flow takes, as signal-flow 63 plays it: the connection
/// greets first, is answered with the receipt for the contract Flow was built
/// with, and asks for the turn ends.
pub fn accepted(listener: &UnixListener) -> UnixStream {
    use signal_flow::Contracted;
    let (taken, take) = std::sync::mpsc::channel();
    let listener = listener.try_clone().unwrap();
    std::thread::spawn(move || {
        let (mut peer, _) = listener.accept().unwrap();
        let greeting = flow_frame(&mut peer);
        let greeting =
            rkyv::from_bytes::<signal_flow::Handshake, rkyv::rancor::Error>(&greeting).unwrap();
        assert_eq!(greeting, signal_flow::Input::greeting());
        let receipt = signal_flow::Input::receipt(&greeting);
        let receipt = rkyv::to_bytes::<rkyv::rancor::Error>(&receipt).unwrap();
        write_flow_frame(&mut peer, &receipt);
        let query = flow_frame(&mut peer);
        let query = rkyv::from_bytes::<signal_flow::Input, rkyv::rancor::Error>(&query).unwrap();
        assert_eq!(
            query,
            signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds)
        );
        let _ = taken.send(peer);
    });
    take.recv_timeout(EVENT_WAIT)
        .expect("the translator subscribes to Flow's turn ends")
}
/// The opening Flow sends: the last turn end, on Codex, at `at`.
pub fn open(peer: &mut UnixStream, at: i64) {
    let end = signal_flow::TurnEnd {
        address: signal_flow::Address {
            aspect: signal_flow::Aspect::Mind,
            topic: signal_flow::Topic("energyNexus".into()),
            model: signal_flow::Model::Sol,
        },
        harness_kind: signal_flow::HarnessKind::Codex,
        flow_id: signal_flow::FlowId("ff3882".into()),
        observed_at: signal_flow::ObservedAt(at),
    };
    let opening = signal_flow::Output::TurnEndsObserved(vec![end]);
    let opening = rkyv::to_bytes::<rkyv::rancor::Error>(&opening).unwrap();
    write_flow_frame(peer, &opening);
}
