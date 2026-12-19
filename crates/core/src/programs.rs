//! At startup, the Nexus fills missing provider paths from the legacy
//! translator archive before retiring it. Configured paths are kept.
use std::path::{Path, PathBuf};
use std::{fmt, io};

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
        outcome: io::Result<()>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum ArchiveDisposition {
    ExistingMemory(ProgramPathDispositions),
    NewMemory(ProgramPathDispositions),
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProgramPathDispositions {
    pub codex_program: PathDisposition<CodexProgram>,
    pub claude_credentials: PathDisposition<ClaudeCredentials>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum PathDisposition<ProviderPath> {
    Carried(ProviderPath),
    KeptFromMemory {
        archive_value_set_aside: Option<ProviderPath>,
    },
    AbsentInBoth,
}

impl ProgramPathDispositions {
    fn carried_path(&self) -> bool {
        matches!(self.codex_program, PathDisposition::Carried(_))
            || matches!(self.claude_credentials, PathDisposition::Carried(_))
    }
}

impl<ProviderPath> PathDisposition<ProviderPath> {
    fn journal(
        &self,
        f: &mut fmt::Formatter<'_>,
        name: &str,
        value: impl Fn(&ProviderPath) -> &str,
    ) -> fmt::Result {
        write!(f, "; {name}: ")?;
        match self {
            Self::Carried(path) => write!(f, "carried {:?} into Energy Memory", value(path)),
            Self::KeptFromMemory {
                archive_value_set_aside,
            } => {
                f.write_str("kept from Energy Memory")?;
                if let Some(path) = archive_value_set_aside {
                    write!(f, "; archive value {:?} set aside", value(path))?;
                }
                Ok(())
            }
            Self::AbsentInBoth => f.write_str("absent in both"),
        }
    }
}

impl ProgramsArchive {
    fn retire(path: PathBuf, disposition: ArchiveDisposition) -> Self {
        let outcome = match std::fs::remove_file(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            outcome => outcome,
        };
        Self::Retirement {
            path,
            disposition,
            outcome,
        }
    }
}

impl fmt::Display for ProgramsArchive {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absent => f.write_str("no legacy Programs archive"),
            Self::Unreadable(refusal) => write!(f, "legacy Programs not carried: {refusal}"),
            Self::Retirement {
                path,
                disposition,
                outcome,
            } => {
                write!(f, "legacy Programs {}", path.display())?;
                let paths = match disposition {
                    ArchiveDisposition::ExistingMemory(paths) => {
                        if !paths.carried_path() {
                            f.write_str(": superseded by current Energy Memory")?;
                        }
                        paths
                    }
                    ArchiveDisposition::NewMemory(paths) => {
                        f.write_str(": new Energy Memory")?;
                        paths
                    }
                };
                paths
                    .codex_program
                    .journal(f, "Codex program", |path| &path.0)?;
                paths
                    .claude_credentials
                    .journal(f, "Claude credentials", |path| &path.0)?;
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

    fn carry_missing(&mut self, legacy: Self) -> ProgramPathDispositions {
        ProgramPathDispositions {
            codex_program: carry_path(&mut self.codex_program_option, legacy.codex_program_option),
            claude_credentials: carry_path(
                &mut self.claude_credentials_option,
                legacy.claude_credentials_option,
            ),
        }
    }
}

fn carry_path<ProviderPath: Clone>(
    current: &mut Option<ProviderPath>,
    legacy: Option<ProviderPath>,
) -> PathDisposition<ProviderPath> {
    match (current, legacy) {
        (current @ None, Some(path)) => {
            *current = Some(path.clone());
            PathDisposition::Carried(path)
        }
        (Some(_), archive_value_set_aside) => PathDisposition::KeptFromMemory {
            archive_value_set_aside,
        },
        (None, None) => PathDisposition::AbsentInBoth,
    }
}

impl Memory {
    /// Open the only active Memory at this place. A readable legacy archive
    /// fills only missing provider paths. A carry is saved before retirement.
    pub fn load_at(place: &Place) -> Result<OpenedMemory, MemoryRefusal> {
        let path = place.memory();
        let mut admission = Self::admit(&path)?;
        let archive = place.translator_memory();
        let (programs, report) = match legacy_programs(&archive) {
            Ok(programs) => (programs, ProgramsArchive::Absent),
            Err(refusal) => (None, ProgramsArchive::Unreadable(refusal)),
        };
        let disposition = match (&mut admission, programs) {
            (Admission::Admitted(memory), Some(programs)) => {
                let paths = memory.configuration.programs.carry_missing(programs);
                if paths.carried_path() {
                    memory.save(&path)?;
                }
                Some(ArchiveDisposition::ExistingMemory(paths))
            }
            (Admission::Upgraded(_, upgrade), programs) => {
                let paths = programs.map(|programs| {
                    upgrade
                        .memory
                        .configuration
                        .programs
                        .carry_missing(programs)
                });
                upgrade.memory.save(&path)?;
                paths.map(ArchiveDisposition::ExistingMemory)
            }
            (Admission::Absent, Some(programs)) => {
                let mut memory = Self::default();
                let paths = memory.configuration.programs.carry_missing(programs);
                memory.save(&path)?;
                admission = Admission::Admitted(memory);
                Some(ArchiveDisposition::NewMemory(paths))
            }
            (_, None) => None,
        };
        let programs_archive = disposition.map_or(report, |disposition| {
            ProgramsArchive::retire(archive, disposition)
        });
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

#[cfg(test)]
mod tests {
    use super::*;
    use energy_nexus_wire::PlaceName;

    #[test]
    fn an_empty_archive_is_retired_without_superseding_absent_memory() {
        let root = tempfile::tempdir().unwrap();
        let place = Place {
            name: PlaceName("test".into()),
            runtime: root.path().into(),
            state: root.path().into(),
        };
        let archive = place.translator_memory();
        let empty = LegacyPrograms {
            codex_program: LegacyPath(None),
            flow_program: LegacyPath(None),
            claude_credentials: LegacyPath(None),
        };
        empty.save(&archive).unwrap();

        let opened = Memory::load_at(&place).unwrap();
        assert!(matches!(
            opened.programs_archive,
            ProgramsArchive::Retirement {
                disposition: ArchiveDisposition::NewMemory(ProgramPathDispositions {
                    codex_program: PathDisposition::AbsentInBoth,
                    claude_credentials: PathDisposition::AbsentInBoth,
                }),
                outcome: Ok(()),
                ..
            }
        ));
        let journal = opened.programs_archive.to_string();
        assert!(!journal.contains("superseded"));
        assert!(
            journal.contains("Codex program: absent in both; Claude credentials: absent in both")
        );
        assert!(!archive.exists());

        let Admission::Admitted(mut memory) = Memory::admit(&place.memory()).unwrap() else {
            panic!("the new Memory was not saved");
        };
        memory.configuration.programs.codex_program_option =
            Some(CodexProgram("/current/codex".into()));
        memory.save(&place.memory()).unwrap();
        empty.save(&archive).unwrap();
        let opened = Memory::load_at(&place).unwrap();
        assert!(matches!(
            opened.programs_archive,
            ProgramsArchive::Retirement {
                disposition: ArchiveDisposition::ExistingMemory(ProgramPathDispositions {
                    codex_program: PathDisposition::KeptFromMemory {
                        archive_value_set_aside: None
                    },
                    claude_credentials: PathDisposition::AbsentInBoth,
                }),
                outcome: Ok(()),
                ..
            }
        ));
        let journal = opened.programs_archive.to_string();
        assert!(journal.contains("superseded by current Energy Memory"));
        assert!(!journal.contains("set aside"));
        assert!(!archive.exists());
    }
}
