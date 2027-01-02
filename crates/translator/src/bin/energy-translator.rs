//! The translator, beside the Nexus.

use std::io;
use translator_contract::{Connection, FirstAnswer, CLASSIC_STOCK_LIMITS as LIMITS};

use energy_nexus_emission::tuning::Tuning;
use energy_nexus_emission::Emission;
use meta_signal_energy_nexus as meta;
use nexus::Unobserved;
use signal_energy_nexus::{Input, Output};
use translator::{Translating, Worded};
use translator_contract::{
    Resting, Serving, Speaking, NEXUS, NEXUS_META, PROGRAMS, TRANSLATOR, TRANSLATOR_META, TUNING,
};

fn main() -> io::Result<()> {
    PROGRAMS.read::<Tuning>()?;
    TUNING
        .with_limits(LIMITS)
        .serve(|stream| stream.tune::<Tuning>())?;
    TRANSLATOR_META
        .with_limits(LIMITS)
        .serve(|stream| stream.carry::<meta::Input, meta::Output>(&NEXUS_META))?;
    let public =
        TRANSLATOR
            .with_limits(LIMITS)
            .serve(|stream| match stream.brings_signal()? {
                true => stream.emit::<Emission>(),
                false => carry(stream),
            })?;
    energy_nexus_core::ready()?;
    public.join().map_err(|_| io::Error::other("translator"))
}

/// Reads an input; writes each output until the Nexus closes: who subscribes
/// hears every change, a line each.
fn carry(stream: Connection) -> io::Result<()> {
    let input = match stream.read_request::<Input>()? {
        Ok(input) => input,
        Err(error) => return stream.write_text(&error.word()),
    };
    let Ok(mut nexus) = Connection::connect(NEXUS.0, FirstAnswer::Unbounded, stream.limits())
    else {
        return stream.write_text(&Unobserved::Unsubmitted.word());
    };
    nexus.say(&input)?;
    let end = if input == Input::Subscribe { "\n" } else { "" };
    while let Ok(output) = nexus.hear::<Output>() {
        stream.write_text(&format!("{}{end}", output.word()))?;
    }
    Ok(())
}
