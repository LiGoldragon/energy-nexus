use std::io::{Read, Write};
mod memory;
pub use memory::{Admission, Envelope, MemoryRefusal, Persisted};

/// Writes journal lines under the process name supplied by its caller.
pub struct Journal {
    prefix: &'static str,
}

impl Journal {
    pub const fn new(prefix: &'static str) -> Self {
        Self { prefix }
    }

    pub fn write(&self, message: impl std::fmt::Display) {
        eprintln!("{}: {message}", self.prefix.trim_end());
    }
}

pub const CAPACITY: usize = 4 * 1024 * 1024;
pub trait Framing {
    fn read_frame(&mut self) -> std::io::Result<Vec<u8>>;
    fn write_frame(&mut self, bytes: &[u8]) -> std::io::Result<()>;
}
impl<T: Read + Write> Framing for T {
    fn read_frame(&mut self) -> std::io::Result<Vec<u8>> {
        let mut head = [0u8; 4];
        self.read_exact(&mut head)?;
        let size = u32::from_le_bytes(head) as usize;
        if size > CAPACITY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "frame too large",
            ));
        }
        let mut bytes = vec![0; size];
        self.read_exact(&mut bytes)?;
        Ok(bytes)
    }
    fn write_frame(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if bytes.len() > CAPACITY {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "frame too large",
            ));
        }
        self.write_all(&(bytes.len() as u32).to_le_bytes())?;
        self.write_all(bytes)?;
        self.flush()
    }
}
pub trait SocketPathing {
    fn public(&self) -> std::path::PathBuf;
    fn meta(&self) -> std::path::PathBuf;
    fn emission(&self) -> std::path::PathBuf;
    fn public_translator(&self) -> std::path::PathBuf;
    fn meta_translator(&self) -> std::path::PathBuf;
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceName(pub String);
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub name: PlaceName,
    pub runtime: std::path::PathBuf,
    pub state: std::path::PathBuf,
}
impl Place {
    pub fn resolve(name: PlaceName) -> Result<Self, String> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(std::path::PathBuf::from)
            .ok_or("XDG_RUNTIME_DIR is unset")?
            .join("nexus")
            .join(&name.0);
        let state_root = std::env::var_os("XDG_STATE_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| std::path::PathBuf::from(home).join(".local/state"))
            })
            .ok_or("HOME and XDG_STATE_HOME are unset")?;
        Ok(Self {
            state: state_root.join("nexus").join(&name.0),
            runtime,
            name,
        })
    }
}
impl SocketPathing for Place {
    fn public(&self) -> std::path::PathBuf {
        self.runtime.join("energy.sock")
    }
    fn meta(&self) -> std::path::PathBuf {
        self.runtime.join("energy-meta.sock")
    }
    fn emission(&self) -> std::path::PathBuf {
        self.runtime.join("energy-emission.sock")
    }
    fn public_translator(&self) -> std::path::PathBuf {
        self.runtime.join("energy-translator.sock")
    }
    fn meta_translator(&self) -> std::path::PathBuf {
        self.runtime.join("energy-meta-translator.sock")
    }
}
/// The files Energy keeps in its place's State, each under Energy's own name:
/// the place is shared with every other Nexus at it.
pub trait MemoryPathing {
    /// `<State>/energy.rkyv`: the daemon's Memory.
    fn memory(&self) -> std::path::PathBuf;
    /// `<State>/energy.lock`: the daemon's lifetime lock on State.
    fn memory_lock(&self) -> std::path::PathBuf {
        self.memory().with_extension("lock")
    }
}

impl MemoryPathing for Place {
    fn memory(&self) -> std::path::PathBuf {
        self.state.join("energy.rkyv")
    }
}
/// A place's two directories are declared by the environment and belong to
/// no Nexus: a process at the place finds them, and never makes or removes
/// them.
pub trait Declared {
    /// Both directories exist; otherwise the process does not start.
    fn confirm(&self) -> std::io::Result<()>;
}
impl Declared for Place {
    fn confirm(&self) -> std::io::Result<()> {
        for directory in [&self.runtime, &self.state] {
            if !directory.is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!(
                        "place {}: {} is not a directory; the place is declared by the environment",
                        self.name.0,
                        directory.display()
                    ),
                ));
            }
        }
        Ok(())
    }
}
/// A socket placed at its name in the place's runtime directory only once it
/// listens, as every Nexus at a place places its sockets: bound beside its
/// name with `.new` added, its mode set to `0600`, then renamed to its name
/// (rename(2) is atomic). A peer waiting for the socket waits on its name moved
/// in (`IN_MOVED_TO`) and connects at once. A socket nobody accepts on, left by
/// a process that ended, is replaced; one that accepts is refused.
pub trait PlacesSocket {
    fn place_socket(&self) -> std::io::Result<std::os::unix::net::UnixListener>;
}
impl PlacesSocket for std::path::Path {
    fn place_socket(&self) -> std::io::Result<std::os::unix::net::UnixListener> {
        use std::io::ErrorKind;
        use std::os::unix::fs::PermissionsExt;
        match std::os::unix::net::UnixStream::connect(self) {
            Ok(_) => {
                return Err(std::io::Error::new(
                    ErrorKind::AddrInUse,
                    format!("socket {} is already accepting connections", self.display()),
                ))
            }
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::NotFound | ErrorKind::ConnectionRefused
                ) => {}
            Err(error) => return Err(error),
        }
        let staged = self.with_extension("sock.new");
        match std::fs::remove_file(&staged) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = std::os::unix::net::UnixListener::bind(&staged)?;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o600))?;
        std::fs::rename(&staged, self)?;
        Ok(listener)
    }
}
/// The connections of one socket, each served on a thread of its own.
pub trait ServesEach {
    /// Runs for as long as the process does: a failed accept, or a thread that
    /// cannot be made, ends the process with its error.
    fn serve_each(
        self,
        journal: Journal,
        serve: impl Fn(std::os::unix::net::UnixStream) + Clone + Send + 'static,
    ) -> !;
}
impl ServesEach for std::os::unix::net::UnixListener {
    fn serve_each(
        self,
        journal: Journal,
        serve: impl Fn(std::os::unix::net::UnixStream) + Clone + Send + 'static,
    ) -> ! {
        loop {
            let served = self.accept().and_then(|(stream, _)| {
                let serve = serve.clone();
                std::thread::Builder::new().spawn(move || serve(stream))
            });
            if let Err(error) = served {
                journal.write(format_args!("a connection was not served: {error}"));
                std::process::exit(1);
            }
        }
    }
}
/// systemd's readiness protocol: a unit of Type=notify has started once its
/// main process sends `READY=1` to the datagram socket `NOTIFY_SOCKET`
/// names, a path or, after `@`, an abstract name.
pub struct Readiness;
pub trait AnnouncesReadiness {
    /// Sends `READY=1` to `$NOTIFY_SOCKET` when it is set; does nothing when
    /// it is not. Called once every socket the process serves is bound.
    fn announce_ready() -> std::io::Result<()>;
}
impl AnnouncesReadiness for Readiness {
    fn announce_ready() -> std::io::Result<()> {
        use std::os::linux::net::SocketAddrExt;
        use std::os::unix::net::{SocketAddr, UnixDatagram};
        let Some(target) = std::env::var_os("NOTIFY_SOCKET") else {
            return Ok(());
        };
        let address = match target.as_encoded_bytes().strip_prefix(b"@") {
            Some(name) => SocketAddr::from_abstract_name(name),
            None => SocketAddr::from_pathname(std::path::Path::new(&target)),
        }?;
        UnixDatagram::unbound()?.send_to_addr(b"READY=1", &address)?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::{MemoryPathing, Place, PlaceName, PlacesSocket, SocketPathing};

    fn place(directory: &std::path::Path) -> Place {
        Place {
            name: PlaceName("main".into()),
            runtime: directory.join("runtime"),
            state: directory.join("state"),
        }
    }

    #[test]
    fn energy_files_in_a_shared_place_carry_energy_names() {
        let place = place(std::path::Path::new("/place"));
        assert_eq!(
            place.memory(),
            std::path::Path::new("/place/state/energy.rkyv")
        );
        assert_eq!(
            place.memory_lock(),
            std::path::Path::new("/place/state/energy.lock")
        );
        assert_eq!(
            place.public(),
            std::path::Path::new("/place/runtime/energy.sock")
        );
    }

    fn names(directory: &std::path::Path) -> Vec<String> {
        let mut names = std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn a_socket_appears_at_its_name_listening_and_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let runtime = tempfile::tempdir().unwrap();
        let name = runtime.path().join("energy.sock");
        // A stage left by a process that ended is no obstacle.
        std::fs::write(runtime.path().join("energy.sock.new"), "").unwrap();
        let _listener = name.place_socket().unwrap();
        let mode = std::fs::metadata(&name).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        std::os::unix::net::UnixStream::connect(&name).expect("the name listens");
        assert_eq!(names(runtime.path()), ["energy.sock"]);
    }

    #[test]
    fn a_socket_nobody_accepts_on_is_replaced_and_a_live_one_refused() {
        let runtime = tempfile::tempdir().unwrap();
        let name = runtime.path().join("energy.sock");
        drop(name.place_socket().unwrap());
        assert!(std::os::unix::net::UnixStream::connect(&name).is_err());
        let _listener = name.place_socket().unwrap();
        std::os::unix::net::UnixStream::connect(&name).expect("the replacement listens");
        assert!(name.place_socket().is_err(), "a live socket is refused");
        std::os::unix::net::UnixStream::connect(&name).expect("the live socket still listens");
        assert_eq!(names(runtime.path()), ["energy.sock"]);
    }

    #[test]
    fn an_absent_place_is_refused_and_not_made() {
        use super::Declared;
        let directory = tempfile::tempdir().unwrap();
        let place = place(directory.path());
        assert!(place.confirm().is_err());
        assert!(!place.runtime.exists() && !place.state.exists());
        std::fs::create_dir(&place.runtime).unwrap();
        std::fs::create_dir(&place.state).unwrap();
        assert!(place.confirm().is_ok());
    }
}
