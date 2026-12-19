# Proof-of-concept Memory fixture

`energy-e5722529.rkyv` is 617 bytes, with SHA-256
`1715a4770845a4ab172ef19f43c3261107eaf49ecb64fda94eba6bd29690ab3d`.
It is the bare rkyv archive written by Energy's proof of concept,
`e5722529cd80ea23b3ce3f2b6ef45104a692651c`, on signal-energy-nexus
`226ff14f`, meta-signal-energy-nexus `c20f401c` and signal-flow `74f4dae4`,
whose Address carries a Layer. No live file was read.

The proof-of-concept unit on ouranos started on 2026-11-06 at 13:39:26,
37 seconds after that commit. Its stores were `memory.rkyv` and
`translator.rkyv` under `~/.local/state/energy-nexus/`.

On 2026-11-09, a throwaway test (`crates/core/tests/old_fixture.rs`) in a
clone of that revision on the remote builder added signal-flow `74f4dae4` as
a core dev-dependency. The flake check `test` with `-L` printed the bytes in
hex, which were copied from the log.

The test used `Memory::configure` for Polling 5, Threshold Fair 25, the
reminders `Codex Low { Mind energyNexus Secondary }` and
`Claude Out { Psyche core Primary }`, RedeemExpiring 720, RedeemUsedAtLeast 3,
Target Codex SpendBy 1762450320 and WindowTarget Claude FableWeek Even.
Through `Memory::remember`, it recorded Claude (Session, Week, FableWeek),
Codex allowed with two resets, and Codex not allowed (Out). It then called
`Memory::save` and printed the file:

```rust
let path = std::env::temp_dir().join(format!("old-fixture-{}.rkyv", std::process::id()));
memory.save(&path).unwrap();
let bytes = std::fs::read(&path).unwrap();
println!("MEMORYFIXTURE {} {}", bytes.len(), hex(&bytes));
```
