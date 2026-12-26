//! The daemon at a place shared with other Nexuses: it finds the place's
//! directories, makes only its own sockets in them, and announces readiness
//! once they listen.
mod support;

use energy_nexus_core::Memory;
use energy_nexus_wire::{Admission, Framing, MemoryPathing, Persisted, Place, SocketPathing};
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::process::Stdio;
use support::{declared, Daemon};

fn listens(place: &Place) {
    for socket in [place.public(), place.meta()] {
        UnixStream::connect(&socket)
            .unwrap_or_else(|error| panic!("{} listens at readiness: {error}", socket.display()));
    }
}

#[test]
fn a_daemon_listens_at_readiness_and_again_after_one_that_was_killed() {
    let directory = tempfile::tempdir().unwrap();
    let place = declared(directory.path());
    let killed = Daemon::ready(&place, Stdio::inherit());
    listens(&place);
    drop(killed);
    assert!(place.public().exists(), "its sockets are left");
    let _daemon = Daemon::ready(&place, Stdio::inherit());
    listens(&place);
}

#[test]
fn a_missing_notify_socket_is_reported_in_the_daemons_journal() {
    let directory = tempfile::tempdir().unwrap();
    let place = declared(directory.path());
    let notify = place.runtime.join("notify.sock");
    let mut daemon = Daemon::spawn(&place, &notify, Stdio::piped());
    let mut report = String::new();
    BufReader::new(daemon.0.stderr.as_mut().unwrap())
        .read_line(&mut report)
        .unwrap();
    assert!(
        report.starts_with("energy-nexus: readiness not announced: "),
        "{report:?}"
    );
}

#[test]
fn a_second_daemon_over_the_same_state_does_not_start() {
    let directory = tempfile::tempdir().unwrap();
    let place = declared(directory.path());
    let _first = Daemon::ready(&place, Stdio::inherit());
    let other = tempfile::tempdir().unwrap();
    let split = Place {
        runtime: other.path().into(),
        ..place
    };
    let report = Daemon::refused(&split);
    assert!(report.contains("energy.lock"), "{report}");
    assert!(!split.public().exists() && !split.meta().exists());
}

#[test]
fn a_daemon_whose_place_is_absent_does_not_start_or_make_it() {
    let directory = tempfile::tempdir().unwrap();
    let place = declared(directory.path());
    std::fs::remove_dir(&place.runtime).unwrap();
    let report = Daemon::refused(&place);
    assert!(report.contains("is not a directory"), "{report}");
    assert!(!place.runtime.exists());
}

#[test]
fn a_memory_of_the_format_before_is_served_and_written_in_this_one_by_the_next_change() {
    use meta_signal_energy_nexus::{Call, Input, Output, Set};
    use signal::{ByteViewable, Restorable, Signal, Signalizable};
    use signal_energy_nexus::{Baseline, Caller, Percent, ProcessId, UserId};

    let directory = tempfile::tempdir().unwrap();
    let place = declared(directory.path());
    let before = include_bytes!("fixtures/memory-6.rkyv");
    std::fs::write(place.memory(), before).unwrap();
    let daemon = Daemon::ready(&place, Stdio::piped());
    assert_eq!(std::fs::read(place.memory()).unwrap(), before);
    let call = Call {
        caller: Caller {
            process_id: ProcessId(1),
            user_id: UserId(1),
        },
        input: Input::Configure(Set::Baseline(Baseline(Percent(50)))),
    };
    let mut meta = UnixStream::connect(place.meta()).unwrap();
    meta.write_frame(call.signalize().unwrap().bytes()).unwrap();
    let answer = Signal::<Output>::from(meta.read_frame().unwrap());
    assert!(matches!(answer.restore(), Ok(Output::Configured(_))));
    assert!(matches!(
        Memory::admit(&place.memory()),
        Ok(Admission::Admitted(memory)) if memory.configuration.baseline.0 == Percent(50)
    ));
    let report = daemon.journal();
    assert!(report.contains("the format before this one"), "{report}");
}

#[test]
fn a_daemon_over_a_foreign_memory_does_not_start_and_leaves_it() {
    let directory = tempfile::tempdir().unwrap();
    let place = declared(directory.path());
    let foreign: Vec<u8> = (0..4096u32).map(|n| (n % 251) as u8).collect();
    std::fs::write(place.memory(), &foreign).unwrap();
    let report = Daemon::refused(&place);
    assert!(report.contains("is no Energy memory"), "{report}");
    assert_eq!(std::fs::read(place.memory()).unwrap(), foreign);
    assert_eq!(std::fs::read_dir(&place.runtime).unwrap().count(), 0);
}
