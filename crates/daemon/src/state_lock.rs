use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// The daemon's exclusive ownership of State, from startup through exit.
/// The lock file stays in place so every start locks the same inode.
pub struct StateLock {
    _file: File,
}

impl StateLock {
    pub fn take(memory: &Path) -> io::Result<Self> {
        let path = memory.with_extension("lock");
        let failure = |error: io::Error| {
            io::Error::new(
                error.kind(),
                format!("State lock {}: {error}", path.display()),
            )
        };
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .map_err(failure)?;
        // File::try_lock takes flock(LOCK_EX | LOCK_NB) on Linux.
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(TryLockError::WouldBlock) => Err(io::Error::new(
                ErrorKind::AddrInUse,
                format!("State lock {} is already held by a daemon", path.display()),
            )),
            Err(TryLockError::Error(error)) => Err(failure(error)),
        }
    }
}
