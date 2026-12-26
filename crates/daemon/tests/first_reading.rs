//! The first reading at start is not lost. The translator listens before the
//! daemon starts (its unit is ordered first); the daemon, once ready, opens
//! Flow's turn ends through it, and the opening, the last turn end on each
//! provider, is the event of its first reading. A fake Flow answers the
//! subscription and a fake Codex the reading; every wait is on an event and
//! bounded by EVENT_WAIT.
mod support;

use energy_nexus_core::Memory;
use energy_nexus_translator::{Translating, Translator};
use energy_nexus_wire::{Admission, Framing, MemoryPathing, Persisted, SocketPathing};
use signal_energy_nexus::{Input, Output, Provider};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::Stdio;
use support::{asked, response, EVENT_WAIT};

#[test]
fn the_first_reading_is_made_on_the_turn_ends_opening_and_not_lost() {
    let directory = tempfile::tempdir().unwrap();
    let place = support::declared(directory.path());
    let codex = support::CodexFixture::at(directory.path());
    let flow = UnixListener::bind(place.runtime.join("flow.sock")).unwrap();
    let turn_ended_at = support::unix_now() - 5;

    // The translator listens first, as its unit is ordered before the
    // daemon's.
    let translator = Translator {
        place: place.clone(),
        wait: EVENT_WAIT,
    };
    let listening = translator.bind().unwrap();
    std::thread::spawn(move || listening.run());
    let _daemon = support::Daemon::ready(&place, Stdio::inherit());

    // The text translator relays both settings to the daemon's meta socket.
    let configure = |request: &str| {
        let mut stream = UnixStream::connect(place.meta_translator()).unwrap();
        stream.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        stream.write_frame(request.as_bytes()).unwrap();
        String::from_utf8(stream.read_frame().unwrap()).unwrap()
    };
    let codex_path = codex.program.to_str().unwrap();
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

    // The daemon, ready, opened Flow's turn ends through the translator.
    let mut peer = support::accepted(&flow);
    assert_eq!(codex.reads(), 0, "nothing is read before an event");

    // Watch the daemon's level changes, then let Flow open.
    let mut changes = asked(&place, Input::Subscribe);
    assert_eq!(response(&mut changes), Output::Subscribed);
    support::open(&mut peer, turn_ended_at);
    match response(&mut changes) {
        Output::Changed(changed) => {
            assert_eq!(changed.provider, Provider::Codex);
            assert!(changed.reading.at.0 .0 > turn_ended_at);
        }
        other => panic!("the first reading pushes its level, got {other:?}"),
    }
    assert_eq!(codex.reads(), 1);

    // Asked now, the reading is newer than the last turn end: answered from
    // memory, with no second read.
    let mut question = asked(&place, Input::Read(Provider::Codex));
    assert!(matches!(response(&mut question), Output::Read(_)));
    assert_eq!(codex.reads(), 1);
}
