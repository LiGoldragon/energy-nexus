//! At the format-6 boundary, the Nexus reads the retired translator archive
//! and admits both stores in one commit. The retired file is never written.
use super::{Memory, Programs};
use energy_nexus_wire::{
    Admission, Earlier, Envelope, MemoryPathing, MemoryRefusal, Persisted, Place, Upgrade,
};
use meta_signal_energy_nexus::{ClaudeCredentials, CodexProgram};

impl Programs {
    pub const UNCONFIGURED: Self = Self {
        codex_program_option: None,
        claude_credentials_option: None,
    };
}

impl Memory {
    /// Open the only active Memory at this place. A format-6 file is already
    /// authoritative. Until that file has been saved, the old settings stay
    /// available for a retry if either admission or the save fails.
    pub fn load_at(place: &Place) -> Result<Admission<Self>, MemoryRefusal> {
        let path = place.memory();
        let mut admission = Self::admit(&path)?;
        match &mut admission {
            Admission::Admitted(_) => {}
            Admission::Upgraded(_, upgrade) => {
                upgrade.memory.configuration.programs =
                    legacy_programs(place)?.unwrap_or(Programs::UNCONFIGURED);
                upgrade.memory.save(&path)?;
            }
            Admission::Absent => {
                if let Some(programs) = legacy_programs(place)? {
                    let mut memory = Self::default();
                    memory.configuration.programs = programs;
                    memory.save(&path)?;
                    return Ok(Admission::Admitted(memory));
                }
            }
        }
        Ok(admission)
    }
}

fn legacy_programs(place: &Place) -> Result<Option<Programs>, MemoryRefusal> {
    let old = match LegacyPrograms::admit(&place.translator_memory())? {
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
