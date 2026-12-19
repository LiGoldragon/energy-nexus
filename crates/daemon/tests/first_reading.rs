//! The first reading at start is not lost. The translator listens before the
//! daemon starts (its unit is ordered first); the daemon, once ready, opens
//! Flow's turn ends through it, and the opening, the last turn end on each
//! provider, is the event of its first reading. A fake Flow answers the
//! subscription and a fake Codex the reading; every wait is on an event and
//! bounded by EVENT_WAIT.
use energy_nexus_core::Memory;
use energy_nexus_translator::{Translating, Translator};
use energy_nexus_wire::{
    Admission, Framing, MemoryPathing, Persisted, Place, PlaceName, SocketPathing,
};
use nix::sys::signal::{kill, Signal as Kill};
use nix::unistd::Pid;
use signal::{ByteViewable, Restorable, Signal, Signalizable};
use signal_energy_nexus::{Call, Caller, Input, Output, Provider};
use std::io::{Read, Write};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const DAEMON: &str = env!("CARGO_BIN_EXE_energy-nexus-daemon");
const EVENT_WAIT: Duration = Duration::from_secs(60);

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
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

/// Flow as signal-flow 63 plays it: the connection greets first, and is
/// answered with the receipt for the contract Flow was built with.
fn greeted(stream: &mut UnixStream) {
    use signal_flow::Contracted;
    let greeting =
        rkyv::from_bytes::<signal_flow::Handshake, rkyv::rancor::Error>(&flow_frame(stream))
            .unwrap();
    assert_eq!(greeting, signal_flow::Input::greeting());
    let receipt =
        rkyv::to_bytes::<rkyv::rancor::Error>(&signal_flow::Input::receipt(&greeting)).unwrap();
    write_flow_frame(stream, &receipt);
}

/// A Codex stand-in: notes each rate-limit read in `log`, then answers one
/// window that resets in an hour.
fn fake_codex(directory: &std::path::Path, log: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = directory.join("codex");
    std::fs::write(
        &program,
        format!(
            r#"#!/bin/sh
read a; read b; read c
echo read >> {}
resets=$(( $(date +%s) + 3600 ))
printf '{{"jsonrpc":"2.0","id":2,"result":{{"rateLimits":{{"primary":{{"usedPercent":8,"resetsAt":%s,"windowDurationMins":300}}}}}}}}\n' "$resets"
"#,
            log.display()
        ),
    )
    .unwrap();
    let mut permissions = std::fs::metadata(&program).unwrap().permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&program, permissions).unwrap();
    program
}

fn call(input: Input) -> Vec<u8> {
    Call {
        caller: Caller {
            process_id: signal_energy_nexus::ProcessId(std::process::id() as i64),
            user_id: signal_energy_nexus::UserId(0),
        },
        input,
    }
    .signalize()
    .unwrap()
    .bytes()
    .to_vec()
}

fn response(stream: &mut UnixStream) -> Output {
    Signal::<Output>::from(stream.read_frame().unwrap())
        .restore()
        .unwrap()
}

#[test]
fn the_first_reading_is_made_on_the_turn_ends_opening_and_not_lost() {
    let directory = tempfile::tempdir().unwrap();
    let place = Place {
        name: PlaceName("main".into()),
        runtime: directory.path().join("runtime"),
        state: directory.path().join("state"),
    };
    std::fs::create_dir(&place.runtime).unwrap();
    std::fs::create_dir(&place.state).unwrap();
    let log = directory.path().join("codex.log");
    let codex = fake_codex(directory.path(), &log);

    // Flow at the place: it takes Observe.TurnEnds, says so, and sends its
    // opening when the test lets it.
    let flow = UnixListener::bind(place.runtime.join("flow.sock")).unwrap();
    let (subscribed, subscription) = mpsc::channel();
    let (open, opening) = mpsc::channel::<()>();
    let turn_ended_at = unix_now() - 5;
    std::thread::spawn(move || {
        let (mut peer, _) = flow.accept().unwrap();
        greeted(&mut peer);
        let query =
            rkyv::from_bytes::<signal_flow::Input, rkyv::rancor::Error>(&flow_frame(&mut peer))
                .unwrap();
        let _ = subscribed.send(query);
        opening.recv().unwrap();
        let codex_end = signal_flow::TurnEnd {
            faculty: signal_flow::Faculty {
                role: flow_ethos::Role::Code,
                domain: flow_ethos::OpenEnum::named("energyNexus", ()).unwrap(),
            },
            harness_kind: signal_flow::HarnessKind::Codex,
            flow_id: signal_flow::FlowId("ff3882".into()),
            observed_at: signal_flow::ObservedAt(turn_ended_at),
        };
        let frame =
            rkyv::to_bytes::<rkyv::rancor::Error>(&signal_flow::Output::TurnEndsObserved(vec![
                codex_end,
            ]))
            .unwrap();
        write_flow_frame(&mut peer, &frame);
        let mut rest = Vec::new();
        let _ = peer.read_to_end(&mut rest);
    });

    // The translator listens first, as its unit is ordered before the
    // daemon's.
    let translator = Translator {
        place: place.clone(),
        greeting_wait: energy_nexus_translator::flow::GreetingWait::default(),
    };
    let listening = translator.bind().unwrap();
    std::thread::spawn(move || listening.run());

    let notify_directory = tempfile::tempdir().unwrap();
    let notify_path = notify_directory.path().join("notify.sock");
    let notify = UnixDatagram::bind(&notify_path).unwrap();
    notify.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    let mut daemon = Command::new(DAEMON)
        .arg(&place.name.0)
        .arg(&place.runtime)
        .arg(&place.state)
        .env("NOTIFY_SOCKET", &notify_path)
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let pid = Pid::from_raw(daemon.id() as i32);
    let mut message = [0u8; 64];
    let length = notify.recv(&mut message).unwrap();
    assert_eq!(&message[..length], b"READY=1");

    // The text translator relays both settings to the daemon's meta socket.
    let configure = |request: &str| {
        let mut stream = UnixStream::connect(place.meta_translator()).unwrap();
        stream.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        stream.write_frame(request.as_bytes()).unwrap();
        String::from_utf8(stream.read_frame().unwrap()).unwrap()
    };
    let codex_path = codex.to_str().unwrap();
    assert_eq!(
        configure(&format!("Configure.Program.{{ Codex {codex_path} }}")),
        format!("Configured.Program.{{ Codex {codex_path} }}"),
    );
    let credentials = "/fixture/claude-credentials.json";
    assert_eq!(
        configure(&format!("Configure.Credentials.{credentials}")),
        format!("Configured.Credentials.{credentials}"),
    );
    assert!(configure("Configure.Program.{ Flow /fixture/flow }")
        .starts_with("ConfigureRefused.RuleRefused."));
    let Admission::Admitted(memory) = Memory::admit(&place.memory()).unwrap() else {
        panic!("configured settings were not committed to Nexus Memory");
    };
    assert_eq!(
        memory.configuration.programs,
        energy_nexus_core::Programs {
            codex_program_option: Some(meta_signal_energy_nexus::CodexProgram(codex_path.into())),
            claude_credentials_option: Some(meta_signal_energy_nexus::ClaudeCredentials(
                credentials.into()
            )),
        }
    );
    assert!(!place.translator_memory().exists());

    // The daemon, ready, opened Flow's turn ends through the translator.
    let query = subscription
        .recv_timeout(EVENT_WAIT)
        .expect("the daemon subscribes to Flow's turn ends at start");
    assert_eq!(
        query,
        signal_flow::Input::Observe(signal_flow::ObserveSelection::TurnEnds)
    );
    assert!(!log.exists(), "nothing is read before an event");

    // Watch the daemon's level changes, then let Flow open.
    let mut changes = UnixStream::connect(place.public()).unwrap();
    changes.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    changes.write_frame(&call(Input::Subscribe)).unwrap();
    assert_eq!(response(&mut changes), Output::Subscribed);
    open.send(()).unwrap();
    match response(&mut changes) {
        Output::Changed(changed) => {
            assert_eq!(changed.provider, Provider::Codex);
            assert!(changed.reading.at.0 .0 > turn_ended_at);
        }
        other => panic!("the first reading pushes its level, got {other:?}"),
    }
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "read\n");

    // Asked now, the reading is newer than the last turn end: answered from
    // memory, with no second read.
    let mut question = UnixStream::connect(place.public()).unwrap();
    question.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    question
        .write_frame(&call(Input::Read(Provider::Codex)))
        .unwrap();
    assert!(matches!(response(&mut question), Output::Read(_)));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), "read\n");

    let (exited, exit) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = exited.send(daemon.wait().unwrap());
    });
    kill(pid, Kill::SIGTERM).unwrap();
    assert!(exit.recv_timeout(EVENT_WAIT).unwrap().success());
}
