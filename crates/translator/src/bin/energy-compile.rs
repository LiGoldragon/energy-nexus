//! Before the first start: the Memory of the Nexus and the Tuning of its
//! translator, from their datoms.

use std::io;

use energy_nexus_core::Memory;
use energy_nexus_emission::tuning::Tuning;
use translator::Compiling;
use translator_contract::{MATRIX, PROGRAMS};

fn main() -> io::Result<()> {
    MATRIX.compile::<Memory>("matrix.datom")?;
    PROGRAMS.compile::<Tuning>("programs.datom")
}
