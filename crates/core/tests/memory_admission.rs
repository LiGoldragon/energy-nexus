//! Memory is read through its envelope. Only a missing entry makes a memory
//! new; the archive written before the envelope and an envelope of format
//! versions 1 through 5 are upgraded on open; a damaged or foreign file is
//! refused and left as it is. Only format 5 already names a Flow faculty
//! and can carry its reminders.

use std::path::{Path, PathBuf};

use energy_nexus_core::{
    addressed, earlier, unversioned, version1, version2, version3, version4, ArchiveDisposition,
    Carry, Configuring, Memory, NotCarried, OpenedMemory, PathDisposition, ProgramPathDispositions,
    Programs, ProgramsArchive, RedeemExpiring, RedeemUsedAtLeast, Remembering, UnmappedReminder,
};
use energy_nexus_test_fixtures::PROOF_OF_CONCEPT_MEMORY;
use energy_nexus_wire::{
    Admission, Earlier, MemoryPathing, MemoryRefusal, Persisted, Place, PlaceName,
};
use meta_signal_energy_nexus::{ProviderTarget, Set};
use signal_energy_nexus::{
    ClaudeCredentials, CodexProgram, Instant, Level, Minutes, Name, Percent, Provider, Target,
    Threshold,
};

struct Root(PathBuf);

impl Root {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("energy-memory-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("test root");
        Self(path)
    }
    fn memory(&self) -> PathBuf {
        self.0.join("energy.rkyv")
    }
    fn place(&self) -> Place {
        Place {
            name: PlaceName("test".into()),
            runtime: self.0.clone(),
            state: self.0.clone(),
        }
    }
    fn open(&self) -> Result<Admission<Memory>, MemoryRefusal> {
        Memory::load_at(&self.place()).map(|opened| opened.admission)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(
            self.memory(),
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        );
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const VERSION_FIVE: &[u8] = include_bytes!("fixtures/energy-v5-c827bd9.rkyv");
const PROGRAMS_V1: &[u8] = include_bytes!("fixtures/energy-translator-v1-c827bd9.rkyv");
const PROGRAMS_BARE: &[u8] = include_bytes!("fixtures/energy-translator-e5722529.rkyv");

fn enveloped_programs() -> Programs {
    Programs {
        codex_program_option: Some(CodexProgram("/fixture/bin/codex".into())),
        claude_credentials_option: Some(ClaudeCredentials(
            "/fixture/claude-credentials.json".into(),
        )),
    }
}

#[test]
fn version_five_and_the_retired_programs_are_carried_in_one_commit() {
    let root = Root::new("programs-v1");
    let place = root.place();
    std::fs::write(place.memory(), VERSION_FIVE).unwrap();
    std::fs::write(place.translator_memory(), PROGRAMS_V1).unwrap();
    let OpenedMemory {
        admission: Admission::Upgraded(Earlier::Version(5), upgrade),
        programs_archive:
            ProgramsArchive::Retirement {
                disposition:
                    ArchiveDisposition::ExistingMemory(ProgramPathDispositions {
                        codex_program: PathDisposition::Carried(_),
                        claude_credentials: PathDisposition::Carried(_),
                    }),
                outcome: Ok(()),
                ..
            },
    } = Memory::load_at(&place).unwrap()
    else {
        panic!("format 5 must upgrade");
    };
    assert!(upgrade.uncarried.is_empty());
    let mut memory = upgrade.memory;
    assert_eq!(memory.history().len(), 1);
    assert_eq!(memory.history()[0].at.0, Instant(1_800_000_000));
    assert_eq!(memory.configuration.baseline.0, Percent(87));
    let [reminder] = memory.configuration.reminder_vector.as_slice() else {
        panic!("the faculty reminder must be carried");
    };
    assert_eq!(reminder.recipient.0.role, flow_ethos::Role::Code);
    assert_eq!(
        reminder.recipient.0.domain,
        flow_ethos::OpenEnum::named("energyNexus", ()).unwrap()
    );
    assert_eq!(memory.configuration.programs, enveloped_programs());
    assert!(!place.translator_memory().exists());
    memory
        .configure(
            Set::ClaudeCredentials(ClaudeCredentials("/fixture/new-credentials".into())),
            Instant(1_800_000_000),
        )
        .unwrap();
    memory.save(&place.memory()).unwrap();
    std::fs::write(place.translator_memory(), PROGRAMS_V1).unwrap();
    let again = Memory::load_at(&place).unwrap();
    assert!(matches!(again.admission, Admission::Admitted(saved) if saved == memory));
    assert!(matches!(
        again.programs_archive,
        ProgramsArchive::Retirement {
            disposition: ArchiveDisposition::ExistingMemory(ProgramPathDispositions {
                codex_program: PathDisposition::KeptFromMemory {
                    archive_value_set_aside: Some(_)
                },
                claude_credentials: PathDisposition::KeptFromMemory {
                    archive_value_set_aside: Some(_)
                },
            }),
            outcome: Ok(()),
            ..
        }
    ));
    assert!(again
        .programs_archive
        .to_string()
        .contains("superseded by current Energy Memory"));
    assert!(!place.translator_memory().exists());
}

#[test]
fn bare_programs_can_seed_memory_when_no_provider_reading_has_been_saved() {
    let root = Root::new("programs-bare");
    let place = root.place();
    std::fs::write(place.translator_memory(), PROGRAMS_BARE).unwrap();
    let OpenedMemory {
        admission: Admission::Admitted(memory),
        programs_archive:
            ProgramsArchive::Retirement {
                disposition:
                    ArchiveDisposition::NewMemory(ProgramPathDispositions {
                        codex_program: PathDisposition::Carried(_),
                        claude_credentials: PathDisposition::Carried(_),
                    }),
                outcome: Ok(()),
                ..
            },
    } = Memory::load_at(&place).unwrap()
    else {
        panic!("the settings need Memory even when no reading has been taken");
    };
    assert!(memory.history().is_empty());
    assert_eq!(
        memory.configuration.programs.claude_credentials_option,
        Some(ClaudeCredentials(
            "/home/li/.claude/.credentials.json".into()
        ))
    );
    assert_eq!(
        memory.configuration.programs.codex_program_option,
        Some(CodexProgram(
            "/nix/store/1q41fx3vb1hqzdgkr0nk5b0pc4jvyhl1-codex-0.166.0/bin/codex".into()
        ))
    );
    assert!(!place.translator_memory().exists());
    assert!(matches!(root.open().unwrap(), Admission::Admitted(saved) if saved == memory));
    std::fs::remove_file(place.memory()).unwrap();
    assert!(matches!(root.open().unwrap(), Admission::Absent));
}

#[test]
fn an_unreadable_programs_archive_does_not_prevent_start_or_upgrade() {
    let root = Root::new("programs-unreadable");
    let place = root.place();
    std::fs::write(place.translator_memory(), b"not an archive").unwrap();
    let fresh = Memory::load_at(&place).unwrap();
    assert!(matches!(fresh.admission, Admission::Absent));
    assert!(matches!(
        fresh.programs_archive,
        ProgramsArchive::Unreadable(_)
    ));
    assert!(!place.memory().exists());

    std::fs::write(place.memory(), VERSION_FIVE).unwrap();
    let upgrade = Memory::load_at(&place).unwrap();
    assert!(matches!(
        upgrade.programs_archive,
        ProgramsArchive::Unreadable(_)
    ));
    let Admission::Upgraded(Earlier::Version(5), upgrade) = upgrade.admission else {
        panic!("format 5 must upgrade even when legacy Programs cannot be used");
    };
    assert_eq!(
        upgrade.memory.configuration.programs,
        Programs::UNCONFIGURED
    );
    assert_eq!(
        std::fs::read(place.translator_memory()).unwrap(),
        b"not an archive"
    );
    written_in_the_envelope(&root, &upgrade.memory);
    let again = Memory::load_at(&place).unwrap();
    assert!(matches!(again.admission, Admission::Admitted(saved) if saved == upgrade.memory));
    assert!(matches!(
        again.programs_archive,
        ProgramsArchive::Unreadable(_)
    ));
    assert_eq!(
        std::fs::read(place.translator_memory()).unwrap(),
        b"not an archive"
    );
}

#[test]
fn a_repaired_programs_archive_is_carried_into_unconfigured_current_memory() {
    let root = Root::new("programs-repaired");
    let place = root.place();
    let archive = place.translator_memory();
    std::fs::write(place.memory(), VERSION_FIVE).unwrap();
    std::fs::write(&archive, b"not an archive").unwrap();
    let OpenedMemory {
        admission: Admission::Upgraded(Earlier::Version(5), upgrade),
        programs_archive: ProgramsArchive::Unreadable(_),
    } = Memory::load_at(&place).unwrap()
    else {
        panic!("format 5 should upgrade without the unreadable Programs");
    };
    let mut expected = upgrade.memory;
    assert_eq!(expected.configuration.programs, Programs::UNCONFIGURED);
    let before_repair = std::fs::read(place.memory()).unwrap();
    std::fs::write(&archive, PROGRAMS_V1).unwrap();

    let blocked = place.memory().with_extension("new");
    std::fs::create_dir(&blocked).unwrap();
    assert!(matches!(
        Memory::load_at(&place),
        Err(MemoryRefusal::Write { .. })
    ));
    assert_eq!(std::fs::read(place.memory()).unwrap(), before_repair);
    assert_eq!(std::fs::read(&archive).unwrap(), PROGRAMS_V1);
    std::fs::remove_dir(&blocked).unwrap();

    expected.configuration.programs = enveloped_programs();
    let opened = Memory::load_at(&place).unwrap();
    assert!(matches!(opened.admission, Admission::Admitted(saved) if saved == expected));
    assert!(matches!(
        opened.programs_archive,
        ProgramsArchive::Retirement {
            disposition: ArchiveDisposition::ExistingMemory(ProgramPathDispositions {
                codex_program: PathDisposition::Carried(_),
                claude_credentials: PathDisposition::Carried(_),
            }),
            outcome: Ok(()),
            ..
        }
    ));
    assert!(!archive.exists());
    assert!(matches!(
        Memory::admit(&place.memory()).unwrap(),
        Admission::Admitted(saved) if saved == expected
    ));
}

#[test]
fn legacy_programs_fill_only_the_missing_path_in_current_memory() {
    let root = Root::new("programs-partial");
    let place = root.place();
    let mut expected = Memory::default();
    expected
        .configure(
            Set::CodexProgram(CodexProgram("/configured/bin/codex".into())),
            Instant(1_800_000_000),
        )
        .unwrap();
    expected.save(&place.memory()).unwrap();
    std::fs::write(place.translator_memory(), PROGRAMS_V1).unwrap();
    expected.configuration.programs.claude_credentials_option =
        enveloped_programs().claude_credentials_option;

    let opened = Memory::load_at(&place).unwrap();
    let ProgramsArchive::Retirement {
        disposition: ArchiveDisposition::ExistingMemory(paths),
        outcome: Ok(()),
        ..
    } = &opened.programs_archive
    else {
        panic!("the archive should be retired against existing Memory");
    };
    assert_eq!(
        paths.codex_program,
        PathDisposition::KeptFromMemory {
            archive_value_set_aside: enveloped_programs().codex_program_option,
        },
    );
    assert_eq!(
        paths.claude_credentials,
        PathDisposition::Carried(enveloped_programs().claude_credentials_option.unwrap()),
    );
    let journal = opened.programs_archive.to_string();
    assert!(journal.contains(
        r#"Codex program: kept from Energy Memory; archive value "/fixture/bin/codex" set aside"#
    ));
    assert!(journal.contains(
        r#"Claude credentials: carried "/fixture/claude-credentials.json" into Energy Memory"#
    ));
    assert!(!journal.contains("superseded"));
    assert!(journal.ends_with("; retired"));
    assert!(matches!(opened.admission, Admission::Admitted(saved) if saved == expected));
    assert!(!place.translator_memory().exists());
    assert!(matches!(
        Memory::admit(&place.memory()).unwrap(),
        Admission::Admitted(saved) if saved == expected
    ));
}

#[test]
fn a_failed_combined_write_leaves_both_old_sources_until_success() {
    let root = Root::new("programs-retry");
    let place = root.place();
    std::fs::write(place.memory(), VERSION_FIVE).unwrap();
    std::fs::write(place.translator_memory(), PROGRAMS_V1).unwrap();
    let blocked = place.memory().with_extension("new");
    std::fs::create_dir(&blocked).unwrap();
    assert!(matches!(
        Memory::load_at(&place),
        Err(MemoryRefusal::Write { .. })
    ));
    assert_eq!(std::fs::read(place.memory()).unwrap(), VERSION_FIVE);
    assert_eq!(
        std::fs::read(place.translator_memory()).unwrap(),
        PROGRAMS_V1
    );
    std::fs::remove_dir(blocked).unwrap();
    assert!(matches!(
        root.open(),
        Ok(Admission::Upgraded(Earlier::Version(5), _))
    ));
    assert!(!place.translator_memory().exists());
}

/// The archive energy-nexus e5722529 wrote for a Memory with one reminder
/// whose recipient carries each Layer, Primary to Quaternary, as raw rkyv
/// bytes with no envelope (provenance in old_archive_provenance.md). The
/// four are 142 bytes and differ at one offset, 49, the Layer discriminant.
const OLD_ARCHIVES: [&str; 4] = [
    "003200000000000000011400000000000000020000000000000000656e657267794e657875730102018b000000f2ffffff000000000000000000000001000000000000000000baffffff00000000b2ffffff000000000500000000000000a2ffffff03000000c0ffffff01000000a0050000000000000100000000000000b4ffffff02000000c0ffffff00000000",
    "003200000000000000011400000000000000020000000000000000656e657267794e657875730102018b000000f2ffffff010000000000000000000001000000000000000000baffffff00000000b2ffffff000000000500000000000000a2ffffff03000000c0ffffff01000000a0050000000000000100000000000000b4ffffff02000000c0ffffff00000000",
    "003200000000000000011400000000000000020000000000000000656e657267794e657875730102018b000000f2ffffff020000000000000000000001000000000000000000baffffff00000000b2ffffff000000000500000000000000a2ffffff03000000c0ffffff01000000a0050000000000000100000000000000b4ffffff02000000c0ffffff00000000",
    "003200000000000000011400000000000000020000000000000000656e657267794e657875730102018b000000f2ffffff030000000000000000000001000000000000000000baffffff00000000b2ffffff000000000500000000000000a2ffffff03000000c0ffffff01000000a0050000000000000100000000000000b4ffffff02000000c0ffffff00000000",
];

fn old_archive(index: usize) -> Vec<u8> {
    OLD_ARCHIVES[index]
        .as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// The names and contents of a directory.
fn snapshot(directory: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<_> = std::fs::read_dir(directory)
        .expect("read directory")
        .map(|entry| {
            let entry = entry.expect("entry");
            (
                entry.file_name().to_string_lossy().into_owned(),
                std::fs::read(entry.path()).unwrap_or_default(),
            )
        })
        .collect();
    found.sort();
    found
}

/// Seeds the file, then requires that opening it refuses it and changes nothing.
fn refused(root: &Root, bytes: &[u8]) -> MemoryRefusal {
    std::fs::write(root.memory(), bytes).expect("seed");
    let before = snapshot(&root.0);
    let refusal = root.open().expect_err("load refuses the file");
    assert_eq!(
        snapshot(&root.0),
        before,
        "a refusal changes nothing and leaves no temporary file"
    );
    refusal
}

fn upgraded(root: &Root, bytes: &[u8]) -> (Memory, Vec<NotCarried>) {
    std::fs::write(root.memory(), bytes).expect("seed");
    match root.open().expect("the unversioned archive opens") {
        Admission::Upgraded(Earlier::Unenveloped, upgrade) => (upgrade.memory, upgrade.uncarried),
        other => panic!("an unversioned archive is upgraded, got {other:?}"),
    }
}

/// The file now holds the current envelope, and reads back as `memory`.
fn written_in_the_envelope(root: &Root, memory: &Memory) {
    let bytes = std::fs::read(root.memory()).unwrap();
    assert_eq!(&bytes[..8], b"ENXMEMRY");
    assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 6);
    match Memory::admit(&root.memory()).unwrap() {
        Admission::Admitted(reopened) => {
            assert_eq!(reopened.configuration(), memory.configuration());
            assert_eq!(reopened.history(), memory.history());
            for provider in [Provider::Claude, Provider::Codex] {
                assert_eq!(reopened.latest(&provider), memory.latest(&provider));
            }
        }
        other => panic!("the upgraded file is current, got {other:?}"),
    }
    assert!(!root.memory().with_extension("new").exists());
}

#[test]
fn the_archive_written_before_the_envelope_is_upgraded_for_every_layer() {
    for (index, layer) in [
        unversioned::Layer::Primary,
        unversioned::Layer::Secondary,
        unversioned::Layer::Tertiary,
        unversioned::Layer::Quaternary,
    ]
    .into_iter()
    .enumerate()
    {
        let root = Root::new("old");
        let bytes = old_archive(index);
        assert_eq!(bytes.len(), 142);
        assert_eq!(bytes[49], index as u8, "the Layer discriminant");
        let (memory, uncarried) = upgraded(&root, &bytes);
        assert!(memory.configuration().reminder_vector.is_empty());
        assert_eq!(uncarried.len(), 1);
        let NotCarried::Reminder(UnmappedReminder::Layered(reminder)) = &uncarried[0] else {
            panic!("a reminder is not carried, got {:?}", uncarried[0]);
        };
        assert_eq!(reminder.recipient.0.layer, layer);
        assert_eq!(
            uncarried[0].to_string(),
            format!("Codex Low {{ Mind energyNexus {layer:?} }}")
        );
        written_in_the_envelope(&root, &memory);
    }
}

#[test]
fn every_reading_and_setting_of_the_proof_of_concept_memory_is_carried() {
    let root = Root::new("full");
    assert_eq!(PROOF_OF_CONCEPT_MEMORY.len(), 617);
    let (memory, uncarried) = upgraded(&root, PROOF_OF_CONCEPT_MEMORY);
    // Its Polling 5 is dropped: the current layout has no interval.
    let configuration = memory.configuration();
    assert!(configuration.threshold_vector.contains(&Threshold {
        level: Level::Fair,
        left: signal_energy_nexus::Left(Percent(25))
    }));
    assert_eq!(configuration.redeem_expiring, RedeemExpiring(Minutes(720)));
    assert_eq!(
        configuration.redeem_used_at_least,
        RedeemUsedAtLeast(Percent(3))
    );
    // Its Codex target was an instant, 1762450320, after the reset its latest
    // reading holds (1762235580): no window holds it, so it is carried Even.
    assert!(configuration.targets.0.contains(&ProviderTarget {
        provider: Provider::Codex,
        target: Target::Even,
    }));
    assert!(configuration.reminder_vector.is_empty());
    assert_eq!(memory.history().len(), 3);
    let claude = memory.latest(&Provider::Claude).expect("Claude's latest");
    assert_eq!(claude.reading.window_vector.len(), 3);
    let codex = memory.latest(&Provider::Codex).expect("Codex's latest");
    assert_eq!(codex.level, Level::Out);
    assert_eq!(
        codex.reading.at,
        signal_energy_nexus::At(Instant(1762210360))
    );
    assert_eq!(
        uncarried.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "Codex Low { Mind energyNexus Secondary }",
            "Claude Out { Psyche core Primary }",
            "target Codex SpendBy.{ 1762450320 100 } stated an instant, which a target stated \
             against the window's reset has no place for; carried as Even: the Week window of \
             the latest reading does not hold that instant",
            "window target Claude FableWeek dropped: a target is the provider's, for its Week and FableWeek windows; it was \
             Even"
        ]
    );
    written_in_the_envelope(&root, &memory);
}

#[test]
fn an_upgrade_that_cannot_be_written_leaves_the_old_file() {
    let root = Root::new("unwritable");
    std::fs::write(root.memory(), PROOF_OF_CONCEPT_MEMORY).unwrap();
    std::fs::create_dir(root.memory().with_extension("new")).unwrap();
    assert!(matches!(root.open(), Err(MemoryRefusal::Write { .. })));
    assert_eq!(
        std::fs::read(root.memory()).unwrap(),
        PROOF_OF_CONCEPT_MEMORY
    );
}

#[test]
fn empty_short_and_foreign_inputs_are_refused() {
    let root = Root::new("short");
    assert!(
        matches!(refused(&root, b""), MemoryRefusal::Truncated { .. }),
        "an empty file is not a memory made new"
    );
    assert!(matches!(
        refused(&root, b"ENXME"),
        MemoryRefusal::Truncated { .. }
    ));
    assert!(matches!(
        refused(&root, b"hello"),
        MemoryRefusal::Unrecognized { .. }
    ));
    assert!(matches!(
        refused(&root, b"hello world, not a memory"),
        MemoryRefusal::Unrecognized { .. }
    ));
    let synthetic: Vec<u8> = (0..4096u32).map(|n| (n % 251) as u8).collect();
    assert!(matches!(
        refused(&root, &synthetic),
        MemoryRefusal::Unrecognized { .. }
    ));
    assert!(matches!(
        refused(&root, b"ENXMEMRY\x01"),
        MemoryRefusal::Truncated { .. }
    ));
}

#[test]
fn envelope_lengths_versions_and_payloads_are_checked() {
    let root = Root::new("envelope");
    Memory::default().save(&root.memory()).expect("save");
    let valid = std::fs::read(root.memory()).expect("read");
    std::fs::remove_file(root.memory()).unwrap();

    let mut version = valid.clone();
    version[8..12].copy_from_slice(&9u32.to_le_bytes());
    assert!(matches!(
        refused(&root, &version),
        MemoryRefusal::UnsupportedVersion { found: 9, .. }
    ));

    let mut short = valid.clone();
    short.pop();
    assert!(matches!(
        refused(&root, &short),
        MemoryRefusal::Truncated { .. }
    ));
    let mut long = valid.clone();
    long.push(0);
    assert!(matches!(
        refused(&root, &long),
        MemoryRefusal::Truncated { .. }
    ));
    let mut overflow = valid.clone();
    overflow[12..20].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(matches!(
        refused(&root, &overflow),
        MemoryRefusal::Truncated { .. }
    ));

    let mut corrupt = valid.clone();
    for byte in corrupt[20..].iter_mut() {
        *byte = 0xff;
    }
    let refusal = refused(&root, &corrupt);
    assert!(
        matches!(refusal, MemoryRefusal::Payload { .. }),
        "a current header over a corrupt archive: {refusal}"
    );
}

#[test]
fn an_entry_that_cannot_be_read_is_refused_and_a_link_is_read_through() {
    let root = Root::new("entries");
    std::os::unix::fs::symlink(root.0.join("nowhere"), root.memory()).expect("dangling link");
    assert!(
        matches!(root.open(), Err(MemoryRefusal::Read { .. })),
        "a dangling link is no memory made new"
    );
    std::fs::remove_file(root.memory()).unwrap();

    std::fs::create_dir(root.memory()).expect("a directory in place of the file");
    assert!(matches!(root.open(), Err(MemoryRefusal::Read { .. })));
    std::fs::remove_dir(root.memory()).unwrap();

    let target = root.0.join("elsewhere.rkyv");
    let mut memory = Memory::default();
    memory
        .configure(
            meta_signal_energy_nexus::Set::RedeemExpiring(Minutes(9)),
            Instant(0),
        )
        .unwrap();
    memory.save(&target).unwrap();
    std::os::unix::fs::symlink(&target, root.memory()).expect("link to a memory");
    match root.open().unwrap() {
        Admission::Admitted(read) => {
            assert_eq!(
                read.configuration().redeem_expiring,
                RedeemExpiring(Minutes(9))
            )
        }
        other => panic!("a link to a memory is read through, got {other:?}"),
    }
    std::fs::remove_file(root.memory()).unwrap();

    if std::os::unix::fs::MetadataExt::uid(&std::fs::metadata("/proc/self").unwrap()) == 0 {
        return;
    }
    std::fs::write(root.memory(), b"x").unwrap();
    std::fs::set_permissions(
        root.memory(),
        std::os::unix::fs::PermissionsExt::from_mode(0o000),
    )
    .unwrap();
    assert!(matches!(root.open(), Err(MemoryRefusal::Read { .. })));
}

#[test]
fn only_a_missing_entry_is_a_memory_made_new_and_load_creates_nothing() {
    let root = Root::new("missing");
    assert!(matches!(root.open(), Ok(Admission::Absent)));
    assert!(snapshot(&root.0).is_empty(), "load creates nothing");
}

#[test]
fn the_current_envelope_round_trips_and_a_failed_save_changes_nothing() {
    let root = Root::new("current");
    let memory = Memory::default();
    memory.save(&root.memory()).expect("save");
    let bytes = std::fs::read(root.memory()).unwrap();
    assert_eq!(
        u64::from_le_bytes(bytes[12..20].try_into().unwrap()) as usize,
        bytes.len() - 20
    );
    written_in_the_envelope(&root, &memory);

    std::fs::create_dir(root.memory().with_extension("new"))
        .expect("the temporary name is taken by a directory");
    let before = std::fs::read(root.memory()).unwrap();
    assert!(matches!(
        memory.save(&root.memory()),
        Err(MemoryRefusal::Write { .. })
    ));
    assert_eq!(
        std::fs::read(root.memory()).unwrap(),
        before,
        "a failed save leaves the target unchanged"
    );
}

/// A memory energy-nexus 0.2.0 wrote, format version 1, holding a polling
/// interval of 7 minutes beside every other setting.
fn version_one_file() -> Vec<u8> {
    let old = version1::Memory {
        latest: Vec::new(),
        history: Vec::new(),
        configuration: version1::Configuration {
            polling: Minutes(7),
            thresholds: vec![Threshold {
                level: Level::Fair,
                left: signal_energy_nexus::Left(Percent(30)),
            }],
            reminders: vec![addressed::Reminder {
                provider: Provider::Codex,
                level: Level::Low,
                recipient: addressed::Recipient(addressed::Address {
                    aspect: addressed::Aspect::Mind,
                    topic: addressed::Topic("energyNexus".into()),
                    model: addressed::Model::Sol,
                }),
            }],
            redeem_expiring: Minutes(600),
            redeem_used_at_least: Percent(2),
            targets: Vec::new(),
            window_targets: Vec::new(),
        },
    };
    let archive = rkyv::to_bytes::<rkyv::rancor::Error>(&old).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ENXMEMRY");
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(archive.len() as u64).to_le_bytes());
    bytes.extend_from_slice(archive.as_slice());
    bytes
}

#[test]
fn a_stored_polling_interval_is_dropped_by_the_upgrade() {
    let root = Root::new("version-one");
    std::fs::write(root.memory(), version_one_file()).unwrap();
    let memory = match root.open().expect("format version 1 opens") {
        Admission::Upgraded(Earlier::Version(1), upgrade) => {
            assert_eq!(
                upgrade
                    .uncarried
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>(),
                ["Codex Low { Mind energyNexus Sol }"],
                "a model-addressed reminder names no faculty and is not carried"
            );
            assert!(matches!(
                &upgrade.uncarried[0],
                NotCarried::Reminder(UnmappedReminder::Addressed(_))
            ));
            upgrade.memory
        }
        other => panic!("format version 1 is upgraded, got {other:?}"),
    };
    let configuration = memory.configuration();
    assert_eq!(configuration.redeem_expiring, RedeemExpiring(Minutes(600)));
    assert_eq!(
        configuration.redeem_used_at_least,
        RedeemUsedAtLeast(Percent(2))
    );
    assert!(configuration.threshold_vector.contains(&Threshold {
        level: Level::Fair,
        left: signal_energy_nexus::Left(Percent(30))
    }));
    assert!(configuration.reminder_vector.is_empty());
    // Written as the current version, which has no interval, and read back as it is.
    written_in_the_envelope(&root, &memory);
}

/// A memory energy-nexus 0.3.x wrote, format version 2: no schedule, no
/// zone, and a SpendBy of an instant alone.
fn version_two_file() -> Vec<u8> {
    use signal_energy_nexus::{Allowed, At, Duration, Left, Reading, Resets, Used, Window};
    let reading = Reading {
        provider: Provider::Codex,
        allowed: Allowed(true),
        window_vector: vec![Window {
            name: Name::Week,
            used: Used(Percent(35)),
            resets: Resets(Instant(1795054860)),
            duration: Duration(Minutes(10080)),
        }],
        reset_vector: Vec::new(),
        at: At(Instant(1794610200)),
    };
    let old = version2::Memory {
        latest: vec![energy_nexus_core::Latest {
            provider: Provider::Codex,
            reading: reading.clone(),
            level: Level::Fair,
        }],
        history: vec![reading],
        configuration: version2::Configuration {
            thresholds: vec![Threshold {
                level: Level::Fair,
                left: Left(Percent(30)),
            }],
            reminders: vec![addressed::Reminder {
                provider: Provider::Codex,
                level: Level::Low,
                recipient: addressed::Recipient(addressed::Address {
                    aspect: addressed::Aspect::Psyche,
                    topic: addressed::Topic("core".into()),
                    model: addressed::Model::Opus,
                }),
            }],
            redeem_expiring: Minutes(600),
            redeem_used_at_least: Percent(2),
            targets: vec![earlier::ProviderTarget {
                provider: Provider::Codex,
                target: earlier::Target::SpendBy(Instant(1795000000)),
            }],
            window_targets: vec![earlier::WindowTarget {
                provider: Provider::Claude,
                name: Name::FableWeek,
                target: earlier::Target::Even,
            }],
        },
    };
    let archive = rkyv::to_bytes::<rkyv::rancor::Error>(&old).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ENXMEMRY");
    bytes.extend_from_slice(&2u32.to_le_bytes());
    bytes.extend_from_slice(&(archive.len() as u64).to_le_bytes());
    bytes.extend_from_slice(archive.as_slice());
    bytes
}

#[test]
fn format_version_two_is_carried_into_an_empty_schedule_but_for_its_reminder() {
    let root = Root::new("version-two");
    std::fs::write(root.memory(), version_two_file()).unwrap();
    let memory = match root.open().expect("format version 2 opens") {
        Admission::Upgraded(Earlier::Version(2), upgrade) => {
            assert_eq!(
                upgrade.uncarried.len(),
                3,
                "the one reminder, not carried, the one instant, carried as hours, and the one window target, dropped"
            );
            assert_eq!(
                upgrade.uncarried[0].to_string(),
                "Codex Low { Psyche core Opus }"
            );
            assert!(matches!(
                upgrade.uncarried[0],
                NotCarried::Reminder(UnmappedReminder::Addressed(_))
            ));
            assert!(matches!(upgrade.uncarried[2], NotCarried::WindowTarget(_)));
            upgrade.memory
        }
        other => panic!("format version 2 is upgraded, got {other:?}"),
    };
    let configuration = memory.configuration();
    assert_eq!(configuration.redeem_expiring, RedeemExpiring(Minutes(600)));
    assert_eq!(
        configuration.redeem_used_at_least,
        RedeemUsedAtLeast(Percent(2))
    );
    assert!(configuration.reminder_vector.is_empty());
    assert_eq!(
        configuration.targets.0,
        vec![ProviderTarget {
            provider: Provider::Codex,
            target: Target::SpendBy(signal_energy_nexus::SpendBy_Data {
                hours: signal_energy_nexus::Hours(15),
                percent: Percent(100),
            }),
        }],
        "an earlier SpendBy spends the whole window, now 15 hours before the week's reset (54860 seconds)"
    );
    assert!(configuration.schedule.0.is_empty());
    assert!(configuration.override_vector.is_empty());
    assert_eq!(configuration.time_zone_option, None, "the system's zone");
    assert_eq!(
        configuration.baseline,
        signal_energy_nexus::Baseline(Percent(100)),
        "every hour counts whole, so pace reads as it did"
    );
    assert_eq!(memory.history().len(), 1);
    assert_eq!(memory.latest(&Provider::Codex).unwrap().level, Level::Fair);
    written_in_the_envelope(&root, &memory);
}

#[test]
fn a_schedule_and_a_zone_survive_a_restart() {
    use signal_energy_nexus::{
        Baseline, Hour, Override, Since, Span, To, Until, Usefulness, Weekday,
    };
    let root = Root::new("schedule");
    let mut memory = Memory::default();
    for set in [
        meta_signal_energy_nexus::Set::Baseline(Baseline(Percent(20))),
        meta_signal_energy_nexus::Set::Span(Span {
            weekday_vector: vec![Weekday::Saturday, Weekday::Sunday],
            from: signal_energy_nexus::From(Hour(9)),
            to: To(Hour(13)),
            usefulness: Usefulness(Percent(50)),
        }),
        meta_signal_energy_nexus::Set::Override(Override {
            since: Since(Instant(1794859200)),
            until: Until(Instant(1794866400)),
            usefulness: Usefulness(Percent(0)),
        }),
        meta_signal_energy_nexus::Set::TimeZone(signal_energy_nexus::TimeZone(
            "America/Mexico_City".into(),
        )),
    ] {
        memory.configure(set, Instant(1794610200)).unwrap();
    }
    memory.save(&root.memory()).unwrap();
    written_in_the_envelope(&root, &memory);
}

fn codex_reading() -> signal_energy_nexus::Reading {
    use signal_energy_nexus::{Allowed, At, Duration, Reading, Resets, Used, Window};
    Reading {
        provider: Provider::Codex,
        allowed: Allowed(true),
        window_vector: vec![
            Window {
                name: Name::Session,
                used: Used(Percent(10)),
                resets: Resets(Instant(1794628200)),
                duration: Duration(Minutes(300)),
            },
            Window {
                name: Name::Week,
                used: Used(Percent(35)),
                resets: Resets(Instant(1795054860)),
                duration: Duration(Minutes(10080)),
            },
        ],
        reset_vector: Vec::new(),
        at: At(Instant(1794610200)),
    }
}

/// A memory energy-nexus 0.4.x wrote, format version 3: the schedule, and a
/// SpendBy at an instant and a percent.
fn version_three_file() -> Vec<u8> {
    use signal_energy_nexus::{Baseline, Hour, Span, To, Usefulness, Weekday};
    let reading = codex_reading();
    let spend = |instant: i64, percent: i64| {
        version3::Target::SpendBy(version3::SpendBy {
            instant: Instant(instant),
            percent: Percent(percent),
        })
    };
    let old = version3::Memory {
        latest: vec![energy_nexus_core::Latest {
            provider: Provider::Codex,
            reading: reading.clone(),
            level: Level::Fair,
        }],
        history: vec![reading],
        configuration: version3::Configuration {
            thresholds: vec![Threshold {
                level: Level::Fair,
                left: signal_energy_nexus::Left(Percent(30)),
            }],
            reminders: Vec::new(),
            redeem_expiring: Minutes(600),
            redeem_used_at_least: Percent(2),
            targets: vec![
                // 24 hours before the week's reset: the week, the longest window.
                version3::ProviderTarget {
                    provider: Provider::Codex,
                    target: spend(1795054860 - 24 * 3600, 92),
                },
                // No reading is held for Claude: its reset is not known.
                version3::ProviderTarget {
                    provider: Provider::Claude,
                    target: spend(1795054860 - 24 * 3600, 100),
                },
            ],
            window_targets: vec![
                // Two hours and 600 seconds before the session's reset: 2 hours, rounded.
                version3::WindowTarget {
                    provider: Provider::Codex,
                    name: Name::Session,
                    target: spend(1794628200 - 7200 - 600, 50),
                },
                // A window the reading does not hold.
                version3::WindowTarget {
                    provider: Provider::Codex,
                    name: Name::FableWeek,
                    target: spend(1795054860 - 24 * 3600, 100),
                },
                // An instant after the week's reset.
                version3::WindowTarget {
                    provider: Provider::Codex,
                    name: Name::Week,
                    target: spend(1795054860 + 30 * 24 * 3600, 100),
                },
                version3::WindowTarget {
                    provider: Provider::Claude,
                    name: Name::Week,
                    target: version3::Target::Even,
                },
            ],
            schedule: vec![Span {
                weekday_vector: vec![Weekday::Saturday, Weekday::Sunday],
                from: signal_energy_nexus::From(Hour(9)),
                to: To(Hour(13)),
                usefulness: Usefulness(Percent(50)),
            }],
            overrides: Vec::new(),
            baseline: Baseline(Percent(20)),
            time_zone: Some(signal_energy_nexus::TimeZone("America/Mexico_City".into())),
        },
    };
    let archive = rkyv::to_bytes::<rkyv::rancor::Error>(&old).unwrap();
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"ENXMEMRY");
    bytes.extend_from_slice(&3u32.to_le_bytes());
    bytes.extend_from_slice(&(archive.len() as u64).to_le_bytes());
    bytes.extend_from_slice(archive.as_slice());
    bytes
}

fn spend_by(hours: i64, percent: i64) -> Target {
    Target::SpendBy(signal_energy_nexus::SpendBy_Data {
        hours: signal_energy_nexus::Hours(hours),
        percent: Percent(percent),
    })
}

#[test]
fn format_version_three_carries_each_provider_instant_as_hours_before_the_week_resets_and_drops_window_targets(
) {
    let root = Root::new("version-three");
    std::fs::write(root.memory(), version_three_file()).unwrap();
    let (memory, uncarried) = match root.open().expect("format version 3 opens") {
        Admission::Upgraded(Earlier::Version(3), upgrade) => (upgrade.memory, upgrade.uncarried),
        other => panic!("format version 3 is upgraded, got {other:?}"),
    };
    let configuration = memory.configuration();
    assert_eq!(
        configuration.targets.0,
        vec![
            ProviderTarget {
                provider: Provider::Codex,
                target: spend_by(24, 92),
            },
            ProviderTarget {
                provider: Provider::Claude,
                target: Target::Even,
            },
        ]
    );
    let carries: Vec<_> = uncarried
        .iter()
        .filter_map(|held| match held {
            NotCarried::Instant(target) => Some(target.carry.clone()),
            NotCarried::WindowTarget(_) => None,
            other => panic!("only instants and window targets are listed, got {other:?}"),
        })
        .collect();
    assert_eq!(
        carries,
        vec![
            Carry::Hours {
                hours: signal_energy_nexus::Hours(24),
                resets: Instant(1795054860),
            },
            Carry::NoReading,
        ],
        "each stored provider target at an instant is listed, in the order stored; a provider \
         target is the provider's, so an instant is read against the Week window"
    );
    // Every stored window target is dropped, and listed: a target is the
    // provider's, for its Week and FableWeek windows.
    let dropped: Vec<_> = uncarried
        .iter()
        .filter(|held| matches!(held, NotCarried::WindowTarget(_)))
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        dropped,
        vec![
            "window target Codex Session dropped: a target is the provider's, for its Week and FableWeek windows; it was SpendBy.{ 1794620400 50 }",
            "window target Codex FableWeek dropped: a target is the provider's, for its Week and FableWeek windows; it was SpendBy.{ 1794968460 100 }",
            "window target Codex Week dropped: a target is the provider's, for its Week and FableWeek windows; it was SpendBy.{ 1797646860 100 }",
            "window target Claude Week dropped: a target is the provider's, for its Week and FableWeek windows; it was Even",
        ]
    );
    assert_eq!(
        uncarried[0].to_string(),
        "target Codex SpendBy.{ 1794968460 92 } stated an instant, which a target stated \
         against the window's reset has no place for; carried as SpendBy.{ 24 92 }: the Week \
         window resets at 1795054860"
    );
    // Everything else is carried as it was.
    assert_eq!(configuration.schedule.0.len(), 1);
    assert_eq!(
        configuration.baseline,
        signal_energy_nexus::Baseline(Percent(20))
    );
    assert_eq!(
        configuration.time_zone_option,
        Some(signal_energy_nexus::TimeZone("America/Mexico_City".into()))
    );
    assert_eq!(configuration.redeem_expiring, RedeemExpiring(Minutes(600)));
    assert_eq!(memory.history().len(), 1);
    assert_eq!(memory.latest(&Provider::Codex).unwrap().level, Level::Fair);
    written_in_the_envelope(&root, &memory);
}

/// The file energy-nexus 0.6.6 (4c3a293) wrote, format version 4, made by
/// `fixtures/writer.rs` on that revision's own pins: four readings, every
/// setting, and one reminder whose recipient is an `Address`, `{ Mind
/// energyNexus Sol }` (provenance in old_archive_provenance.md).
const VERSION_FOUR: &[u8] = include_bytes!("fixtures/energy-v4-4c3a293.rkyv");

/// 2026-12-10 10:00:00 UTC, where `writer.rs` begins its readings.
const BASE: i64 = 1_796_896_800;

fn window(name: Name, used: i64, resets: i64, minutes: i64) -> signal_energy_nexus::Window {
    signal_energy_nexus::Window {
        name,
        used: signal_energy_nexus::Used(Percent(used)),
        resets: signal_energy_nexus::Resets(Instant(resets)),
        duration: signal_energy_nexus::Duration(Minutes(minutes)),
    }
}

/// The four readings `writer.rs` wrote, in the order taken.
fn written_readings() -> Vec<signal_energy_nexus::Reading> {
    use signal_energy_nexus::{Allowed, At, Expires, Reading, Reset, ResetId, ResetStatus};
    let credit = || Reset {
        reset_id: ResetId("reset-7f3a91".into()),
        reset_status: ResetStatus::Available,
        expires: Expires(Instant(BASE + 86_400 + 1_800)),
    };
    vec![
        Reading {
            provider: Provider::Claude,
            allowed: Allowed(true),
            window_vector: vec![
                window(Name::Session, 12, BASE + 3 * 3600, 300),
                window(Name::Week, 41, BASE + 2 * 86_400 + 5_400, 10_080),
                window(Name::FableWeek, 8, BASE + 2 * 86_400 + 5_400, 10_080),
            ],
            reset_vector: Vec::new(),
            at: At(Instant(BASE)),
        },
        Reading {
            provider: Provider::Codex,
            allowed: Allowed(true),
            window_vector: vec![
                window(Name::Session, 34, BASE + 4 * 3600 + 900, 300),
                window(Name::Week, 63, BASE + 4 * 86_400, 10_080),
            ],
            reset_vector: vec![credit()],
            at: At(Instant(BASE + 60)),
        },
        Reading {
            provider: Provider::Claude,
            allowed: Allowed(true),
            window_vector: vec![
                window(Name::Session, 47, BASE + 3 * 3600, 300),
                window(Name::Week, 44, BASE + 2 * 86_400 + 5_400, 10_080),
                window(Name::FableWeek, 8, BASE + 2 * 86_400 + 5_400, 10_080),
            ],
            reset_vector: Vec::new(),
            at: At(Instant(BASE + 2_400)),
        },
        Reading {
            provider: Provider::Codex,
            allowed: Allowed(false),
            window_vector: vec![
                window(Name::Session, 100, BASE + 4 * 3600 + 900, 300),
                window(Name::Week, 71, BASE + 4 * 86_400, 10_080),
            ],
            reset_vector: vec![credit()],
            at: At(Instant(BASE + 2_460)),
        },
    ]
}

/// Every setting `writer.rs` made but the reminder.
fn written_settings() -> Vec<meta_signal_energy_nexus::Set> {
    use meta_signal_energy_nexus::Set;
    use signal_energy_nexus::{
        Baseline, Hour, Left, Override, Since, Span, Until, Usefulness, Weekday,
    };
    vec![
        Set::Threshold(Threshold {
            level: Level::Fair,
            left: Left(Percent(35)),
        }),
        Set::RedeemExpiring(Minutes(720)),
        Set::RedeemUsedAtLeast(Percent(3)),
        Set::ProviderTarget(ProviderTarget {
            provider: Provider::Codex,
            target: spend_by(48, 92),
        }),
        Set::Span(Span {
            weekday_vector: vec![Weekday::Saturday, Weekday::Sunday],
            from: signal_energy_nexus::From(Hour(9)),
            to: signal_energy_nexus::To(Hour(13)),
            usefulness: Usefulness(Percent(50)),
        }),
        Set::Override(Override {
            since: Since(Instant(BASE + 86_400)),
            until: Until(Instant(BASE + 86_400 + 7_200)),
            usefulness: Usefulness(Percent(0)),
        }),
        Set::Baseline(Baseline(Percent(80))),
        Set::TimeZone(signal_energy_nexus::TimeZone("America/Mexico_City".into())),
    ]
}

/// What the current build makes of the same readings and settings, with no
/// reminder: the typed values a carried version 4 file must equal.
fn written_memory() -> Memory {
    let mut memory = Memory::default();
    for reading in written_readings() {
        memory.remember(reading);
    }
    for set in written_settings() {
        memory.configure(set, Instant(BASE)).expect("a setting");
    }
    memory
}

#[test]
fn a_version_four_file_is_carried_equal_but_for_its_reminder_which_is_named() {
    let root = Root::new("version-four");
    assert_eq!(&VERSION_FOUR[..8], b"ENXMEMRY");
    assert_eq!(
        u32::from_le_bytes(VERSION_FOUR[8..12].try_into().unwrap()),
        4
    );
    // The frozen layout reads the file on its own: four readings, every
    // setting, and the one reminder with its address.
    let mut archive = rkyv::util::AlignedVec::<16>::new();
    archive.extend_from_slice(&VERSION_FOUR[20..]);
    let old = rkyv::from_bytes::<version4::Memory, rkyv::rancor::Error>(&archive)
        .expect("the file reads in the version 4 layout");
    let stored = addressed::Reminder {
        provider: Provider::Codex,
        level: Level::Low,
        recipient: addressed::Recipient(addressed::Address {
            aspect: addressed::Aspect::Mind,
            topic: addressed::Topic("energyNexus".into()),
            model: addressed::Model::Sol,
        }),
    };
    assert_eq!(old.configuration.reminder_vector, vec![stored.clone()]);
    assert_eq!(old.history.0, written_readings());

    std::fs::write(root.memory(), VERSION_FOUR).unwrap();
    let (memory, uncarried) = match root.open().expect("format version 4 opens") {
        Admission::Upgraded(Earlier::Version(4), upgrade) => (upgrade.memory, upgrade.uncarried),
        other => panic!("format version 4 is upgraded, got {other:?}"),
    };
    // The readings and the configuration are equal as typed values.
    assert_eq!(memory.history(), written_readings());
    assert_eq!(memory.latest_vector.len(), 2);
    let expected = written_memory();
    assert_eq!(memory.latest_vector, expected.latest_vector);
    assert_eq!(memory.configuration(), expected.configuration());
    assert_eq!(memory, expected);
    let configuration = memory.configuration();
    assert_eq!(configuration.redeem_expiring, RedeemExpiring(Minutes(720)));
    assert_eq!(
        configuration.baseline,
        signal_energy_nexus::Baseline(Percent(80))
    );
    assert_eq!(
        configuration
            .targets
            .0
            .iter()
            .find(|held| held.provider == Provider::Codex)
            .map(|held| &held.target),
        Some(&spend_by(48, 92)),
    );
    // The reminder is not carried, and the typed report names it.
    assert!(configuration.reminder_vector.is_empty());
    assert_eq!(
        uncarried,
        vec![NotCarried::Reminder(UnmappedReminder::Addressed(stored))]
    );
    assert_eq!(
        uncarried[0].to_string(),
        "Codex Low { Mind energyNexus Sol }"
    );
    // Saved as the code saves after older upgrades: the current envelope,
    // read back whole and with nothing left to upgrade.
    written_in_the_envelope(&root, &memory);
}
