//! The daemon at a place shared with other Nexuses: it finds the place's
//! directories, makes only its own sockets in them, announces readiness
//! once they listen, and removes only those sockets when it is stopped.
//! The waits for READY=1, the readiness failure line, and the child's exit
//! are bounded by EVENT_WAIT.
mod support;

use energy_nexus_test_fixtures::PROOF_OF_CONCEPT_MEMORY;
use energy_nexus_wire::{Place, PlaceName, SocketPathing};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::process::{ChildStderr, Command, Stdio};
use support::{DaemonProcess, EVENT_WAIT};

const DAEMON: &str = env!("CARGO_BIN_EXE_energy-nexus-daemon");

struct SharedPlace {
    _directory: tempfile::TempDir,
    place: Place,
}

struct StartingDaemon {
    _notify_directory: tempfile::TempDir,
    notify: UnixDatagram,
    daemon: DaemonProcess,
}

impl StartingDaemon {
    fn ready(mut self) -> (DaemonProcess, Option<ChildStderr>) {
        let errors = self.daemon.take_stderr();
        support::wait_for_readiness(&self.notify);
        (self.daemon, errors)
    }
}

impl SharedPlace {
    fn declared() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let place = Place {
            name: PlaceName("main".into()),
            runtime: directory.path().join("runtime"),
            state: directory.path().join("state"),
        };
        std::fs::create_dir(&place.runtime).unwrap();
        std::fs::create_dir(&place.state).unwrap();
        Self {
            _directory: directory,
            place,
        }
    }
    fn own(&self) -> Vec<std::path::PathBuf> {
        vec![self.place.public(), self.place.meta()]
    }
    /// Files of other processes and Nexuses at the same place.
    fn others(&self) -> Vec<std::path::PathBuf> {
        let others = vec![
            self.place.public_translator(),
            self.place.runtime.join("flow.sock"),
            self.place.state.join("flow.sema"),
        ];
        for other in &others {
            std::fs::write(other, "another's").unwrap();
        }
        others
    }
    fn command(place: &Place) -> Command {
        let mut command = Command::new(DAEMON);
        command
            .arg(&place.name.0)
            .arg(&place.runtime)
            .arg(&place.state)
            .stdin(Stdio::null());
        command
    }
    /// Starts the daemon with the notify socket systemd would give it, and
    /// returns once it announced READY=1.
    fn start(&self) -> DaemonProcess {
        self.launch(Stdio::inherit()).0
    }
    /// As `start`, with the daemon's standard error taken as given.
    fn launch(&self, stderr: Stdio) -> (DaemonProcess, Option<ChildStderr>) {
        self.begin_start(stderr).ready()
    }
    fn begin_start(&self, stderr: Stdio) -> StartingDaemon {
        let notify_directory = tempfile::tempdir().unwrap();
        let notify_path = notify_directory.path().join("notify.sock");
        let notify = UnixDatagram::bind(&notify_path).unwrap();
        let daemon = DaemonProcess::spawn(
            Self::command(&self.place)
                .env("NOTIFY_SOCKET", &notify_path)
                .stderr(stderr),
        );
        StartingDaemon {
            _notify_directory: notify_directory,
            notify,
            daemon,
        }
    }
}

#[test]
fn a_daemon_announces_readiness_once_its_sockets_listen() {
    let shared = SharedPlace::declared();
    let running = shared.start();
    for socket in shared.own() {
        UnixStream::connect(&socket)
            .unwrap_or_else(|error| panic!("{} listens at readiness: {error}", socket.display()));
    }
    assert!(running.stop(EVENT_WAIT).success());
}

#[test]
fn a_missing_notify_socket_is_reported_in_the_daemons_journal() {
    use std::io::{BufRead, BufReader};
    use std::os::fd::OwnedFd;

    let shared = SharedPlace::declared();
    let notify_path = shared.place.runtime.join("notify.sock");
    let (errors, journal) = UnixStream::pair().unwrap();
    errors.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    let running = DaemonProcess::spawn(
        SharedPlace::command(&shared.place)
            .env("NOTIFY_SOCKET", notify_path)
            .stderr(Stdio::from(OwnedFd::from(journal))),
    );

    let mut report = String::new();
    let received = BufReader::new(&errors).read_line(&mut report);
    assert!(running.stop(EVENT_WAIT).success());
    received.expect("read the daemon's readiness failure");
    assert!(
        report.starts_with("energy-nexus: readiness not announced: "),
        "{report:?}"
    );
}

#[test]
fn a_daemon_discards_abandoned_stages_without_replacing_kept_memory() {
    use energy_nexus_core::{Configuring, Memory};
    use energy_nexus_wire::{MemoryPathing, Persisted};
    use meta_signal_energy_nexus::Set;
    use signal_energy_nexus::{CodexProgram, Instant};
    use std::os::unix::net::UnixListener;

    let shared = SharedPlace::declared();
    let memory = shared.place.memory();
    Memory::default().save(&memory).unwrap();
    let kept = std::fs::read(&memory).unwrap();

    let mut uncommitted = Memory::default();
    uncommitted
        .configure(
            Set::CodexProgram(CodexProgram("/discard/me".into())),
            Instant(0),
        )
        .unwrap();
    let fixture = shared.place.state.join("uncommitted.rkyv");
    uncommitted.save(&fixture).unwrap();
    let memory_stage = shared.place.state.join("energy.new");
    std::fs::rename(fixture, &memory_stage).unwrap();
    let other_memory_stage = shared.place.state.join("other.new");
    std::fs::write(&other_memory_stage, b"another Nexus's stage").unwrap();

    let mut exited = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    let dead_pid = exited.id();
    assert!(exited.wait().unwrap().success());
    let stages = ["energy.sock", "energy-meta.sock"]
        .map(|name| shared.place.runtime.join(format!(".{name}.{dead_pid}")));
    for stage in &stages {
        drop(UnixListener::bind(stage).unwrap());
    }
    let other_socket_stage = shared
        .place
        .runtime
        .join(format!(".energy-translator.sock.{dead_pid}"));
    drop(UnixListener::bind(&other_socket_stage).unwrap());

    let running = shared.start();
    assert!(!memory_stage.exists());
    assert_eq!(std::fs::read(&memory).unwrap(), kept);
    assert!(stages.iter().all(|stage| !stage.exists()));
    assert!(other_socket_stage.exists());
    assert_eq!(
        std::fs::read(&other_memory_stage).unwrap(),
        b"another Nexus's stage"
    );
    assert!(running.stop(EVENT_WAIT).success());
}

#[test]
fn a_second_daemon_does_not_discard_the_live_daemons_memory_stage() {
    let shared = SharedPlace::declared();
    let running = shared.start();
    let memory_stage = shared.place.state.join("energy.new");
    std::fs::write(&memory_stage, b"live daemon's stage").unwrap();
    let duplicate = DaemonProcess::spawn(SharedPlace::command(&shared.place).stderr(Stdio::null()));
    assert!(!duplicate.wait_for_exit(EVENT_WAIT).success());
    assert_eq!(
        std::fs::read(&memory_stage).unwrap(),
        b"live daemon's stage"
    );
    assert!(running.stop(EVENT_WAIT).success());
}

#[test]
fn a_second_daemon_cannot_clear_state_while_the_first_is_still_starting() {
    use energy_nexus_wire::MemoryPathing;
    use std::io::{Read, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::{Duration, Instant};

    let shared = SharedPlace::declared();
    let memory = shared.place.memory();
    // Hold the first daemon in its startup read, after taking the lock but
    // before publishing sockets. Opening the writer proves a reader is there.
    assert!(Command::new("mkfifo")
        .arg(&memory)
        .status()
        .unwrap()
        .success());
    let first = shared.begin_start(Stdio::inherit());
    let started = Instant::now();
    let mut writer = loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(nix::libc::O_NONBLOCK)
            .open(&memory)
        {
            Ok(writer) => break writer,
            Err(error)
                if error.raw_os_error() == Some(nix::libc::ENXIO)
                    && started.elapsed() < EVENT_WAIT =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("waiting for the first daemon's Memory read: {error}"),
        }
    };
    assert!(shared.own().iter().all(|socket| !socket.exists()));
    let stage = shared.place.state.join("energy.new");
    std::fs::write(&stage, b"stage belonging to first start").unwrap();
    let other = tempfile::tempdir().unwrap();
    let split = Place {
        runtime: other.path().into(),
        ..shared.place.clone()
    };
    let refuses_split_runtime = || {
        let mut second = DaemonProcess::spawn(SharedPlace::command(&split).stderr(Stdio::piped()));
        let mut errors = second.take_stderr().unwrap();
        assert!(!second.wait_for_exit(EVENT_WAIT).success());
        let mut report = String::new();
        errors.read_to_string(&mut report).unwrap();
        assert!(
            report.contains("AddrInUse") && report.contains("energy.lock"),
            "{report}"
        );
        assert!(!split.public().exists() && !split.meta().exists());
    };
    refuses_split_runtime();
    assert_eq!(
        std::fs::read(&stage).unwrap(),
        b"stage belonging to first start"
    );
    writer.write_all(PROOF_OF_CONCEPT_MEMORY).unwrap();
    drop(writer);
    let running = first.ready().0;
    assert!(!stage.exists());
    refuses_split_runtime();
    assert!(running.stop(EVENT_WAIT).success());
    // The lock is released by exit but its inode stays available to the next start.
    assert!(shared.place.state.join("energy.lock").is_file());
    assert!(shared.start().stop(EVENT_WAIT).success());
}

#[test]
fn a_daemon_reports_an_unlistable_runtime_and_still_starts() {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    let shared = SharedPlace::declared();
    let directory = &shared.place.runtime;
    let original = std::fs::metadata(directory).unwrap().permissions();
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o300)).unwrap();
    // A privileged test runner can list this directory despite its mode.
    if std::fs::read_dir(directory).is_ok() {
        std::fs::set_permissions(directory, original).unwrap();
        return;
    }
    let (running, errors) = shared.launch(Stdio::piped());
    std::fs::set_permissions(directory, original).unwrap();
    assert!(running.stop(EVENT_WAIT).success());
    let mut report = String::new();
    errors.unwrap().read_to_string(&mut report).unwrap();
    assert!(
        report.contains("energy-nexus: socket stage cleanup"),
        "{report}"
    );
    assert!(report.contains(directory.to_str().unwrap()), "{report}");
}

#[test]
fn a_daemon_refuses_when_it_cannot_discard_the_memory_stage() {
    use std::io::Read;

    let shared = SharedPlace::declared();
    let stage = shared.place.state.join("energy.new");
    std::fs::create_dir(&stage).unwrap();
    let mut daemon =
        DaemonProcess::spawn(SharedPlace::command(&shared.place).stderr(Stdio::piped()));
    let mut errors = daemon.take_stderr().unwrap();
    assert!(!daemon.wait_for_exit(EVENT_WAIT).success());
    let mut report = String::new();
    errors.read_to_string(&mut report).unwrap();
    assert!(report.contains("remove abandoned Memory stage"), "{report}");
    assert!(report.contains(stage.to_str().unwrap()), "{report}");
    assert!(stage.is_dir());
    assert!(shared.own().iter().all(|socket| !socket.exists()));
}

#[test]
fn a_stopped_daemon_removes_its_own_sockets_and_nothing_else() {
    let shared = SharedPlace::declared();
    let others = shared.others();
    let running = shared.start();
    assert!(shared.own().iter().all(|socket| socket.exists()));
    let status = running.stop(EVENT_WAIT);
    println!("daemon stopped by SIGTERM: {status}");
    assert!(status.success());
    assert!(shared.own().iter().all(|socket| !socket.exists()));
    assert!(others.iter().all(|other| other.exists()));
    assert!(shared.place.runtime.is_dir() && shared.place.state.is_dir());
}

#[test]
fn a_daemon_whose_place_is_absent_does_not_start_or_make_it() {
    let directory = tempfile::tempdir().unwrap();
    let place = Place {
        name: PlaceName("main".into()),
        runtime: directory.path().join("runtime"),
        state: directory.path().join("state"),
    };
    std::fs::create_dir(&place.state).unwrap();
    let daemon = DaemonProcess::spawn(SharedPlace::command(&place).stderr(Stdio::null()));
    assert!(!daemon.wait_for_exit(EVENT_WAIT).success());
    assert!(!place.runtime.exists());
}

#[test]
fn the_proof_of_concept_memory_moved_into_the_place_is_upgraded_and_served() {
    use energy_nexus_core::{Configuring, Memory, Remembering};
    use energy_nexus_wire::{Admission, MemoryPathing, Persisted};
    use std::io::Read;
    let shared = SharedPlace::declared();
    // activation-places.md step 3: memory.rkyv moved to <State>/energy.rkyv
    std::fs::write(shared.place.memory(), PROOF_OF_CONCEPT_MEMORY).unwrap();
    let (running, errors) = shared.launch(Stdio::piped());
    for socket in shared.own() {
        UnixStream::connect(&socket)
            .unwrap_or_else(|error| panic!("{} listens at readiness: {error}", socket.display()));
    }
    assert!(running.stop(EVENT_WAIT).success());
    let mut report = String::new();
    errors.unwrap().read_to_string(&mut report).unwrap();
    println!("daemon over the proof of concept memory:\n{report}");
    assert!(report.contains("upgraded from the archive written before the envelope"));
    assert!(report.contains("Codex Low { Mind energyNexus Secondary }"));
    assert!(report.contains("Claude Out { Psyche core Primary }"));
    assert!(
        report.contains("energy-nexus: target Codex SpendBy.{ 1762450320 100 } stated an instant"),
        "the target at an instant is logged with how it was carried"
    );
    assert!(report.contains(
        "carried as Even: the Week window of the latest reading does not hold that instant"
    ));
    assert!(
        report.contains("energy-nexus: window target Claude FableWeek dropped: a target is the provider's, for its Week and FableWeek windows; it was Even"),
        "a stored window target is dropped with a log line"
    );
    let bytes = std::fs::read(shared.place.memory()).unwrap();
    assert_eq!(&bytes[..8], b"ENXMEMRY");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 6);
    match Memory::admit(&shared.place.memory()).unwrap() {
        Admission::Admitted(memory) => {
            assert_eq!(memory.history().len(), 3);
            assert_eq!(memory.configuration().redeem_expiring.0 .0, 720);
            assert!(memory.configuration().reminder_vector.is_empty());
        }
        other => panic!("the upgraded memory is current, got {other:?}"),
    }
}

#[test]
fn a_daemon_over_a_foreign_memory_does_not_start_and_leaves_it() {
    use energy_nexus_wire::MemoryPathing;
    let shared = SharedPlace::declared();
    let foreign: Vec<u8> = (0..4096u32).map(|n| (n % 251) as u8).collect();
    std::fs::write(shared.place.memory(), &foreign).unwrap();
    let daemon = DaemonProcess::spawn(SharedPlace::command(&shared.place).stderr(Stdio::null()));
    assert!(!daemon.wait_for_exit(EVENT_WAIT).success());
    assert_eq!(std::fs::read(shared.place.memory()).unwrap(), foreign);
    assert_eq!(std::fs::read_dir(&shared.place.runtime).unwrap().count(), 0);
    assert!(shared.place.state.join("energy.lock").is_file());
    assert_eq!(std::fs::read_dir(&shared.place.state).unwrap().count(), 2);
}

#[test]
fn the_daemon_keeps_unreadable_legacy_programs_and_journals_them_at_each_start() {
    use energy_nexus_core::Memory;
    use energy_nexus_wire::{MemoryPathing, Persisted};
    use std::io::Read;

    let shared = SharedPlace::declared();
    let archive = shared.place.translator_memory();
    std::fs::write(&archive, []).unwrap();
    let start = || {
        let (running, errors) = shared.launch(Stdio::piped());
        assert!(running.stop(EVENT_WAIT).success());
        let mut report = String::new();
        errors.unwrap().read_to_string(&mut report).unwrap();
        assert!(report.contains("legacy Programs not carried:"));
        assert!(report.contains(archive.to_str().unwrap()));
        assert!(std::fs::read(&archive).unwrap().is_empty());
    };
    start();
    assert!(!shared.place.memory().exists());
    Memory::default().save(&shared.place.memory()).unwrap();
    start();
}
