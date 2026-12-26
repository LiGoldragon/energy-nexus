//! The translator, beside the Nexus.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;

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
    TUNING.serve(|stream| stream.tune::<Tuning>())?;
    TRANSLATOR_META.serve(|stream| stream.carry::<meta::Input, meta::Output>(&NEXUS_META))?;
    TRANSLATOR
        .serve(|stream| match stream.brings_signal()? {
            true => stream.emit::<Emission>(),
            false => carry(stream),
        })?
        .join()
        .map_err(|_| io::Error::other("translator"))
}

/// Reads an input; writes each output until the Nexus closes: who subscribes
/// hears every change, a line each.
fn carry(mut stream: UnixStream) -> io::Result<()> {
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    let input = match Input::read(&text) {
        Ok(input) => input,
        Err(error) => return stream.write_all(error.word().as_bytes()),
    };
    let Ok(mut nexus) = UnixStream::connect(NEXUS.0) else {
        return stream.write_all(Unobserved::Unsubmitted.word().as_bytes());
    };
    nexus.say(&input)?;
    let end = if input == Input::Subscribe { "\n" } else { "" };
    while let Ok(output) = nexus.hear::<Output>() {
        write!(stream, "{}{end}", output.word())?;
    }
    Ok(())
}
