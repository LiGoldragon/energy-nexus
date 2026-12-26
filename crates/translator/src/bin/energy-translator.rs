use energy_nexus_translator::{Translating, Translator};
use energy_nexus_wire::{Place, PlaceName};
use std::num::NonZeroU64;

/// How long a call waits, in seconds, where the start does not say.
const WAIT_SECONDS: u64 = 30;

/// The fourth argument is how long one call to Codex, to Claude or to Flow
/// waits for its answer, in whole seconds.
fn main() {
    let mut arguments = std::env::args().skip(1);
    let name = arguments
        .next()
        .expect("usage: energy-translator NAME RUNTIME STATE [WAIT_SECONDS]");
    let runtime = arguments.next().expect("runtime").into();
    let state = arguments.next().expect("state").into();
    let seconds = arguments.next().map_or(WAIT_SECONDS, |seconds| {
        let seconds = seconds.parse::<NonZeroU64>();
        seconds.expect("the wait is a number of seconds").get()
    });
    Translator {
        place: Place {
            name: PlaceName(name),
            runtime,
            state,
        },
        wait: std::time::Duration::from_secs(seconds),
    }
    .serve()
    .expect("serve translator")
}
