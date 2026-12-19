//! At startup, the Nexus carries the legacy translator archive into Memory
//! before retiring it, unless current Memory already holds the settings.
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
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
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
    /// Open the only active Memory at this place. Configured Programs in
    /// current Memory take precedence. Otherwise a readable legacy archive
    /// is saved into Memory before it is retired.
    pub fn load_at(place: &Place) -> Result<OpenedMemory, MemoryRefusal> {
        let path = place.memory();
        let mut admission = Self::admit(&path)?;
        let archive = place.translator_memory();
        let (programs, report) = match legacy_programs(&archive) {
            Ok(programs) => (programs, ProgramsArchive::Absent),
            Err(refusal) => (None, ProgramsArchive::Unreadable(refusal)),
        };
        let readable = programs.is_some();
        let disposition = match &mut admission {
            Admission::Admitted(memory)
                if memory.configuration.programs != Programs::UNCONFIGURED =>
            {
                ArchiveDisposition::Superseded
            }
            Admission::Admitted(memory) => {
                if let Some(programs) = programs {
                    memory.save_programs(programs, &path)?;
                }
                ArchiveDisposition::Carried
            }
            Admission::Upgraded(_, upgrade) => {
                upgrade
                    .memory
                    .save_programs(programs.unwrap_or(Programs::UNCONFIGURED), &path)?;
                ArchiveDisposition::Carried
            }
            Admission::Absent => {
                if let Some(programs) = programs {
                    let mut memory = Self::default();
                    memory.save_programs(programs, &path)?;
                    admission = Admission::Admitted(memory);
                }
                ArchiveDisposition::Carried
            }
        };
        let programs_archive = if readable {
            ProgramsArchive::retire(archive, disposition)
        } else {
            report
        };
        Ok(OpenedMemory {
            admission,
            programs_archive,
        })
    }

    fn save_programs(&mut self, programs: Programs, path: &Path) -> Result<(), MemoryRefusal> {
        self.configuration.programs = programs;
        self.save(path)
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
