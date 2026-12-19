//! Own test process: stopping it must not pause the other daemon scenarios.
mod support;

use std::os::unix::net::UnixDatagram;
use std::process::Command;

#[test]
fn an_interrupted_notify_receive_is_retried() {
    let (notify, sender) = UnixDatagram::pair().unwrap();
    let receiver = std::process::id().to_string();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            // Let recv block before STOP. Give the resumed recv time to return
            // EINTR before placing the readiness datagram in its queue.
            let resumed = Command::new("sh")
                .arg("-ec")
                .arg(
                    r#"
                    sleep 0.5
                    trap 'kill -CONT "$1"' EXIT
                    kill -STOP "$1"
                    sleep 0.2
                    kill -CONT "$1"
                    trap - EXIT
                    sleep 0.5
                    "#,
                )
                .arg("interrupt-notify")
                .arg(receiver)
                .status()
                .expect("start the process that interrupts recv");
            assert!(resumed.success(), "interrupt recv: {resumed}");
            sender.send(b"READY=1").unwrap();
        });
        support::wait_for_readiness(&notify);
    });
}
