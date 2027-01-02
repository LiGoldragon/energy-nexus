//! Offline: open version six into this empty place, or carry the journal
//! back before returning. No translator, subprocess or account is contacted.
#[path = "../v6.rs"]
mod v6;

use energy_nexus_core::{Memory, Redemptions};
use energy_nexus_emission::tuning::Tuning;
use std::{fs, io, path::Path};
use translator::Worded;
use translator_contract::{Archive, Resting, MATRIX, PROGRAMS};

const JOURNAL: Archive = Archive("redemption.signal");
const SOURCE: &str = "energy.rkyv";
const SPENT: &str = "energy-redemptions.rkyv";

fn main() -> io::Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let open = |path: &String| -> io::Result<_> {
        let dir = Path::new(path);
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("energy.lock"))?;
        lock.try_lock().map_err(io::Error::other)?;
        Ok((dir.to_owned(), lock))
    };
    let _held = lock()?;
    match args.as_slice() {
        [mode, source, flow] if mode == "import" => {
            if Path::new(MATRIX.0).try_exists()? {
                MATRIX.read::<Memory>()?;
                PROGRAMS.read::<Tuning>()?;
                JOURNAL.read::<Redemptions>()?;
                return Ok(());
            }
            let (source, _owner) = open(source)?;
            let mut tuning = Tuning::read(energy_nexus_emission::INITIAL_TUNING)
                .map_err(|error| io::Error::other(error.word()))?;
            tuning.flow.0.clone_from(flow);
            let (memory, tuning) = v6::admit(&source.join(SOURCE), tuning)?;
            let journal = v6::credits(&source.join(SPENT))?;
            PROGRAMS.write(&tuning)?;
            JOURNAL.write(&journal)?;
            // Publish the matrix last. Its name is the unit's completion
            // condition. Decoding both companions precedes publication.
            let checked: Tuning = PROGRAMS.read()?;
            let records: Redemptions = JOURNAL.read()?;
            if checked != tuning || records != journal {
                return Err(io::Error::other("companion verification failed"));
            }
            MATRIX.write(&memory)?;
            println!("Imported {} latest, {} history, {} reminders, {} decisions; lead {} minutes, Week floor {}%",
                memory.latest_vector.len(),memory.history.0.len(),memory.configuration.reminder_vector.len(),journal.0.len(),
                memory.configuration.redeem_expiring.0.0,memory.configuration.redeem_used_at_least.0.0);
        }
        [mode, source] if mode == "return" => {
            let (source, _owner) = open(source)?;
            let _: Memory = MATRIX.read()?;
            let journal: Redemptions = JOURNAL.read()?;
            v6::give_back(&source.join(SPENT), &journal)?;
            if v6::credits(&source.join(SPENT))?.0.len() != journal.0.len() {
                return Err(io::Error::other("not every decision was returned"));
            }
            println!("Returned {} judgements. Keep this place for its trial readings; use a new directory for the next import.",journal.0.len());
        }
        _ => return Err(io::Error::other(include_str!("../../transfer-usage.txt"))),
    }
    Ok(())
}
fn lock() -> io::Result<fs::File> {
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open("matrix.lock")?;
    file.try_lock().map_err(io::Error::other)?;
    Ok(file)
}
