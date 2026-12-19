//! Frozen archives shared by Energy's integration tests.

/// A complete Memory archive written by the proof of concept (e5722529).
/// Its provenance is in `fixtures/provenance.md` beside the archive.
pub const PROOF_OF_CONCEPT_MEMORY: &[u8] = include_bytes!("../fixtures/energy-e5722529.rkyv");
