//! Generated private Energy v1 Read signal, actor protocol and one emission.
#[path = "generated/emission.rs"]
mod emission;
#[path = "generated/ordinary.rs"]
mod ordinary;
#[path = "generated/records.rs"]
mod records;

pub use emission::*;
pub use ordinary::*;
pub use records::*;

pub const ETHOS: &str = include_str!("../ethos/ordinary.ethos");

impl signal::Contracted for Input {
    const CONTRACT_SOURCE: &'static str = ETHOS;
}

/// One private duplex frame stream over the two pipes of a child process.
/// It has no socket or route of its own.
pub struct Pipes<R, W>(pub R, pub W);

impl<R: std::io::Read, W> std::io::Read for Pipes<R, W> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buffer)
    }
}

impl<R, W: std::io::Write> std::io::Write for Pipes<R, W> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.1.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.1.flush()
    }
}
