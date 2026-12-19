#![allow(
    dead_code,
    reason = "Each integration test uses a subset of this module"
)]

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::fd::OwnedFd;
use rustix::process::{pidfd_open, pidfd_send_signal, Pid, PidfdFlags, Signal};
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, Command, ExitStatus};
use std::time::Duration;

pub const EVENT_WAIT: Duration = Duration::from_secs(60);

/// Owns the daemon until it has exited and been reaped, even during unwind.
pub struct DaemonProcess(Child);

impl DaemonProcess {
    pub fn spawn(command: &mut Command) -> Self {
        Self(command.spawn().expect("start the test daemon"))
    }

    pub fn is_running(&mut self) -> bool {
        self.0.try_wait().expect("check the test daemon").is_none()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.0.stderr.take()
    }

    pub fn wait_for_exit(mut self, event_wait: Duration) -> ExitStatus {
        if let Some(status) = self.0.try_wait().expect("check the test daemon") {
            return status;
        }
        let process = self.process_descriptor();
        self.reap_after_exit(process, event_wait)
    }

    pub fn stop(mut self, event_wait: Duration) -> ExitStatus {
        assert!(self.is_running(), "the test daemon exited before shutdown");
        let process = self.process_descriptor();
        pidfd_send_signal(&process, Signal::TERM).expect("stop the test daemon");
        self.reap_after_exit(process, event_wait)
    }

    fn process_descriptor(&self) -> OwnedFd {
        pidfd_open(Pid::from_child(&self.0), PidfdFlags::empty())
            .expect("open the test daemon's process descriptor")
    }

    fn reap_after_exit(mut self, process: OwnedFd, event_wait: Duration) -> ExitStatus {
        let mut events = [PollFd::new(&process, PollFlags::IN)];
        let timeout = Timespec::try_from(event_wait).expect("represent the test event timeout");
        poll(&mut events, Some(&timeout)).expect("wait for the test daemon's exit");
        assert!(
            events[0].revents().contains(PollFlags::IN),
            "the test daemon did not exit within {event_wait:?}"
        );
        self.0.wait().expect("reap the test daemon")
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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
}
