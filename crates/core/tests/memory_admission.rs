//! Memory is read through its envelope. Only a missing entry makes a memory
//! new; the format before this one is carried, and every other file is
//! refused and left as it is.
use energy_nexus_core::{Configuring, Memory, Remembering};
use energy_nexus_wire::{Admission, MemoryRefusal, Persisted};
use meta_signal_energy_nexus::Set;
use signal_energy_nexus::{
    Allowed, ClaudeCredentials, CodexProgram, Expires, Instant, Level, Minutes, Percent, Provider,
    ResetStatus, Target,
};
use std::path::{Path, PathBuf};

/// `energy.rkyv` as energy-nexus 0.9.20 wrote it: one Codex reading taken
/// through a stand-in for `codex app-server`, then ten settings.
const VERSION_SIX: &[u8] = include_bytes!("fixtures/memory-6.rkyv");

fn written(directory: &Path, bytes: &[u8]) -> PathBuf {
    let path = directory.join("energy.rkyv");
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn only_a_missing_entry_is_a_memory_made_new() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("energy.rkyv");
    assert!(matches!(Memory::admit(&path), Ok(Admission::Absent)));
    assert!(!path.exists(), "admission writes nothing");
    std::os::unix::fs::symlink(directory.path().join("gone"), &path).unwrap();
    assert!(matches!(
        Memory::admit(&path),
        Err(MemoryRefusal::Read { .. })
    ));
}

#[test]
fn format_six_is_carried_with_its_settings_and_its_latest_readings() {
    let directory = tempfile::tempdir().unwrap();
    let path = written(directory.path(), VERSION_SIX);
    let Ok(Admission::Upgraded(memory)) = Memory::admit(&path) else {
        panic!("format 6 is carried: {:?}", Memory::admit(&path));
    };
    assert_eq!(std::fs::read(&path).unwrap(), VERSION_SIX);

    let latest = memory.latest(&Provider::Codex).unwrap();
    assert_eq!(latest.level, Level::Plenty);
    assert_eq!(latest.reading.allowed, Allowed(Some(true)));
    let used = |at: usize| latest.reading.window_vector[at].used.0;
    assert_eq!([used(0), used(1)], [Percent(12), Percent(34)]);
    let resets = latest.reading.reset_vector_option.as_ref().unwrap();
    assert_eq!(resets[0].expires, Expires(Some(Instant(1_799_000_000))));
    assert_eq!(resets[1].reset_status, ResetStatus::Redeemed);
    assert_eq!(
        resets[1].expires,
        Expires(None),
        "0 was written for a reset that does not expire"
    );
    assert!(memory.latest(&Provider::Claude).is_none());

    let held = memory.configuration();
    assert_eq!(held.redeem_expiring.0, Minutes(720));
    assert_eq!(held.baseline.0, Percent(20));
    assert_eq!(
        held.time_zone_option.as_ref().unwrap().0,
        "America/Mexico_City"
    );
    assert_eq!(held.schedule.0.len(), 1);
    assert_eq!(held.override_vector.len(), 1);
    assert_eq!(held.reminder_vector.len(), 1);
    assert!(held.targets.0.iter().any(|entry| {
        entry.provider == Provider::Codex
            && matches!(&entry.target, Target::SpendBy(spend) if spend.hours.0 == 12 && spend.percent.0 == 90)
    }));
    assert_eq!(
        held.programs.codex_program_option,
        Some(CodexProgram("/fixture/bin/codex".into()))
    );
    assert_eq!(
        held.programs.claude_credentials_option,
        Some(ClaudeCredentials("/fixture/credentials.json".into()))
    );

    // Saved, it is this format, and reads back the same.
    memory.save(&path).unwrap();
    let Ok(Admission::Admitted(again)) = Memory::admit(&path) else {
        panic!("a saved memory is admitted");
    };
    assert_eq!(again.latest_vector, memory.latest_vector);
    assert_eq!(again.configuration, memory.configuration);
}

#[test]
fn every_other_file_is_refused_and_left_as_it_is() {
    let directory = tempfile::tempdir().unwrap();
    let altered = |at: usize, byte: u8| {
        let mut bytes = VERSION_SIX.to_vec();
        bytes[at] = byte;
        bytes
    };
    let refusal = |bytes: &[u8]| {
        let path = written(directory.path(), bytes);
        let refusal = Memory::admit(&path).expect_err("refused");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        refusal
    };
    use MemoryRefusal::*;
    assert!(matches!(refusal(b""), Truncated { .. }));
    assert!(matches!(refusal(&VERSION_SIX[..100]), Truncated { .. }));
    assert!(matches!(refusal(&altered(0, b'X')), Unrecognized { .. }));
    for version in [5, 8] {
        assert!(matches!(
            refusal(&altered(8, version)),
            UnsupportedVersion { found, expected: 7, .. } if found == u32::from(version)
        ));
    }
    let mut garbage = VERSION_SIX.to_vec();
    garbage[20..].fill(0xff);
    assert!(matches!(refusal(&garbage), Payload { .. }));
}

#[test]
fn a_save_that_cannot_be_written_changes_nothing() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("energy.rkyv");
    let mut memory = Memory::default();
    memory.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    memory
        .configure(Set::RedeemExpiring(Minutes(5)), Instant(0))
        .unwrap();
    std::fs::create_dir(path.with_extension("new")).unwrap();
    assert!(matches!(
        memory.save(&path),
        Err(MemoryRefusal::Write { .. })
    ));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
