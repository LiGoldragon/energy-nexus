//! The first reading at start is not lost. The translator listens before the
//! daemon starts (its unit is ordered first); the daemon, once ready, opens
//! Flow's turn ends through it, and the opening, the last turn end on each
//! provider, is the event of its first reading. A fake Flow answers the
//! subscription and a fake Codex the reading; every wait is on an event and
//! bounded by EVENT_WAIT.
mod support;

use energy_nexus_core::Memory;
use energy_nexus_translator::{Translating, Translator};
use energy_nexus_wire::{
    Admission, Framing, MemoryPathing, Persisted, Place, PlaceName, SocketPathing,
};
use running_flow as signal_flow;
use signal::{ByteViewable, Restorable, Signal, Signalizable};
use signal_energy_nexus::{Call, Caller, Input, Output, Percent, Provider, Used};
use std::io::{Read, Write};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use support::EVENT_WAIT;

const DAEMON: &str = env!("CARGO_BIN_EXE_energy-nexus-daemon");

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
    let support::CodexFixture {
        program: codex,
        log,
    } = support::CodexFixture::at(directory.path());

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
            address: signal_flow::Address {
                aspect: signal_flow::Aspect::Mind,
                topic: signal_flow::Topic("energyNexus".into()),
                model: signal_flow::Model::Sol,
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
    let daemon = support::DaemonProcess::spawn(
        Command::new(DAEMON)
            .arg(&place.name.0)
            .arg(&place.runtime)
            .arg(&place.state)
            .env("NOTIFY_SOCKET", &notify_path)
            .stdin(Stdio::null()),
    );
    support::wait_for_readiness(&notify);

    // The text translator relays both settings to the daemon's meta socket.
    let configure = |request: &str| {
        let mut stream = UnixStream::connect(place.meta_translator()).unwrap();
        stream.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        stream.write_frame(request.as_bytes()).unwrap();
        String::from_utf8(stream.read_frame().unwrap()).unwrap()
    };
    let codex_path = codex.to_str().unwrap();
    assert_eq!(
        configure(&format!("Configure.CodexProgram.{codex_path}")),
        format!("Configured.CodexProgram.{codex_path}"),
    );
    let credentials = "/fixture/claude-credentials.json";
    assert_eq!(
        configure(&format!("Configure.Credentials.{credentials}")),
        format!("Configured.Credentials.{credentials}"),
    );
    let Admission::Admitted(memory) = Memory::admit(&place.memory()).unwrap() else {
        panic!("configured settings were not committed to Nexus Memory");
    };
    assert_eq!(
        memory.configuration.programs,
        energy_nexus_core::Programs {
            codex_program_option: Some(signal_energy_nexus::CodexProgram(codex_path.into())),
            claude_credentials_option: Some(signal_energy_nexus::ClaudeCredentials(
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

    // Changed is pushed before the opening read finishes. A question can
    // join it or start the next read; its reply is a completion barrier.
    let ask = || {
        let mut question = UnixStream::connect(place.public()).unwrap();
        question.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        question
            .write_frame(&call(Input::Read(Provider::Codex)))
            .unwrap();
        match response(&mut question) {
            Output::Read(read) => read.reading,
            other => panic!("expected a reading, got {other:?}"),
        }
    };
    let settled = ask();
    let before = std::fs::read_to_string(&log).unwrap();
    let expected = match before.as_str() {
        "read\n" => 8,
        "read\nread\n" => 97,
        _ => panic!("unexpected opening reads: {before:?}"),
    };
    assert_eq!(settled.window_vector[0].used, Used(Percent(expected)));

    // Now there is a fresh reading and no read in flight.
    assert_eq!(ask().window_vector[0].used, Used(Percent(97)));
    assert_eq!(std::fs::read_to_string(&log).unwrap(), before + "read\n");

    assert!(daemon.stop(EVENT_WAIT).success());
}
