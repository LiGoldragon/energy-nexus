# Provenance of the archives written before the envelope

Every fixture here was written by energy-nexus e5722529cd80ea23b3ce3f2b6ef45104a692651c, the
revision the proof of concept runs on ouranos (its unit started on 2026-11-06 at 13:39:26, 37
seconds after that commit; its memory is ~/.local/state/energy-nexus/memory.rkyv and
translator.rkyv). That code reads and writes bare rkyv archives with signal-energy-nexus 226ff14f,
meta-signal-energy-nexus c20f401c and signal-flow 74f4dae4, whose Address carries a Layer. No live
file was read to make them.

## `OLD_ARCHIVES` (memory_admission.rs)

Four archives of `Memory::default()` after one `configure(Set::Reminder)` with the recipient `Mind
energyNexus` and the layer Primary, Secondary, Tertiary, Quaternary, printed by a throwaway test in
a worktree of e5722529 with one dev-dependency, signal-flow 74f4dae4. 142 bytes each; they differ at
one offset, 49, the Layer discriminant 0 to 3.

- layer 0: sha256 fa9a442a82f4a0d61e751e1d5531155ff4ee1da52a17c13f8f60876c7bce7f30
- layer 1: sha256 27db5fd741bf0be23b0ee238ac828ec35c70bbf0ebeb5ebdf95b0d7e6bbdaadc
- layer 2: sha256 bd3370a7273169496efce6dac5ced18d31d5425a2f158a765cf401f5659119b1
- layer 3: sha256 7377c0595d0ec957c48a36a4d5f0da676d3f79f2cf1b871d2fdff393fb5aec8c

## `fixtures/energy-e5722529.rkyv` and `fixtures/energy-translator-e5722529.rkyv`

Made on 2026-11-09 on the remote builder by a clone of e5722529 with two throwaway tests and one
dev-dependency (signal-flow 74f4dae4 for energy-nexus-core, one line added to Cargo.lock), built
through the flake check `test` with `-L`; each test printed its file in hex, copied from the log.

- `energy-e5722529.rkyv`, 617 bytes, sha256
  1715a4770845a4ab172ef19f43c3261107eaf49ecb64fda94eba6bd29690ab3d: the file e5722529's own
  `Memory::save` wrote for a Memory configured with Polling 5, Threshold Fair 25, the reminders
  `Codex Low { Mind energyNexus Secondary }` and `Claude Out { Psyche core Primary }`,
  RedeemExpiring 720, RedeemUsedAtLeast 3, Target Codex SpendBy 1762450320 and WindowTarget Claude
  FableWeek Even, after three readings: Claude (Session, Week, FableWeek), Codex allowed with two
  resets, and Codex not allowed (Out).
  The daemon keeps the same immutable fixture in its own `tests/fixtures/`
  so that its test checks the startup journal without reading a sibling crate.
- `energy-translator-e5722529.rkyv`, 157 bytes, sha256
  bc0b57c6d6140a49431161bf798be37de030db0deddda1367cac1fe4191d6270: `rkyv::to_bytes` of
  `Programs`, the call e5722529's `Translator::configure` writes the file with, holding the three
  paths the live file names (flows/ff3882/activation-places.md): the Codex program, Flow
  `/home/li/.local/bin/flow-0.51` and the Claude credentials.

```rust
// crates/core/tests/old_fixture.rs at e5722529, abridged: every Set above through
// Memory::configure, the three readings through Memory::remember, then
let path = std::env::temp_dir().join(format!("old-fixture-{}.rkyv", std::process::id()));
memory.save(&path).unwrap();
let bytes = std::fs::read(&path).unwrap();
println!("MEMORYFIXTURE {} {}", bytes.len(), hex(&bytes));

// crates/translator/tests/old_programs.rs at e5722529
let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&programs).unwrap();
println!("PROGRAMSFIXTURE {} {}", bytes.len(), hex(&bytes));
```

## `fixtures/energy-v4-4c3a293.rkyv`, written by `fixtures/writer.rs`

A Memory of format version 4 (envelope `ENXMEMRY`, version 4), 894 bytes, sha256
19995eca459266b41eff3e75e4617c0195cd90a04523767427d1fc16eb31fe64. Made on 2026-12-10 on the
remote builder: `git archive 4c3a293` of energy-nexus (0.6.6, the last main on the version 4 layout)
unpacked into a `mktemp -d` directory, on that revision's own pins (signal-energy-nexus 3ff43e1,
meta-signal-energy-nexus a4f518f, signal-flow 0.90.0 at 19f2332), `writer.rs` copied to
`crates/core/examples/writer.rs` there, and `cargo run --example writer -- <directory>/energy.rkyv`;
the file was copied back and the directory removed. It holds four readings (Claude twice, Codex
twice, one Codex reset credit), every setting (a threshold, redeem settings, a Codex `SpendBy.{ 48 92 }`
target, a span, an override, a baseline, a zone) and one reminder, `Codex Low { Mind energyNexus Sol }`,
whose recipient is signal-flow 0.90.0's `Address`.

## `fixtures/energy-v5-c827bd9.rkyv` and `fixtures/energy-translator-v1-c827bd9.rkyv`

Written on Prometheus using `git archive c827bd9` in a temporary directory,
with `fixtures/write-v5.rs` copied to `crates/daemon/examples/programs-fixture.rs`
and run as `cargo run --locked -p energy-nexus-daemon --example programs-fixture -- <directory>`.
This uses the previous daemon's format-5 writer and the previous translator's
format-1 writer, without reading a live store. The Memory contains a Codex
reading, an 87% baseline and a faculty reminder; the translator archive
contains three synthetic paths, including the retired Flow field.

- `energy-v5-c827bd9.rkyv`: sha256 `f74337a61eeb5885a5a4d4ba5fed23b9f96b619f5ba96fdc7c9b150153cf0695`.
- `energy-translator-v1-c827bd9.rkyv`: sha256 `6cf3a7e4480b69da2d95218b923980035a9b210c63b712374607b3631c11118e`.
