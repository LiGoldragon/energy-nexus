//! Flow goes and comes back while Energy runs. The daemon (the real binary)
//! and the translator keep running when Flow's subscription closes; the
//! daemon answers from memory, says that Flow is absent, and reads nothing;
//! when Flow's socket appears again the translator subscribes once, and the
//! new opening reads the provider whose reading is older than its last turn
//! end, as the first opening did. A fake Flow plays both Flows, placing its
//! socket as every Nexus at a place does, and a fake Codex answers the
//! readings; every wait is on an event and bounded by EVENT_WAIT.
mod support;

use energy_nexus_core::Memory;
use energy_nexus_translator::{Translating, Translator};
use energy_nexus_wire::{MemoryPathing, Persisted, PlacesSocket};
use signal_energy_nexus::{CodexProgram, Input, Output, Percent, Provider};
use signal_energy_nexus::{Read_Data, TurnEndSubscription, Used};
use std::process::Stdio;
use support::{accepted, asked, open, response, unix_now, EVENT_WAIT};

#[test]
fn flow_going_leaves_energy_running_and_its_return_resubscribes_once_and_reads_what_is_stale() {
    let directory = tempfile::tempdir().unwrap();
    let place = support::declared(directory.path());
    let codex = support::CodexFixture::at(directory.path());
    let mut memory = Memory::default();
    let program = CodexProgram(codex.program.to_str().unwrap().into());
    memory.configuration.programs.codex_program_option = Some(program);
    memory.save(&place.memory()).unwrap();
    let socket = place.runtime.join("flow.sock");

    // Flow at the place, then the translator, then the daemon, as their
    // units are ordered.
    let first = socket.place_socket().unwrap();
    let translator = Translator {
        place: place.clone(),
        wait: EVENT_WAIT,
    };
    let listening = translator.bind().unwrap();
    std::thread::spawn(move || listening.run());
    let _daemon = support::Daemon::ready(&place, Stdio::inherit());
    let read = || -> Read_Data {
        match response(&mut asked(&place, Input::Read(Provider::Codex))) {
            Output::Read(read) => read,
            other => panic!("answered with a reading, got {other:?}"),
        }
    };
    let mut changes = asked(&place, Input::Subscribe);
    assert_eq!(response(&mut changes), Output::Subscribed);

    // The first Flow: its opening reads Codex once.
    let mut peer = accepted(&first);
    open(&mut peer, unix_now() - 5);
    let read_first = match response(&mut changes) {
        Output::Changed(changed) => changed.reading,
        other => panic!("the first reading pushes its level, got {other:?}"),
    };
    assert_eq!(read_first.window_vector[0].used, Used(Percent(8)));
    assert_eq!(read().turn_end_subscription, TurnEndSubscription::Held);
    assert_eq!(codex.reads(), 1);

    // Flow goes: it closes the subscription and removes its socket. Energy
    // runs on: asked, the daemon answers from memory and reads nothing, since
    // no turn end is newer than its reading; and says that Flow is absent.
    drop(peer);
    drop(first);
    std::fs::remove_file(&socket).unwrap();
    let started = std::time::Instant::now();
    while read().turn_end_subscription != TurnEndSubscription::Absent {
        assert!(started.elapsed() < EVENT_WAIT, "every read says Held");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(read().reading, read_first);
    assert_eq!(codex.reads(), 1, "no read while Flow is absent");

    // Flow comes back. The translator subscribes on its socket's
    // appearance; the opening names a Codex turn end newer than the
    // reading, which is read again.
    let second = socket.place_socket().unwrap();
    let mut peer = accepted(&second);
    open(&mut peer, unix_now());
    match response(&mut changes) {
        Output::Changed(changed) => {
            assert_eq!(changed.provider, Provider::Codex);
            assert_eq!(changed.reading.window_vector[0].used, Used(Percent(97)));
        }
        other => panic!("the reopening reads the stale provider, got {other:?}"),
    }
    assert_eq!(read().turn_end_subscription, TurnEndSubscription::Held);
    // One subscription on Flow's return.
    second.set_nonblocking(true).unwrap();
    assert_eq!(
        second.accept().map(|_| ()).map_err(|error| error.kind()),
        Err(std::io::ErrorKind::WouldBlock)
    );
}
