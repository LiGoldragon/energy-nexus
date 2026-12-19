//! The directory named by `ENERGY_LIVE_STORES` holds one subdirectory per
//! host, with copies of `energy.rkyv` and, when present, its companion
//! `energy-translator.rkyv`. Open the two together in a new scratch place
//! for each host; never write the supplied copies. Ignored unless run by hand.
use energy_nexus_core::{
    version2, version3, Configuring, Memory, OpenedMemory, Programs, ProgramsArchive, Remembering,
    Validating,
};
use energy_nexus_wire::{Admission, Earlier, MemoryPathing, Persisted, Place, PlaceName, Upgrade};
use std::path::{Path, PathBuf};

fn place(state: PathBuf) -> Place {
    Place {
        name: PlaceName("live-copy".into()),
        runtime: state.clone(),
        state,
    }
}

fn copy(source: &Path, target: &Path) -> Option<Vec<u8>> {
    match std::fs::read(source) {
        Ok(bytes) => {
            std::fs::write(target, &bytes).unwrap();
            Some(bytes)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("read {}: {error}", source.display()),
    }
}

#[test]
#[ignore]
fn every_live_copy_is_read_whole_and_written_back() {
    let root = std::path::PathBuf::from(
        std::env::var_os("ENERGY_LIVE_STORES").expect("ENERGY_LIVE_STORES names the copies"),
    );
    let mut hosts: Vec<_> = std::fs::read_dir(&root)
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    hosts.sort_by_key(|entry| entry.file_name());
    for host in hosts {
        let scratch = tempfile::tempdir().unwrap();
        let source = place(host.path());
        let target = place(scratch.path().into());
        let path = target.memory();
        let original = copy(&source.memory(), &path);
        let legacy_path = target.translator_memory();
        let legacy = copy(&source.translator_memory(), &legacy_path);
        let label = host.file_name();
        let label = label.to_string_lossy();
        if original.is_none() && legacy.is_none() {
            println!("{label}: no Energy archives");
            continue;
        }
        let OpenedMemory {
            admission,
            programs_archive,
        } = Memory::load_at(&target).expect("the copies open together");
        if !matches!(programs_archive, ProgramsArchive::Absent) {
            println!("{label}: {programs_archive}");
        }
        if matches!(
            programs_archive,
            ProgramsArchive::Retirement {
                outcome: Ok(()),
                ..
            }
        ) {
            assert!(
                !legacy_path.exists(),
                "the Programs source no longer admits"
            );
        }
        let (memory, how, earlier) = match admission {
            Admission::Admitted(memory) => {
                let how = if original.is_some() {
                    "admitted as it is"
                } else {
                    "seeded from legacy Programs"
                };
                (memory, how.to_string(), None)
            }
            Admission::Upgraded(earlier, upgrade) => (
                upgrade.memory,
                format!(
                    "upgraded from {earlier}, {} uncarried",
                    upgrade.uncarried.len()
                ),
                Some(earlier),
            ),
            Admission::Absent => {
                println!("{label}: no Energy Memory admitted");
                continue;
            }
        };
        memory.configuration().validate().expect("its rules hold");
        let original = original.as_deref().unwrap_or_default();
        // A format version 2 copy: read in the frozen layout on its own, and
        // carried record for record, every target and every reading.
        if matches!(earlier, Some(Earlier::Version(2))) {
            let mut archive = rkyv::util::AlignedVec::<16>::new();
            archive.extend_from_slice(&original[20..]);
            let old = rkyv::from_bytes::<version2::Memory, rkyv::rancor::Error>(&archive)
                .expect("the copy reads in the version 2 layout");
            let mut old_policy = memory.clone();
            old_policy.configuration.programs = Programs::UNCONFIGURED;
            assert_eq!(
                Upgrade::<Memory>::from(old.clone()).memory,
                old_policy,
                "carried whole apart from imported Programs"
            );
            assert_eq!(memory.history(), old.history.as_slice());
            assert_eq!(memory.latest_vector, old.latest);
            assert_eq!(
                memory.configuration().targets.0.len(),
                old.configuration.targets.len()
            );
            println!(
                "  version 2: {} readings, {} targets ({:?}), {} window targets, dropped by the version 4 upgrade; schedule empty, baseline 100, zone the system's",
                old.history.len(),
                old.configuration.targets.len(),
                old.configuration.targets.iter().map(|target| &target.target).collect::<Vec<_>>(),
                old.configuration.window_targets.len()
            );
        }
        // A format version 3 copy: read in the frozen layout on its own; every
        // stored target listed before, and after the upgrade, with what the
        // upgrade said of each.
        if matches!(earlier, Some(Earlier::Version(3))) {
            let mut archive = rkyv::util::AlignedVec::<16>::new();
            archive.extend_from_slice(&original[20..]);
            let old = rkyv::from_bytes::<version3::Memory, rkyv::rancor::Error>(&archive)
                .expect("the copy reads in the version 3 layout");
            let carried = Upgrade::<Memory>::from(old.clone());
            let mut old_policy = memory.clone();
            old_policy.configuration.programs = Programs::UNCONFIGURED;
            assert_eq!(
                carried.memory, old_policy,
                "carried whole apart from imported Programs"
            );
            assert_eq!(memory.history(), old.history.as_slice());
            assert_eq!(memory.latest_vector, old.latest);
            assert_eq!(
                memory.configuration().schedule.0,
                old.configuration.schedule
            );
            println!("  version 3 targets before:");
            for target in &old.configuration.targets {
                println!("    {:?} {:?}", target.provider, target.target);
            }
            for target in &old.configuration.window_targets {
                println!(
                    "    {:?} {:?} {:?}",
                    target.provider, target.name, target.target
                );
            }
            println!("  version 4 targets after (a target is the provider's, governing Week and FableWeek):");
            for target in &memory.configuration().targets.0 {
                println!("    {:?} {:?}", target.provider, target.target);
            }
            for held in &carried.uncarried {
                println!("    logged: energy-nexus: {held}");
            }
            for provider in [
                signal_energy_nexus::Provider::Claude,
                signal_energy_nexus::Provider::Codex,
            ] {
                if let Some(latest) = memory.latest(&provider) {
                    for window in &latest.reading.window_vector {
                        println!(
                            "    latest {:?} {:?}: resets {}, {} minutes",
                            provider, window.name, window.resets.0 .0, window.duration.0 .0
                        );
                    }
                }
            }
        }
        let mut latest = 0;
        for provider in [
            signal_energy_nexus::Provider::Claude,
            signal_energy_nexus::Provider::Codex,
        ] {
            if let Some(record) = memory.latest(&provider) {
                assert_eq!(record.provider, provider);
                latest += 1;
            }
        }
        let windows: usize = memory
            .history()
            .iter()
            .map(|reading| reading.window_vector.len())
            .sum();
        println!(
            "{}: {} bytes, {how}; {latest} latest, {} readings ({windows} windows), {} thresholds, {} reminders, {} targets",
            label,
            original.len(),
            memory.history().len(),
            memory.configuration().threshold_vector.len(),
            memory.configuration().reminder_vector.len(),
            memory.configuration().targets.0.len(),
        );
        let written = scratch.path().join("written.rkyv");
        memory.save(&written).expect("written back");
        let rewritten = std::fs::read(&written).unwrap();
        match Memory::admit(&written).expect("the written file opens") {
            Admission::Admitted(reread) => assert_eq!(reread, memory, "read back as written"),
            other => panic!("the written file is current, got {other:?}"),
        }
        if std::fs::read(&path).unwrap() == original {
            assert_eq!(
                rewritten, original,
                "a current file is written back identical"
            );
            println!("  written back byte-identical");
        } else {
            assert_eq!(
                rewritten,
                std::fs::read(&path).unwrap(),
                "the upgrade on open wrote what save writes"
            );
            println!(
                "  upgraded on open; written back as the upgrade wrote it, {} bytes",
                rewritten.len()
            );
        }
    }
}
