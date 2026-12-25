//! The translator at a place shared with other Nexuses: it finds the place's
//! directories, makes only its own sockets in them, announces readiness
//! once they listen, and removes only those sockets when it is stopped.
//! The waits for READY=1, the readiness failure line, the emission reply,
//! and the child's exit are bounded by EVENT_WAIT.
use energy_nexus_wire::{Place, PlaceName, SocketPathing};
use nix::sys::signal::{kill, Signal};
use nix::unistd::Pid;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::process::{Child, ChildStderr, Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const TRANSLATOR: &str = env!("CARGO_BIN_EXE_energy-translator");
/// How long a test waits for any one event before it fails.
const EVENT_WAIT: Duration = Duration::from_secs(60);

struct SharedPlace {
    _directory: tempfile::TempDir,
    place: Place,
}
/// A started translator: its pid and its exit, handed over by the thread that
/// waits on it.
struct Running {
    pid: Pid,
    exit: mpsc::Receiver<ExitStatus>,
}
impl Running {
    fn started(mut child: Child) -> Self {
        let pid = Pid::from_raw(child.id() as i32);
        let (exited, exit) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = exited.send(child.wait().unwrap());
        });
        Self { pid, exit }
    }
    /// The exit, or the translator killed and the test failed after EVENT_WAIT.
    fn exit(self) -> ExitStatus {
        match self.exit.recv_timeout(EVENT_WAIT) {
            Ok(status) => status,
            Err(error) => {
                let _ = kill(self.pid, Signal::SIGKILL);
                panic!("the translator did not exit within {EVENT_WAIT:?}: {error}")
            }
        }
    }
    /// Stops the translator as systemd does, and waits for its exit.
    fn stop(self) -> ExitStatus {
        kill(self.pid, Signal::SIGTERM).unwrap();
        self.exit()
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
        vec![
            self.place.public_translator(),
            self.place.meta_translator(),
            self.place.emission(),
        ]
    }
    /// Files of other processes and Nexuses at the same place.
    fn others(&self) -> Vec<std::path::PathBuf> {
        let others = vec![
            self.place.public(),
            self.place.runtime.join("flow.sock"),
            self.place.state.join("flow.sema"),
        ];
        for other in &others {
            std::fs::write(other, "another's").unwrap();
        }
        others
    }
    fn command(place: &Place) -> Command {
        let mut command = Command::new(TRANSLATOR);
        command
            .arg(&place.name.0)
            .arg(&place.runtime)
            .arg(&place.state)
            .stdin(Stdio::null());
        command
    }
    /// Starts the translator with the notify socket systemd would give it, and
    /// returns once it announced READY=1.
    fn start(&self) -> Running {
        self.launch(Stdio::inherit()).0
    }
    fn launch(&self, stderr: Stdio) -> (Running, Option<ChildStderr>) {
        let notify_directory = tempfile::tempdir().unwrap();
        let notify_path = notify_directory.path().join("notify.sock");
        let notify = UnixDatagram::bind(&notify_path).unwrap();
        notify.set_read_timeout(Some(EVENT_WAIT)).unwrap();
        let mut child = Self::command(&self.place)
            .env("NOTIFY_SOCKET", &notify_path)
            .stderr(stderr)
            .spawn()
            .unwrap();
        let errors = child.stderr.take();
        let running = Running::started(child);
        let mut message = [0_u8; 64];
        match notify.recv(&mut message) {
            Ok(length) => assert_eq!(&message[..length], b"READY=1"),
            Err(error) => {
                let _ = kill(running.pid, Signal::SIGKILL);
                panic!("the translator announced no readiness: {error}");
            }
        }
        (running, errors)
    }
}

#[test]
fn a_translator_announces_readiness_once_its_sockets_listen() {
    let shared = SharedPlace::declared();
    let running = shared.start();
    for socket in shared.own() {
        UnixStream::connect(&socket)
            .unwrap_or_else(|error| panic!("{} listens at readiness: {error}", socket.display()));
    }
    assert!(running.stop().success());
}

#[test]
fn a_missing_notify_socket_is_reported_in_the_translators_journal() {
    use std::io::{BufRead, BufReader};
    use std::os::fd::OwnedFd;

    let shared = SharedPlace::declared();
    let notify_path = shared.place.runtime.join("notify.sock");
    let (errors, journal) = UnixStream::pair().unwrap();
    errors.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    let child = SharedPlace::command(&shared.place)
        .env("NOTIFY_SOCKET", notify_path)
        .stderr(Stdio::from(OwnedFd::from(journal)))
        .spawn()
        .unwrap();
    let running = Running::started(child);

    let mut report = String::new();
    let received = BufReader::new(&errors).read_line(&mut report);
    assert!(running.stop().success());
    received.expect("read the translator's readiness failure");
    assert!(
        report.starts_with("energy-translator: readiness not announced: "),
        "{report:?}"
    );
}

#[test]
fn a_failed_claude_reading_is_reported_in_the_translators_journal() {
    use energy_nexus_emission::{
        Cause, ClaudeUsage, Emission, Failure, Input, Observation, Outcome, Output,
    };
    use energy_nexus_wire::Framing;
    use signal::{ByteViewable, Restorable, Signal, Signalizable};
    use signal_energy_nexus::ClaudeCredentials;
    use std::io::Read;

    let shared = SharedPlace::declared();
    // The credentials path is absent, so the reading fails before an HTTP call.
    let credentials = shared.place.state.join("claude-credentials.json");
    let request = Input::Emit(Emission::ClaudeUsage(ClaudeUsage {
        claude_credentials: ClaudeCredentials(credentials.to_str().unwrap().to_owned()),
    }))
    .signalize()
    .unwrap();

    let (running, errors) = shared.launch(Stdio::piped());
    let reply = (|| {
        let mut socket = UnixStream::connect(shared.place.emission())?;
        socket.set_read_timeout(Some(EVENT_WAIT))?;
        socket.set_write_timeout(Some(EVENT_WAIT))?;
        socket.write_frame(request.bytes())?;
        socket.read_frame()
    })();
    assert!(running.stop().success());

    let reply = Signal::<Output>::from(reply.unwrap()).restore().unwrap();
    assert_eq!(
        reply,
        Output::Emitted(Outcome::ClaudeUsageObserved(Observation::Failure(
            Failure::of(Cause::CredentialsUnreadable)
        )))
    );
    let mut report = String::new();
    errors.unwrap().read_to_string(&mut report).unwrap();
    assert_eq!(report.lines().count(), 1, "{report:?}");
    assert!(
        report.starts_with("energy-translator: Claude reading failed: ")
            && report.contains("CredentialsUnreadable"),
        "{report:?}"
    );
}

#[test]
fn socket_cleanup_reports_use_the_translators_journal_prefix() {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    let shared = SharedPlace::declared();
    let directory = &shared.place.runtime;
    let original = std::fs::metadata(directory).unwrap().permissions();
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o300)).unwrap();
    if std::fs::read_dir(directory).is_ok() {
        // A privileged runner can list the directory despite its mode.
        std::fs::set_permissions(directory, original).unwrap();
        return;
    }
    let (running, errors) = shared.launch(Stdio::piped());
    std::fs::set_permissions(directory, original).unwrap();
    assert!(running.stop().success());
    let mut journal = String::new();
    errors.unwrap().read_to_string(&mut journal).unwrap();
    let lines: Vec<_> = journal.lines().collect();
    assert_eq!(lines.len(), shared.own().len(), "{journal}");
    assert!(
        lines.iter().all(
            |line| line.starts_with("energy-translator: socket stage cleanup at ")
                && line.contains(directory.to_str().unwrap())
        ),
        "{journal}"
    );
}

#[test]
fn a_translator_discards_its_abandoned_socket_stages() {
    use std::os::unix::net::UnixListener;

    let shared = SharedPlace::declared();
    let mut exited = Command::new("sh").args(["-c", "exit 0"]).spawn().unwrap();
    let dead_pid = exited.id();
    assert!(exited.wait().unwrap().success());
    let stages = [
        "energy-translator.sock",
        "energy-meta-translator.sock",
        "energy-emission.sock",
    ]
    .map(|name| shared.place.runtime.join(format!(".{name}.{dead_pid}")));
    for stage in &stages {
        drop(UnixListener::bind(stage).unwrap());
    }
    let daemon_stage = shared
        .place
        .runtime
        .join(format!(".energy.sock.{dead_pid}"));
    drop(UnixListener::bind(&daemon_stage).unwrap());

    let running = shared.start();
    assert!(stages.iter().all(|stage| !stage.exists()));
    assert!(daemon_stage.exists());
    assert!(running.stop().success());
}

#[test]
fn a_stopped_translator_removes_its_own_sockets_and_nothing_else() {
    let shared = SharedPlace::declared();
    let others = shared.others();
    let running = shared.start();
    assert!(shared.own().iter().all(|socket| socket.exists()));
    let status = running.stop();
    println!("translator stopped by SIGTERM: {status}");
    assert!(status.success());
    assert!(shared.own().iter().all(|socket| !socket.exists()));
    assert!(others.iter().all(|other| other.exists()));
    assert!(shared.place.runtime.is_dir() && shared.place.state.is_dir());
}

#[test]
fn a_translator_whose_place_is_absent_does_not_start_or_make_it() {
    let directory = tempfile::tempdir().unwrap();
    let place = Place {
        name: PlaceName("main".into()),
        runtime: directory.path().join("runtime"),
        state: directory.path().join("state"),
    };
    std::fs::create_dir(&place.state).unwrap();
    let child = SharedPlace::command(&place)
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    assert!(!Running::started(child).exit().success());
    assert!(!place.runtime.exists());
}

#[test]
fn the_translator_does_not_open_its_retired_memory() {
    use energy_nexus_wire::MemoryPathing;
    let shared = SharedPlace::declared();
    let path = shared.place.translator_memory();
    let contents = b"a file that is not an archive";
    std::fs::write(&path, contents).unwrap();
    let running = shared.start();
    assert_eq!(std::fs::read(&path).unwrap(), contents);
    assert!(running.stop().success());
}

#[test]
fn a_configured_greeting_wait_is_taken_at_start_and_a_bad_one_keeps_the_translator_from_starting() {
    let shared = SharedPlace::declared();
    // Whole seconds as the optional fourth argument: the translator starts.
    let notify_directory = tempfile::tempdir().unwrap();
    let notify_path = notify_directory.path().join("notify.sock");
    let notify = UnixDatagram::bind(&notify_path).unwrap();
    notify.set_read_timeout(Some(EVENT_WAIT)).unwrap();
    let child = SharedPlace::command(&shared.place)
        .arg("5")
        .env("NOTIFY_SOCKET", &notify_path)
        .spawn()
        .unwrap();
    let running = Running::started(child);
    let mut message = [0_u8; 64];
    let length = notify
        .recv(&mut message)
        .expect("readiness with a configured wait");
    assert_eq!(&message[..length], b"READY=1");
    assert!(running.stop().success());
    // Zero and anything that is not whole seconds are refused before any
    // socket is placed.
    for refused in ["0", "1.5", "soon"] {
        let output = SharedPlace::command(&shared.place)
            .arg(refused)
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{refused:?} is refused");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("greeting wait"), "{refused:?}: {stderr}");
        for socket in shared.own() {
            assert!(
                !socket.exists(),
                "{refused:?}: {} was placed",
                socket.display()
            );
        }
    }
}
