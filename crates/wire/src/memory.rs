//! Energy's memory file on disk: an envelope, then one rkyv archive. The
//! envelope is eight bytes naming the kind of file, the format version (u32,
//! little-endian) and the archive's length (u64, little-endian). A file of
//! the format before this one is read in its own layout; every other is
//! refused and left as it is.
use std::path::{Path, PathBuf};

/// The envelope of one kind of memory file: the bytes that open it and the
/// format version this build writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Envelope {
    pub magic: [u8; 8],
    pub version: u32,
}
/// Magic, version, archive length.
const HEADER: usize = 8 + 4 + 8;

/// Why a memory file was not read or not written. A refusal never changes
/// the file and never stands in for a memory created new.
#[derive(Debug)]
pub enum MemoryRefusal {
    /// The entry exists and could not be read: a directory, a dangling
    /// link, a file without permission.
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    /// Shorter than its envelope, or an archive whose length differs from the
    /// length the envelope declares.
    Truncated { path: PathBuf, found: u64 },
    /// It does not open with this kind's envelope.
    Unrecognized { path: PathBuf },
    /// The envelope names a format version this build does not read.
    UnsupportedVersion {
        path: PathBuf,
        found: u32,
        expected: u32,
    },
    /// The archive, or a rule its content must keep, is invalid.
    Payload { path: PathBuf, reason: String },
    /// The memory could not be written.
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
}
impl std::fmt::Display for MemoryRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read { path, source } => {
                write!(
                    formatter,
                    "memory {} could not be read: {source}",
                    path.display()
                )
            }
            Self::Truncated { path, found } => write!(
                formatter,
                "memory {} is not as long as its envelope declares ({found} bytes)",
                path.display()
            ),
            Self::Unrecognized { path } => {
                write!(formatter, "{} is no Energy memory", path.display())
            }
            Self::UnsupportedVersion {
                path,
                found,
                expected,
            } => write!(
                formatter,
                "memory {} has format version {found}; this build reads version {expected} and \
                 the one before it",
                path.display()
            ),
            Self::Payload { path, reason } => {
                write!(formatter, "memory {} is invalid: {reason}", path.display())
            }
            Self::Write { path, source } => {
                write!(
                    formatter,
                    "memory {} could not be written: {source}",
                    path.display()
                )
            }
        }
    }
}
impl std::error::Error for MemoryRefusal {}

/// What a memory path held.
#[derive(Debug)]
pub enum Admission<M> {
    /// No entry: the only case that makes a memory new, from the defaults.
    Absent,
    /// A memory of this format.
    Admitted(M),
    /// A memory of the format before this one, carried into this one.
    Upgraded(M),
}

/// A memory kept in one file under an envelope. The kind supplies its
/// envelope, its archive in this layout and the one before, and its rules.
pub trait Persisted: Sized {
    const ENVELOPE: Envelope;
    /// An archive of this format; the bytes are aligned to 16.
    fn from_archive(archive: &[u8]) -> Result<Self, String>;
    /// An archive of the format before this one; the bytes are aligned to 16.
    fn from_previous(archive: &[u8]) -> Result<Self, String>;
    fn to_archive(&self) -> Result<rkyv::util::AlignedVec, String>;
    /// The rules the content keeps, checked on every read and before every
    /// write, so a file this build writes is one it reads.
    fn validate(&self) -> Result<(), String>;

    /// Reads the path and changes nothing.
    fn admit(path: &Path) -> Result<Admission<Self>, MemoryRefusal> {
        let bytes = match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Admission::Absent)
            }
            Err(source) => Err(source),
            Ok(_) => std::fs::read(path),
        }
        .map_err(|source| MemoryRefusal::Read {
            path: path.to_owned(),
            source,
        })?;
        let truncated = MemoryRefusal::Truncated {
            path: path.to_owned(),
            found: bytes.len() as u64,
        };
        let payload = |reason: String| MemoryRefusal::Payload {
            path: path.to_owned(),
            reason,
        };
        if bytes.len() < HEADER {
            return Err(truncated);
        }
        if !bytes.starts_with(&Self::ENVELOPE.magic) {
            return Err(MemoryRefusal::Unrecognized {
                path: path.to_owned(),
            });
        }
        let found = u32::from_le_bytes(bytes[8..12].try_into().expect("four bytes"));
        let declared = u64::from_le_bytes(bytes[12..HEADER].try_into().expect("eight bytes"));
        let expected = Self::ENVELOPE.version;
        if found != expected && found + 1 != expected {
            return Err(MemoryRefusal::UnsupportedVersion {
                path: path.to_owned(),
                found,
                expected,
            });
        }
        if (bytes.len() - HEADER) as u64 != declared {
            return Err(truncated);
        }
        let mut archive = rkyv::util::AlignedVec::<16>::new();
        archive.extend_from_slice(&bytes[HEADER..]);
        let memory = if found == expected {
            Self::from_archive(&archive)
        } else {
            Self::from_previous(&archive)
        }
        .map_err(payload)?;
        memory.validate().map_err(payload)?;
        Ok(if found == expected {
            Admission::Admitted(memory)
        } else {
            Admission::Upgraded(memory)
        })
    }
    /// Writes the envelope and the archive to a sibling with extension
    /// `.new`, syncs it and renames it over the path. The Nexus is its
    /// memory's one writer.
    fn save(&self, path: &Path) -> Result<(), MemoryRefusal> {
        let payload = |reason| MemoryRefusal::Payload {
            path: path.to_owned(),
            reason,
        };
        self.validate().map_err(payload)?;
        let archive = self.to_archive().map_err(payload)?;
        let mut bytes = Vec::with_capacity(HEADER + archive.len());
        bytes.extend_from_slice(&Self::ENVELOPE.magic);
        bytes.extend_from_slice(&Self::ENVELOPE.version.to_le_bytes());
        bytes.extend_from_slice(&(archive.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&archive);
        let staged = path.with_extension("new");
        (|| {
            use std::io::Write;
            let mut file = std::fs::File::create(&staged)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            std::fs::rename(&staged, path)
        })()
        .map_err(|source| MemoryRefusal::Write {
            path: path.to_owned(),
            source,
        })
    }
}
