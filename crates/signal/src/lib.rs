//! The Energy Nexus's ordinary contract, generated from `ethos/signal.ethos`,
//! and its vocabulary, from `ethos/library.ethos`.

#[rustfmt::skip]
#[path = "generated/library.rs"]
mod library;
#[rustfmt::skip]
#[path = "generated/signal.rs"]
mod signal_contract;

/// The vocabulary's, which the contracts that import it compose.
pub use library::DIGEST;
pub use library::*;
pub use signal_contract::*;

/// A call that brought no answer of a provider: its cause alone.
pub fn failed(cause: Cause) -> Failure {
    Failure {
        cause,
        status: Status(None),
        retry_after: RetryAfter(None),
    }
}
