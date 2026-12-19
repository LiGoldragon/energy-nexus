//! At the format-6 boundary, the Nexus reads the retired translator archive
//! and admits both stores in one commit before retiring the old source.
use std::path::{Path, PathBuf};

use super::{Memory, Programs};
use energy_nexus_wire::{
    Admission, Earlier, Envelope, MemoryPathing, MemoryRefusal, Persisted, Place, Upgrade,
};
use signal_energy_nexus::{ClaudeCredentials, CodexProgram};

#[derive(Debug)]
pub struct OpenedMemory {
    pub admission: Admission<Memory>,
    pub programs_archive: ProgramsArchive,
}

#[derive(Debug)]
pub enum ProgramsArchive {
    Absent,
    Unreadable(MemoryRefusal),
    Retirement {
        path: PathBuf,
        disposition: ArchiveDisposition,
        outcome: std::io::Result<()>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ArchiveDisposition {
    Carried,
    Superseded,
}

impl ProgramsArchive {
    fn retire(path: PathBuf, disposition: ArchiveDisposition) -> Self {
        let outcome = match std::fs::remove_file(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => match disposition {
                ArchiveDisposition::Superseded => return Self::Absent,
                ArchiveDisposition::Carried => Ok(()),
            },
            outcome => outcome,
        };
        Self::Retirement {
            path,
            disposition,
            outcome,
        }
    }
}

impl std::fmt::Display for ProgramsArchive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Absent => f.write_str("no legacy Programs archive"),
            Self::Unreadable(refusal) => write!(f, "legacy Programs not carried: {refusal}"),
            Self::Retirement {
                path,
                disposition,
                outcome,
            } => {
                let disposition = match disposition {
                    ArchiveDisposition::Carried => "carried into Energy Memory",
                    ArchiveDisposition::Superseded => "superseded by current Energy Memory",
                };
                write!(f, "legacy Programs {}: {disposition}", path.display())?;
                match outcome {
                    Ok(()) => f.write_str("; retired"),
                    Err(error) => write!(f, "; could not retire: {error}"),
                }
            }
        }
    }
}

impl Programs {
    pub const UNCONFIGURED: Self = Self {
        codex_program_option: None,
        claude_credentials_option: None,
    };
}

impl Memory {
    /// Open the only active Memory at this place. A format-6 file is already
    /// authoritative. Otherwise the old settings stay available for a retry
    /// if admission or the combined save fails.
    pub fn load_at(place: &Place) -> Result<OpenedMemory, MemoryRefusal> {
        let path = place.memory();
        let mut admission = Self::admit(&path)?;
        let archive = place.translator_memory();
        if matches!(admission, Admission::Admitted(_)) {
            return Ok(OpenedMemory {
                admission,
                programs_archive: ProgramsArchive::retire(archive, ArchiveDisposition::Superseded),
            });
        }
        let (programs, report) = match legacy_programs(&archive) {
            Ok(programs) => (programs, ProgramsArchive::Absent),
            Err(refusal) => (None, ProgramsArchive::Unreadable(refusal)),
        };
        let carried = programs.is_some();
        if let Admission::Upgraded(_, upgrade) = &mut admission {
            upgrade.memory.configuration.programs = programs.unwrap_or(Programs::UNCONFIGURED);
            upgrade.memory.save(&path)?;
        } else if let Some(programs) = programs {
            let mut memory = Self::default();
            memory.configuration.programs = programs;
            memory.save(&path)?;
            admission = Admission::Admitted(memory);
        }
        let programs_archive = if carried {
            ProgramsArchive::retire(archive, ArchiveDisposition::Carried)
        } else {
            report
        };
        Ok(OpenedMemory {
            admission,
            programs_archive,
        })
    }
}

fn legacy_programs(path: &Path) -> Result<Option<Programs>, MemoryRefusal> {
    let old = match LegacyPrograms::admit(path)? {
        Admission::Absent => return Ok(None),
        Admission::Admitted(old) => old,
        Admission::Upgraded(_, upgrade) => upgrade.memory,
    };
    Ok(Some(Programs {
        codex_program_option: old.codex_program.0.map(CodexProgram),
        claude_credentials_option: old.claude_credentials.0.map(ClaudeCredentials),
    }))
}

// The previous writer wrapped each optional string in a one-field record.
// The Flow field stays in this frozen layout but is never carried: reminders
// already reach Flow over its socket.
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
struct LegacyPath(Option<String>);

#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize)]
struct LegacyPrograms {
    codex_program: LegacyPath,
    flow_program: LegacyPath,
    claude_credentials: LegacyPath,
}

impl Persisted for LegacyPrograms {
    const ENVELOPE: Envelope = Envelope {
        magic: *b"ENXTRNSL",
        version: 1,
    };
    type Uncarried = std::convert::Infallible;

    fn from_archive(archive: &[u8]) -> Result<Self, String> {
        rkyv::from_bytes::<Self, rkyv::rancor::Error>(archive).map_err(|error| error.to_string())
    }

    fn upgrade(earlier: Earlier, archive: &[u8]) -> Result<Upgrade<Self>, String> {
        match earlier {
            Earlier::Unenveloped => Self::from_archive(archive).map(|memory| Upgrade {
                memory,
                uncarried: Vec::new(),
            }),
            Earlier::Version(version) => Err(format!("no layout of format version {version}")),
        }
    }

    fn to_archive(&self) -> Result<rkyv::util::AlignedVec, String> {
        rkyv::to_bytes::<rkyv::rancor::Error>(self).map_err(|error| error.to_string())
    }

    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}
