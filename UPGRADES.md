# Upgrades

A level crossed between two questions is told to nobody unless a scheduled
window-reset reading sees it. Pushed quota/usage events (primary-k5q9) are
one way to see those crossings; they are not implemented here.

## 0.14.1 — Logos

Energy's declarations, generated-code check and generator configuration
move from Ethos to Logos, with Logos Zero 55.0.0. The Rust API, ordinary
and meta contracts, archive layout and Flow/Translator pins do not change
from 0.14.0.

## 0.14.0 — History and Flow 1.10.5

The Matrix keeps changes in accepted readings in order, including changes
that do not move the level. For each provider, a reading equal to its latest
one apart from the time updates Latest but adds no history entry. A reading
of another provider does not change that comparison. A failed read also
adds no entry. There is no new client request. Each Memory write includes
the history, so the archive and the cost of writing it increase as reading
changes accumulate.

The layout of `matrix.signal` changes. Keep the old archive and create the
new one in a fresh place from `matrix.datom` and `programs.datom`. In
`matrix.datom`, History is a vector between the latest readings and the
settings (use `[]` when starting without history). Neither a 0.13 archive
nor the old `energy.rkyv` is upgraded in place. Keep the old program and its
unchanged state together for return.

The daemon, translator and clients change together. Energy now uses the
ordinary contract of Flow 1.10.5, including the updated refusal types; use
that Flow revision for reminders. Both Energy contracts are taken from this
workspace. For the from-main change, see 0.13.0 for the new sockets, command,
unit requirements, and settings. No unit or running program is changed here.

The 0.13.1 wire shape `ConfigureRefused.String` remains; unlike the
Vision's named refusal cases, it gives the setting rule's words.

This release is on main. The former main, 0.9.20 (`416befc`), is kept on
the branch `release/0.9`: it remains the matched package for the older Flow
0.104.3 greeting and its existing archive, with Ethos Zero 36.0.0, and is
what a Home that has not switched pins. The present one drops that greeting
and is not an in-place archive upgrade.

The standalone `signal-energy-nexus` and `meta-signal-energy-nexus` mains
stay at 0.11.1 for that older runtime; the current contracts are in this
workspace. Both repositories' `night/energy-less` branches (0.12.0) were
for the intermediate 0.10.x runtime, before both contracts moved inside.
Both `ethos-adoption-1b1fb0` branches (0.11.2) were incomplete turnover
drafts that stayed with the retired external-contract path. Neither pair
is adopted; no branch is deleted.

## 0.13.1 — On Flow's contract of now

It speaks the contract of Flow `6421b835`, where a message Flow could not
begin is `Unbegun`. Memory is that of 0.13.0; both programs change together.

- `ConfigureRefused.TargetExceedsWeek` is out: a target of more hours than
  the week is taken, and paced as Even. `ConfigureRefused` is now the words
  of the rule, with no `RuleRefused` before them.
- After a mistake in `programs.datom`, `energy-compile` says `File exists`:
  take `matrix.signal` away by hand, then run it again.

## 0.13.0 — Beside Flow 1.6.0, on the shared translator

No turn end is read any more. A question always reads its provider, a redeem
reads first, and a window's reset is read a second after it. So a level is
found when somebody asks, or at a reset, and a reminder is sent then.

The two contracts are in this repository, `crates/signal` and
`crates/meta-signal`, each with this version: `signal-energy-nexus` and
`meta-signal-energy-nexus` are not taken from their own repositories any more.

- `Read` answers `{ Reading ⟦Pace⟧ Option<Failure> }`: whether turn ends come
  is out.
- A Recipient is an address of Flow's own, `{ Code Energy }`.
- `CodexProgram` and `Credentials` are no settings: they are in the
  translator's `programs.datom`, said whole to `tuning`. `Cause.Unset` is out
  with them.
- There is no greeting and no Caller.

Memory is not upgraded. The settings are written once in `matrix.datom`, with
the latest readings or none, and compiled; `energy.rkyv` and `energy.lock` are
read by nothing.

Both programs run in one directory and take no argument: `README.md` has what
is there. The unit takes its own sockets away before each start, sets
`WorkingDirectory`, and is not `Type=notify` any more. The commands
`energy-nexus` and `energy-nexus-meta`, and their configuration file, are
gone: `say translator` and `say translator-meta` are the same. `energy-pace`
takes the `nexus` socket first.

## 0.10.2 — A reading within the reset's own second is read once more

Contracts and Memory are those of 0.10.0. A provider may tell its old window
for a moment after the reset: a reading taken in that second keeps the alarm
of the second after it.

## 0.10.1 — What the audit found, where the mend is no larger

Contracts and Memory are those of 0.10.0.

- A redeem of one reset carries one idempotency key however often it is
  asked, so a redeem whose answer was lost spends no second reset.
- What Codex refused before a window reset opens no redeem after it.
- A subscriber is kept as it is told `Subscribed`: no change falls between.
- A window's reset is read a second after its instant.
- A provider that said how long to wait is asked again at the next read all
  the same: every read is a call, and its answer is what the provider says.
- What a Codex app-server writes to its error output is in the translator's
  journal.

## 0.10.0 — Say what the provider says, and keep the latest reading alone

Contracts: signal-energy-nexus 0.12.0 and meta-signal-energy-nexus
0.12.0; their `UPGRADES.md` name each change. The daemon, the translator
and the clients are one package and change together.

What a client's text looks like has changed: `Read` answers
`Some.True`/`None` where a provider may be silent, a fourth field with why
the provider could not be read anew, and `Absent` where no turn end reaches
Energy; `Refused.ProviderDown` carries the failure and not the provider's
name.

Memory: format version 7. A file of format version 6 (0.9.0 to 0.9.20) is
read, its settings and latest readings carried and its history left, and
is written in version 7 by the next change; to go back to 0.9.20, keep a
copy of `energy.rkyv` taken before the start. A file of an earlier format is
refused and left as it is: start 0.9.20 on it first. `energy-translator.rkyv`
is not read any more, for the same reason.

Taken out: the history of readings, which nothing read; the notice of a
spent Session, which stands `Spent` in the pace; the upgrades of Memory
formats 1 to 5; the removal of sockets at a stop and of what an earlier
start left staged: a stop is the kernel's, and the next start replaces what
is left.

The translator's optional fourth argument, whole seconds, is now how long
every call waits, to Codex and Claude as to Flow.


## 0.9.20 — Restore turn-end reads on Flow 0.104.3

The translator greets Flow's ordinary Signal 0.91.0 at the running
revision, reads its turn-end frames, and sends reminders to named
targets on that contract. Energy's own contracts and Memory format
do not change. `energy-pace` marks readings older than a day stale.
A reminder recipient still uses Energy’s old spelling: `Configure.Reminder.{ Codex Low { Code energy } }` is valid, while `{ Code Energy }` is refused. When upgrading from 0.8.0, use `Configure.CodexProgram.<path>`, not `Configure.Program.{ Codex <path> }`.

## 0.9.19 — Share journal formatting and pin startup and reading diagnostics

The daemon and translator use one wire journal type with their own
prefix datoms. Tests run each process with an absent notification
socket and check its readiness failure prefix, and pin the translator's
journal when a Claude reading fails. No contract or Memory format
change.

## 0.9.18 — Give each Energy process its own journal prefix

The daemon and translator label their journal messages, including
readiness and socket stage cleanup, from one name per process. The
wire crate reports cleanup failures to its caller without writing a
journal line. No contract or Memory format change.

## 0.9.17 — Name Energy Memory siblings and test canonical socket stages

Energy derives the Memory lock and staged write paths from its Memory
path. Socket cleanup diagnostics carry the Energy journal prefix. A
regression test verifies that a leading-zero PID spelling is not treated
as an abandoned stage. No contract or Memory format change.

## 0.9.16 — Lock Energy State before clearing startup stages

The daemon locks `energy.lock` from startup until exit, so a second
daemon cannot clear or write Memory even with a different Runtime.
An unremovable Memory stage still refuses startup. Socket stage
cleanup reports the affected path and continues. No contract or
Memory format change.

## 0.9.15 — Keep test-only builds out of the production graph

Build-base 0.1.2 checks the dependencies of production packages at
evaluation, including statically linked test-only libraries. The Nix
store closure is still checked, and the gate lists the marked fixture.
No runtime, contract or Memory format change.

## 0.9.14 — Clear abandoned startup stages

The daemon discards an abandoned `energy.new` without replacing the
kept Memory. The daemon and translator remove abandoned staging
sockets for their own names before binding. Other Nexuses’ stages and
stages of other live processes are left alone. No contract or Memory
format change.

## 0.9.13 — Journal each legacy provider path

Startup reports which legacy paths were carried, which paths Memory kept
and what archive values were set aside, and which paths were absent in
both sources. Readable archives are still removed after any required
save succeeds. An empty archive with no pre-existing Memory seeds new
Memory; it is not reported as superseded. The readiness test now
interrupts a real socket receive before sending the datagram. No
contract or Memory format change.

## 0.9.12 — The gate checks the default package for test-only crates

Build-base 0.1.1 warns about invalid test-only metadata and verifies that
the test fixture is absent from the default package's store closure and
joined inputs. This changes the build gate only, not the daemon, contracts
or Memory format.

## 0.9.11 — Carry missing legacy provider paths independently

A readable legacy Programs archive fills each missing provider path without
overwriting one already in Memory. It is retired as carried after a
successful save, or as superseded if it contributed no path. A failed save
still refuses startup and leaves both files in place. The daemon no longer
declares the unused test-only `nix` signal feature. Daemon integration tests
retry interrupted readiness reads within their original timeout. No
contract or Memory format change.

## 0.9.10 — The fixture declares itself test-only

The fixture's Cargo manifest now marks it test-only on build-base 0.1.0.
It is still linted, checked and documented, and stays out of the default
package without a list in the flake. The proof-of-concept revision and
contract pins are recorded once, beside the unchanged Memory fixture.
No production behavior, contract, or Memory format change.

## 0.9.9 — Repaired legacy Programs can be carried on startup

When a legacy Programs archive becomes readable and current Memory has no
provider paths, the daemon saves those paths into Memory before retiring the
archive. A failed save leaves both files in place. Existing provider
configuration still takes precedence. The place tests now use the same
daemon owner and event timeout as the other daemon integration tests, so
they also kill and reap the child on unwind. No contract or Memory format
change.

## 0.9.8 — The fixture crate joins the gate, not the default package

The shared Memory fixture now inherits the workspace's edition and Rust
version. Its own check lints it, and rustdoc checks every library member,
including the fixture, without a hand-maintained list. The fixture stays out
of the default package and its provenance lives beside the unchanged bytes.
No production behavior, contract, or Memory format change.

## 0.9.7 — Unreadable legacy Programs stay in place

The daemon journals an unreadable Programs archive at every start and leaves
it for a person to inspect or remove, even with current Memory. Only a
readable archive is retired. The missing-setting journal hints are tested
against the meta reader. No contract or Memory format change.

## 0.9.6 — The daemon integration tests always reap their child

The first-reading and Flow-return scenarios own their daemon through shutdown.
If an assertion unwinds either test, it kills and reaps the daemon instead of
orphaning it with the output pipe held open. No production change.

## 0.9.5 — The gate checks both core builds, formatting and docs

`checks.<system>.default` is the whole gate: core's default and `datom`
checks both run, the workspace must be formatted, and rustdoc warnings in the
production libraries are errors. The daemon dependency boundary also rejects
an incomplete inventory. The unused `checks.test` aggregate is retired.

The core and daemon tests share a dev-only crate holding the one proof-of-concept
Memory archive. No production behavior, contract, or Memory format changes.

## 0.9.4 — One first open and typed provider settings

Energy's five crates share version 0.9.4. Set the executable with
`Configure.CodexProgram.<path>`; `Configure.Credentials.<path>` is unchanged.
Ordinary Signal owns both types; meta, Memory and Emission import them.
The ordinary wire and format-6 Memory stay unchanged. The meta greeting moves.

Only the place-aware open can upgrade and save Memory. It journals a legacy
Programs archive it cannot read and proceeds without the settings. It retires
the old source after the combined save, or when current Memory already
supersedes it. A failed combined save leaves the old sources in place. Missing
provider settings are named in the journal; ordinary answers are unchanged.

## 0.9.2 — Per-crate Nix builds

Daemon and translator 0.9.2, core 0.8.1, emission 0.9.1; wire unchanged. Energy uses build-base and the committed crate2nix graph. Each crate builds from its own directory, including its Ethos inputs; the daemon's archive test likewise reads its fixture from its own crate. The gate runs the workspace tests and the daemon's normal-dependency boundary, as before, and checks that the generated Cargo graph is current. The default package still provides all five executables. No contract or Memory change.

## 0.9.1 — Codex fixture follow-up

Daemon and translator 0.9.1. The daemon's first-reading and Flow-return tests use one checked-in Codex fixture with a private log per test. The translator's reap test opens the original child's procfs status file before the call and checks that file, not a newly looked-up PID, after the answer. No contract or Memory change.

## 0.9.0 — Programs belong to Nexus Memory (format 6)

Daemon, translator and emission 0.9.0; core 0.8.0, wire unchanged. Pins meta-signal-energy-nexus 0.11.0 (`071820faff9e354516aeb915057ef3440c1a5370`); the ordinary contract is unchanged. Deploy the daemon, translator and clients together.

`Configure.Program.{ Codex <path> }` and `Configure.Credentials.<path>` keep their text forms. The translator forwards both to the daemon's meta socket; only the daemon saves them. Codex rate-limit reads and reset consumption carry the typed `CodexProgram` on each emission, and Claude usage carries `ClaudeCredentials`. When the needed path is absent, the daemon answers as before (the held reading, or the provider down) without emitting a provider call. Reminders still go to Flow over its socket; a Flow program is still refused.

On startup the daemon upgrades `energy.rkyv` to format 6, carrying format 5's readings, levels, settings and faculty reminders. If `energy-translator.rkyv` is present, its Codex and Claude paths are carried in the same save, including when there is no prior `energy.rkyv`. The unused Flow path is not carried. Both the enveloped and bare translator archives are read; the old file is left unchanged and ignored once format 6 exists. A refused read or write leaves the old files in place. The translator itself neither opens nor writes Memory.

## 0.8.1 — Codex app-server reap fixture

Translator 0.8.1. The test runs a checked-in fixture rather than writing a script it immediately executes. It checks that the answering app-server's PID no longer exists when the call returns. No change to the contracts or Memory.

## 0.8.0 — Ethos Zero 36 and Flow's train; a recipient is Flow's Faculty; Memory format version 5

Emission 0.8.0, core 0.7.0, daemon 0.8.0, translator 0.8.0, wire 0.5.2. On signal-energy-nexus 0.11.0 (`5ab42b288d28db749c1889f9605e3189b6e51247`) and meta-signal-energy-nexus 0.10.0 (`0856e4df9cf0df7c4355dd4b639d35c02b0e86ef`), their published revisions.

**The move onto Ethos Zero 36 and the train.** The pins are Flow's train: signal 13.0.0 (`5864ab82392be20e01708a01c92c2e3638c49461`), datom-codec 0.40.0 (`740e59ca7f30ab6faa675537d896fb9a38f46d1c`), protos 0.37.0 (`e1d7e966f5c2fbaa62c6fa543f1717f461eaa2a3`), ethos-zero 36.0.0 (`e6081fccf52a60b8facd8f66b79f733f5e093689`, the build dependency of core, emission and translator) and signal-flow 0.93.0, the contract inside the `flow` repository at `58d9a7aef57b064bfa62de4a36730e0ea57de3dd` (Flow 0.99.0), whose `flow-ethos` is a dev-dependency for the `Role` and `Domain` a test builds a faculty from. `Cargo.lock` holds one each of signal, datom-codec, protos and ethos-zero. Every generated file is ethos-zero 36's, regenerated by its CLI and not edited: the Ethos takes the leading colon on crate imports and `⟦ T ⟧` for a vector, and the generated Rust derives `Compositional`. `ethos/operation.ethos` is a `Library` (the `Operation` root is gone) of the same types, `Operation`, `Outcome` and `LevelChange`; its generated Rust is the same but for the order of `Old` and `LevelChange`. `ethos/memory.ethos` and `ethos/programs.ethos` take the `Matrix` head with five sections and generate the same records. The generated `Answerable` of the emission Signal gains `type Answer`, and signal 13 names a refused greeting `HandshakeReceipt::ContractMismatch`, which the translator reads where it read `GreetingRefused`. The repository is formatted by `cargo fmt` and clean under `clippy -D warnings` on the builder's toolchain (`Hours` and `Percent` are `Copy`; a `Memory` test helper and a test clock take a type alias); the wire crate's one `map_or` is the only change to its code.

**A recipient is a Faculty.** Flow 0.99.0 names a flow by its faculty, `{ Role Domain }`, and signal-flow 0.92.0 removed the three-field `Address`, `Aspect` and `Target`. `Recipient` is now `Faculty`, a wire change carried with signal-energy-nexus 0.11.0 and meta-signal-energy-nexus 0.10.0: a reminder's datom text is `Configure.Reminder.{ Codex Low { Code energyNexus } }`, where it was `{ Mind energyNexus Sol }`. The translator sends a reminder or a Session-spent fault as `Send.{ <faculty> Notice.«…» }` (`TargetedRequest.{ Faculty SendableRequest }`), and reads Flow's `TurnEnd.{ Faculty HarnessKind FlowId ObservedAt }`; the provider is still the harness's. No three-field address remains in the code but the frozen `addressed` module that reads old archives. The contracts' digests move, so a 0.6.6 peer is refused at its greeting; the daemon, the translator and the three text clients deploy together with Flow 0.99.0.

**The store goes from envelope 4 to 5.** `energy.rkyv` (`ENXMEMRY`) is format version 5: its reminder's recipient is a `Faculty`. A version 4 file is read in its frozen layout (`version4`, with the reminder as `addressed::Reminder`, the address as it archived) and upgraded on open, then saved as version 5 as after every older upgrade: every reading, level and setting is carried equal, and a v4 reminder is not carried and is set again on the new wire. No address maps to a faculty, so every reminder of version 4 is listed, as `NotCarried::Reminder(UnmappedReminder::Addressed)`, and the daemon names each on its standard error with how to set it again (`energy-nexus-meta 'Configure.Reminder.{ <Provider> <Level> { <Role> <Domain> } }'`); `UnmappedReminder::Layered` is the archive written before the envelope, unchanged. Versions 1 to 3 held the same address, so their reminders are not carried either and are listed first, before the targets. Frozen files: `crates/core/tests/fixtures/energy-v4-4c3a293.rkyv`, written by `writer.rs` beside it on 0.6.6 (4c3a293) on its own pins, and the tests that open it. `energy-translator.rkyv` is format version 1 still: its `Programs` are unchanged, and its fixture reads as before.

## 0.6.6 — 0.6.4 and 0.6.5 are held off main

Emission 0.6.3, core 0.5.6, daemon 0.6.6, translator 0.7.3.

0.6.4 (every new reading pushed, guuc 234) and 0.6.5 (a reset about to expire redeemed on its own alarm, guuc 136) wait on his review on the branch `guuc-held-08ec3a`, and main takes them back: the code is 0.6.3's, byte for byte, under new numbers, on signal-energy-nexus 0.8.1 (`3ff43e1`) and meta-signal-energy-nexus 0.7.2 (`a4f518f`). Its deployment is 0.6.3's. If 234 and 136 go ahead, the branch is folded back.

## 0.6.3 — Flow 0.97's contract; a reminder is Signal on Flow's socket

Wire 0.5.1, emission 0.6.1, core 0.5.3, daemon 0.6.3, translator 0.7.1. On signal-energy-nexus 0.8.1 (`3ff43e1`) and meta-signal-energy-nexus 0.7.2 (`a4f518f`).

**Flow's contract as Flow speaks it.** The translator speaks signal-flow 0.90.0, the contract inside the `flow` repository at `19f2332`, which the Flow Nexus 0.97.1 to 0.97.3 is built with (digest `-3381104060865735048`), where it spoke the standalone signal-flow 0.68.0 (digest `-2011254617036614392`), which Flow has refused at the greeting since 21 November, so no turn end reached Energy and its readings went stale. Signal 11.2.1 (`da03529`), Datom Codec 0.35.0 (`8c83c8e`) and Protos `88d3cdb` are Flow's, written once in the workspace by the rev strings Flow writes. The turn-end subscription is unchanged in shape.

**A reminder is Signal.** A reminder, and a Session spent out, is a Notice sent on `flow.sock` at the place: its own connection, the greeting, `Send` of a `TargetedRequest` (`Addressed.<recipient>`, `Notice.«…»`), and Flow's one answer, `SendAccepted` the notice sent; any other answer, a refused greeting or no Flow is the notice down, told on the translator's journal with the answer. Each read of Flow's answers waits the greeting wait. No program is run for it: `Configure.Program.Flow` is refused (`ConfigureRefused.RuleRefused`), and a Flow program kept in `energy-translator.rkyv` is carried and not read (its format is unchanged).

**The dependency boundary.** Flow's library crate, flow-ethos, which the reminder `Address` comes from, depends on Datom Codec and Protos; the daemon's dependency check reads its tree without that crate, so a text dependency of Energy's own still fails it.

**Deployment.** The translator and the daemon deploy together, with Flow 0.97.1 to 0.97.3 at the place. Flow 0.98.0 speaks another contract, a faculty in place of an address, and needs Energy's next pin. Memory is unchanged.

## 0.6.2 — a new memory spends each provider a day before its reset

Core 0.5.2, daemon 0.6.2. A memory made new, with no `energy.rkyv` yet, gives Claude and Codex the target `SpendBy.{ 24 100 }`, the whole week spent a day before it resets (vision energy-management, "Usage is meant to be spent"), where it gave `Even`. A memory on disk keeps the targets it holds, and `Configure.Target` sets one as before. Memory is unchanged.

## 0.6.0 — a reading Flow's refused subscription left stale says so

On signal-energy-nexus 0.8.0 (`87f3c38`) and meta-signal-energy-nexus 0.7.1 (`a159fa4`); the translator speaks signal-flow 64 to Flow 0.56 (0.5.1).

When Flow refuses the translator's turn-end subscription because the two speak different contracts (`GreetingRefused.ContractMismatch`, or `Greeted` naming another digest), the translator tells the daemon on the emission socket, `TurnEndsRefused.ContractMismatch.{ Since OwnContract FlowContract }`, and writes a `CONTRACT MISMATCH` line to its journal. The daemon holds `TurnEndSubscription.Mismatched` from the first refusal's instant until Flow takes a subscription again (its opening, `TurnEndsObserved`, sets `Held`), logs `STALE`, and every `Read` answers with it. `energy-pace` prints each provider's read time in the system's zone and its age, and, while `Mismatched`, `STALE`, since when and both digests, so an old figure is not shown as current. The state is the running daemon's; Memory does not hold it, and a restarted translator tells it again on its first refused look.

**Deployment.** The daemon, the translator and the three text clients deploy together: the ordinary contract's digest moves (`8351560973109316117` to `7365813284414732128`), and the emission socket gains an output. Memory is unchanged.

## 0.5.0 — a SpendBy target is hours before the window resets, and recurs; Memory format version 4

All five packages move to 0.5.0, on signal-energy-nexus 0.7.0 (`16c7ad9`) and meta-signal-energy-nexus 0.7.0 (`33ec917`), whose `Target.SpendBy` is `{ Hours Percent }` in place of `{ Instant Percent }` (Fable's ruling: a target stated against the window's reset recurs). Nothing else recurs.

A target governs both week windows, Week and FableWeek (Fable's rulings 7srm, then oxgm, on the living's words: hitting the five-hour window says there is a pace that cannot be overcome; a burst is a sign of panic and a bad workflow; if we hit the five-hour window, there is a fault in our rate of work). `ProviderTarget.{ Provider Target }` applies to its provider's Week and FableWeek windows alike, each paced by it on its own use; the Session takes no target. The refusal bound stays the Week window. `WindowTarget` and `Configure.WindowTarget` are gone.

**A Session spent out is a fault in the pace.** A Session window used to 100 percent stands `Spent` in its `Pace` (`Standing.[ Over Under On Spent ]`): the session is a ceiling on the rate of work, so a spent session is told as a fault in the pace, and `energy-pace` says so. It is sent, once per session window, to whoever a reminder of that provider names (each recipient once, at any level), as a `SendFault` emission the translator sends through Flow as `Energy <Provider> Session is spent out: a fault in the pace of work.` Once per window: a reading is told when its Session is spent and the reading before it was not, or its Session window had already reset when this one was taken. The Operation gains `Faulting` and `Faulted`; the emission `SendFault` and `FaultSent`.

**A target beyond the week is refused.** `Configure.Target` for a `SpendBy` whose hours exceed the Week window's duration, as the provider's held reading says (10080 minutes is 168 hours), answers `ConfigureRefused.TargetExceedsWeek.<ProviderTarget>`; with no reading held for the provider it is accepted, and paced evenly in a window too short for it. `ConfigureRefused` is an enum: `TargetExceedsWeek.ProviderTarget` and `RuleRefused.String`.

**Deployment.** The daemon, the translator and the three text clients deploy together, in one Home generation: both contracts' digests move (a 0.6.0 peer is refused at its greeting rather than reading hours as an instant), and the first start upgrades `energy.rkyv` from format version 3 to 4.

**Pace.** A `SpendBy.{ Hours Percent }` target falls `Hours` before each window's `Resets`: the instant is the window's reset minus the hours, recomputed from every reading, so a target set this week applies to the next window after the reset, and every one after, with no setting again. A Week shorter than the hours (a target accepted before any reading was held) is paced as `Even`, and its `Pace` says `Even`; a Week exactly as long is paced from its start. Between the target's instant and the reset the window is past its target: expected is the percent, zero hours are left. `energy-pace` prints `<percent>% by <hours> hours before the window resets`.

**Rules.** Hours are a whole number, none or more (`Configure` refuses a negative number, and every memory read or written keeps the rule), and percent 0 to 100 as before. `Configure` refuses hours beyond the Week as the held reading says (above).

**Memory format version 4.** Format version 3 is a frozen layout (`version3`); versions 1 and 2 and the archive before the envelope are carried through it (an earlier `SpendBy` instant is the whole window, 100 percent). A stored `SpendBy.{ Instant Percent }` cannot become hours without a reset, so it is carried as `SpendBy.{ Hours Percent }`, Hours = (the reset of the window the latest reading for its provider holds - the instant) / 3600, rounded to the hour, when a reading is held and a window holds the instant, else as `Even`. A provider target is read against the Week window of the latest reading held for its provider, hours from none to the window's duration. A stored window target has no place in version 4 and is dropped (only the wording of its log line moved: a target is the provider's, for its Week and FableWeek windows). The daemon logs each one at start, `energy-nexus: target <provider> SpendBy.{ <instant> <percent> } stated an instant, which a target stated against the window's reset has no place for; carried as SpendBy.{ <hours> <percent> }: the Week window resets at <instant>` or `carried as Even: no reading is held for the provider` / `the Week window of the latest reading does not hold that instant`, and `energy-nexus: window target <provider> <window> dropped: a target is the provider's, for its Week and FableWeek windows; it was <target>`. Core's `NotCarried` (the `Persisted::Uncarried`) is a reminder, one such target or a dropped window target. The version 4 `Configuration` holds `Targets` and no window targets.

**Tests.** `tests/spend_by_recurrence.rs` (recurrence into the next window, past the target, zero hours, the target on both week windows (Week and FableWeek paced alike, FableWeek on its own use) and none on the Session, a Week exactly as long as the hours, a Session spent out standing `Spent`, the refusal beyond the week, validation), the daemon's unit tests (a spent Session told once per session window to each recipient a reminder names; a Week at 100 told to no one), the translator's (the fault as the Flow datom), `tests/memory_admission.rs` (format version 3 carried: hours, no reading, no Week; window targets dropped; version 2 and the proof-of-concept archive carried through it), the daemon's `place.rs` (the log), `tests/useful_hours.rs` (SpendBy by hours; the worked examples recomputed), and the ignored `tests/live_store.rs` (each stored target before and after on a copy of a live store).

## 0.4.0 — Energy on its Ethos; pace in useful hours; Memory format version 3

All five packages move to 0.4.0, on signal-energy-nexus 0.6.0 (`8c861ec`) and meta-signal-energy-nexus 0.6.0 (`24958c7`), both generated by ethos-zero 28.0.0 (`970459d`) and checked by their `build.rs`. Every Ethos file of this repository is generated at build and checked the same way: `ethos/memory.ethos` and `ethos/operation.ethos` into `crates/core`, `ethos/programs.ethos` and `ethos/cli.ethos` into `crates/translator`, `ethos/emission.ethos` and `ethos/emission_signal.ethos` into `crates/emission`.

**Deployment.** The daemon, the translator and the three text clients deploy together, in one Home generation: the ordinary and meta contracts' digests and wire move (0.6.0: `Redeemed` answers `Redeem`; `Pace` in useful hours; `Target.SpendBy` carries a percent; `Set` grows the schedule's settings), and the internal emission socket's tags move. `energy.rkyv` is upgraded from format version 2 to 3 on the first open (proven on a copy of ouranos's store); `energy-translator.rkyv` is unchanged. Nothing else holds the contracts: CriomOS-home relocks its `energy-nexus` input.

**Names.** `Query` and `Response` of the ordinary contract are `Input` and `Output`, and `Refused` keeps its name (declared once in 0.6.0); the meta `Query`, `Response` and `ProgramPath` are `Input`, `Output` and `Program_Data`. A field holds the newtype its Ethos names: `Window.used: Used`, `resets: Resets`, `duration: Duration`; `Reset.expires: Expires`; `Reading.allowed: Allowed`, `at: At`; `Threshold.left: Left`; `Pace.expected: Expected`, `used: Used`; `Caller.process_id: ProcessId`, `user_id: UserId`. Each archives and reads as its content, so `energy.rkyv` and every frame are as before: the contracts prove it type by type (`tests/hand_and_generated.rs` in each), and `memory_admission` still reads the e5722529 archive.

**Operation generated.** `ethos/operation.ethos` follows the running code (`Levelled.LevelChange`, `Failed.Refused` imported from the contract) and generates `crates/core/src/generated/operation.rs`, checked by the core's `build.rs`; the daemon's hand `Operation` and `OperationOutcome` are gone. `LevelChange.old` is the newtype `Old`. The public socket is answered through the contract's generated `Answerable` dispatch. The stale `ethos/library.ethos` is removed: the Library is signal-energy-nexus's.

**Memory generated.** `ethos/memory.ethos` declares the stored root `Memory.{ Vector<Latest> History Configuration }` and generates `crates/core/src/generated/memory.rs`; the hand `Memory`, `Latest` and `Configuration` are gone. `Configuration`'s defaults are `impl Default`, its rules `impl Validating`, on the generated type. Fields follow the Ethos: `latest_vector`, `history: History`, `threshold_vector`, `reminder_vector`, `redeem_expiring: RedeemExpiring`, `redeem_used_at_least: RedeemUsedAtLeast`, `targets: Targets`, `window_targets: WindowTargets`. The bytes are the hand layout's (`tests/memory_hand_and_generated.rs`); `energy.rkyv` stays format version 2. The envelope and the frozen `unversioned` and `version1` layouts stay hand-written. `Answer`, which nothing used, is gone from the Ethos.

**The translator's Memory and the CLI configuration generated.** `ethos/programs.ethos`, the translator's own Memory root, generates `Programs.{ CodexProgram FlowProgram ClaudeCredentials }` (each an `Option<String>` newtype; `impl Default` by hand), and `ethos/cli.ethos`, a Library, generates `CliConfiguration.{ PlaceName }` and `ConfigurationRefusal` (its `Unreadable` and `Invalid` carry one named `RefusedFile.{ ConfigurationPath Reason }`), both into `crates/translator/src/generated/`, checked by the translator's `build.rs`. `energy-translator.rkyv` stays format version 1, byte for byte, and the configuration datom and every refusal print as before (`crates/translator/tests/hand_and_generated.rs`).

**The reminder is Flow's typed Send.** The translator builds `signal_flow::Input::Send(SendRequest { address, Soft(Notice(…)) })` and passes its datom, printed on one line, to the configured Flow client; the text is the one the `format!` wrote, `Send.{ { Mind energyNexus Sol } Soft.Notice.«Energy Codex is Low.» }`.

**The emission contract generated (internal wire change).** `ethos/emission.ethos` is an Emission root: the four calls `CodexRateLimits`, `CodexConsumeReset`, `ClaudeUsage`, `Send`, each with its own outcome (`CodexRateLimitsObserved.Observation`, `CodexResetConsumed.Consumption`, `ClaudeUsageObserved.Observation`, `ReminderSent.Delivery`), each outcome carrying its own `Down`, and the generated `Emitted`/`Emittable` binding each call to its outcome. `ethos/emission_signal.ethos` is the Signal over `energy-emission.sock`: `Emit.Emission` answered `Emitted.Outcome`, and `TurnEnds`, a subscription answered `TurnEndsObserved`, then `TurnEnded` per turn end, or `Down`. `TurnEnd.at` is the library's `At`. A call that carries nothing is declared `CodexRateLimits.{}`, an empty record, because ethos-zero 28 binds `Emittable` only to an emission that carries a type. The tags on this socket moved: the daemon and the translator ship in this one package and must run the same release.

**Pace in useful hours, the schedule and its zone; Memory format version 3** (energy-nexus `schedule-pace`, 8e91223, carried onto the generated types with Fable's rulings). Repins signal-energy-nexus `8c861ec` and meta-signal-energy-nexus `24958c7` (0.6.0, unreleased). `crates/core/src/usefulness.rs` weighs time in percent-seconds: an override over every span, then the most specific span, then the baseline, in the owner's zone, `Configure.TimeZone` or the system's (jiff with its zone database bundled). `Pacing::pace` takes the zone (`OwnerZone::owner_zone`) and answers each window's expected (in useful hours), hours left, useful hours left and percent left per useful hour; a `SpendBy.{ instant percent }` target expects that percent by its instant. `Configuring::configure` takes the instant it is applied at: a change of the schedule removes every override whose Until has passed. `energy.rkyv` moves to format version 3 (`ethos/memory.ethos`: `Schedule.Vector<Span> Vector<Override> Baseline Option<TimeZone>`); versions 2 and 1 and the archive before the envelope upgrade to it on open, through the frozen `version2` layout and the frozen `earlier` targets, an earlier `SpendBy` becoming the whole window by its instant. The schedule's rules and every target's percent are checked on every read and before every write. `energy-pace` prints hours left, useful hours and the share per useful hour.

**A failed reading is kept, and answered with the reading held** (the fault of 2026-11-14, `Read.Claude` answered `ProviderDown` for five minutes). `Observation.Down` carries a `Failure.{ Cause Status RetryAfter }`, declared in `ethos/emission.ethos` and generated (`Cause` is `Unconfigured`, `CredentialsUnreadable`, `Unreached`, `Refused` or `AnswerUnreadable`; `Status` the answer's HTTP status; `RetryAfter` its `retry-after` in whole seconds, from a seconds value or an HTTP date). The translator reads Claude with `http_status_as_error` off, so a non-2xx answer keeps its status and header, and logs each failed reading of either provider on one journal line: `energy-translator: Claude reading failed: { Refused Some.429 Some.30 }`. The daemon, when a fresh reading fails, answers `Read` with the reading it holds and the pace on it, whose own `At` is its age, and logs the age; `ProviderDown` stays only when it holds no reading for that provider. A failed reading that carried a `retry-after` withholds that provider until it has passed: the daemon does not call the translator for it, and answers from memory; a reading taken ends the wait. A failure without a `retry-after` withholds nothing. The schedule takes only a reading newer than the one it knows, so the held reading an answer carries sets no alarm and starts no read. The contracts are unchanged. The emission socket's tags moved again (the translator and the daemon ship together), and the translator asks `energy-nexus-emission` for its `datom` feature.

## 0.3.3 — signal-flow 63: Input and Output

All five packages move to 0.3.3. No Energy contract or memory change. Branch-only preparation: it is the Energy side of Flow on signal-flow 63.0.0 and is deployed with it, in the same Home generation.

**Pins.** signal-flow 61.0.0 (`4871bb8`) moves to 63.0.0 (`4982eeb`), generated by ethos-zero 27.0.0 (`8c95310`); it takes 62.0.0's renames, none of which the translator uses. 63's digest differs from 61's, so a translator on 61 is refused at its greeting by a Flow on 63, and one on 63 by a Flow on 61. signal-energy-nexus and meta-signal-energy-nexus stay at 0.5.0 (`7ca10eb`, `3264d6f`) and keep their own signal-flow 61 (`4871bb8`), so the lock holds both signal-flow versions. Energy's contracts take only `Address`, `Aspect`, `Topic` and `Model` from it, which signal-flow re-exports from flow-ethos (`062ef9e1`) in both versions: they are one type, and Energy's wire is unchanged. The translator now asks signal-flow for its `datom` feature itself, which it had through signal-energy-nexus's.

**Flow's types.** signal-flow's `Query` and `Response` are `Input` and `Output`. The translator greets with `signal_flow::Input::greeting()`, checks `Greeted` against `signal_flow::Input::contract_digest()`, writes `Input::Observe(TurnEnds)`, and reads `Output::TurnEndsObserved` and `Output::TurnEnded`. Their names and payloads are unchanged; their rkyv discriminants moved with 63's reordering, which the repin carries. None of the four new outputs answers `Observe.TurnEnds`.

**Tests.** The fake Flows of the translator and the daemon speak 63: they greet and answer with its `Output`.

## 0.3.2 — signal-flow 61 and the Signal greeting

All five packages move to 0.3.2. No Energy contract or memory change. Branch-only preparation: it is the Energy side of the Flow 0.54.7 rollout and is deployed with it, in the same Home generation.

**Pins.** signal-flow 57.0.0 (`3d0a4cd`) moves to 61.0.0 (`4871bb8`), the contract Flow 0.54.7 is built with. signal moves from 10.3.0 to 11.0.0 (`6d4eb74`): signal-flow 61 depends on it and re-exports the greeting types from it (`Contracted`, `ContractDigest`, `Handshake`, `HandshakeReceipt`, `HandshakeRejection`), and `signal` declares `links = "signal"`, so no second signal can sit beside it. signal-energy-nexus and meta-signal-energy-nexus, which carry signal-flow in their own contracts, move with it to 0.5.0 (`7ca10eb`, `3264d6f`; wire unchanged, Rust types of the recipient change), and the translator's datom-codec and protos move to 09a0526 and c93b598, the pair signal-flow 61 builds with. Energy builds with rust-build and carries no Cargo.nix or build-base pin; Cargo.lock follows.

**Flow's types.** Under signal-flow 61 an `Address` holds a `Topic` newtype, a turn end holds a `FlowId` and an `ObservedAt`, and a `Send` holds `address` and `sendable_message`. The translator reads `observed_at.0` and prints `topic.0` in the reminder's `Send`; the text of the reminder is unchanged.

**The translator greets Flow.** Flow 0.54.7 greets on its ordinary socket as it has on its meta socket since 0.54.6: the first frame of a connection is a `Handshake`, and a Query before the greeting is answered `GreetingRefused.ContractMismatch(<digest>)` and the connection is closed. The translator's subscription now writes `signal_flow::Query::greeting()`, reads one `HandshakeReceipt`, and writes `Observe.TurnEnds` only after `Greeted` naming `signal_flow::Query::contract_digest()`. Each read of the receipt waits at most the configured greeting wait (below); the wait is per read and not a deadline for the whole handshake.

**The greeting wait is configured.** `energy-translator NAME RUNTIME STATE [GREETING_WAIT_SECONDS]`: the optional fourth start argument is whole seconds, and thirty seconds where none is given (`GreetingWait::default()`); zero or anything that is not whole seconds keeps the translator from starting, naming the greeting wait. It is the connection's read timeout (`SO_RCVTIMEO`) on the reads of Flow's receipt, so it bounds each read, not the greeting as a whole: a Flow that sends no byte for the wait fails the subscription, and a Flow that sends the receipt a byte at a time, each sooner than the wait, is waited on for as long as it goes on. The handshake has no absolute deadline. A start argument is the translator's existing process-level configuration (its place paths are passed so); a setting changed at run time through `energy-nexus-meta` would need a new `Set` variant in meta-signal-energy-nexus, a wire change to that contract, and is not made here. `Translator::open` takes the `GreetingWait`, and `Translator` holds it.

**A refused greeting is a typed failure.** `subscribe` returns `SubscriptionFailure`: `Transport`, `GreetingRefused(HandshakeRejection)` (Flow's own digest is in the rejection), `GreetedAnotherContract(ContractDigest)`, `ReceiptUnreadable` and `GreetingUnanswered(GreetingWait)` (a read of the receipt waited the configured wait and got no byte). A failed subscription is handled as any refused attempt is: the relay logs it and waits for the next `IN_MOVED_TO` of `flow.sock`, so Energy runs on from memory without Flow's turn ends. A translator built on signal-flow 57 against Flow 0.54.7 is such a refused peer, which is why this change deploys with Flow 0.54.7.

**Tests.** The fake Flows of the translator and the daemon answer the greeting before reading the subscription. New: a refused greeting and a `Greeted` naming another contract are typed failures with no query sent, a Flow that never answers the greeting is the typed `GreetingUnanswered` with no query sent, the configured wait is the one honoured (a 200 ms wait times out on an answer 1.5 s late that a 20 s wait takes), the wait parses as whole seconds with thirty as its default, the translator takes the fourth start argument and refuses a bad one before any socket is placed, and a relay refused at the greeting waits for the socket's next placing and then subscribes.

## 0.3.1 — Energy outlives Flow; window resets on the wall clock

All five packages move to 0.3.1. No contract or memory change.

**Flow goes, Energy stays.** The translator holds the daemon's `Emit.TurnEnds` across Flow going and coming back. When Flow's subscription closes it waits on an inotify watch of the place's runtime directory, armed before it first looked for Flow, and subscribes again on `flow.sock` being moved to its name (`IN_MOVED_TO`), which Flow 0.53.3 does only once the socket listens. An attempt refused after an event waits for the next one; there is no retry on a timer. The new opening, the last turn end on each provider, reads each provider whose reading is older than it, as at start. While Flow is absent the daemon answers from memory and reads nothing for it. `Down` now means the watch on the place is lost.

**A socket appears at its name only listening.** The daemon and the translator place each socket as Flow 0.53.3 does: bound under `<runtime>/.<name>.<pid>`, its mode set to `0600`, made to listen, then renamed to its name. A stale socket at the name is replaced by the rename, with no moment at which the name is absent; a socket that accepts a connection is refused, and the process does not start (before, it was removed and taken over).

**Units.** The translator's unit wants the Flow unit and is ordered after it (`Wants=`, `After=`); it is no longer part of it and no longer wanted by it, so stopping or restarting Flow leaves Energy running. The daemon stays ordered after the translator and bound to it.

**The CLIs take the datom alone.** `energy-nexus '<datom>'`, `energy-nexus-meta '<datom>'` and `energy-pace [Claude|Codex]` type no place: it is read from `$XDG_CONFIG_HOME/nexus/energy-nexus.datom` (`~/.config/nexus/energy-nexus.datom` when unset or empty), `CliConfiguration.{ PlaceName }`, e.g. `{ main }` (vision:nexus-v1). A second argument is refused; a configuration missing, unreadable or naming no place is a typed refusal naming the file, exit 2. The daemon's note on an uncarried reminder names `energy-nexus-meta 'Configure.Reminder.{ … }'` without a place.

**Window resets survive a suspend.** Each provider's reset alarm is a timerfd on `CLOCK_REALTIME`, set with `TFD_TIMER_ABSTIME` at the reading's next reset: it fires at that wall-clock instant, and at once on resume when the instant passed during a suspend. The monotonic timer it replaces ran late by the length of the suspend.

## 0.3.0 — reads on events; no polling interval

All five packages move to 0.3.0. Branch-only preparation, like 0.2.0.

**Pins.** signal-energy-nexus 0.4.0, meta-signal-energy-nexus 0.4.0 and signal-flow 57.0.0 at `3d0a4cd`, which carries `Observe.TurnEnds` (and `Observe.Metaflows`, which Energy does not ask); tokio 1 in the daemon, for its schedule.

**Events, not an interval.** The five-minute reading loop and its `Polling` setting are gone. A provider is read when a turn ends on it (Flow's turn ends, subscribed through the translator; a burst on one provider is one read and at most one follow-up), when its window resets (one timer, set from the latest reading's next reset), and when `Read` is asked while the latest reading is older than the last turn end on it. `Read` otherwise answers from memory. `Configure.Polling.5` no longer reads.

**The first reading.** The daemon used to read at start before the translator listened, and that reading was lost. The daemon's unit now follows the translator's, and the first reading is made on the opening of Flow's turn ends, which arrives through the translator: there is no read before the translator serves, and no retry.

**Units.** The daemon's unit is ordered after the translator's and bound to it, wanted by it; the translator's is ordered after the Flow Nexus's unit at the place, part of it and wanted by it. A Flow restart restarts the translator and then the daemon, which subscribes again; stopping Flow stops Energy.

**Memory: format version 2.** `energy.rkyv` is written at format version 2, which has no polling interval. A file of format version 1 (0.2.0) is upgraded on open with every reading, level, setting and reminder carried and its interval dropped; the archive written before the envelope (the proof of concept) is upgraded as in 0.2.0 and its interval dropped too. The translator's file stays at version 1.

## 0.2.0 — Protos 0.33.0 and a model-addressed Flow recipient

All five packages move to 0.2.0. Branch-only preparation: the Flow dependency, signal-flow 57.0.0 (`065730f`, the contract Flow 0.53.3 is built with), is a branch revision and not yet a main.

**Pins.** signal-energy-nexus 0.3.0 (`e24e9b0`), meta-signal-energy-nexus 0.3.0 (`bb5fd0d`), signal 10.3.0 (`7afb`), signal-flow 57.0.0 (`065730f`), datom-codec 0.33.0 (`eabe`) and protos 0.33.0 (`3c7a`); the generator is ethos-zero 19.2.0 (`5a5d`). `ReaderBudget` is built with `try_from`.

**Reminder recipient.** Flow addresses a flow by model, so the recipient of an Energy reminder is `{ Mind energyNexus Sol }` where it was `{ Mind energyNexus Secondary }`: the translator prints the recipient's model into the `Send` it hands to the Flow command, and the recipient configured through the meta socket carries a model.

**Text form of minutes.** protos 0.33.0 prints a one-field newtype as its inner value: `Configure.Polling.5` where the previous form was `Configure.Polling.{ 5 }`. The same holds for a path: `Configure.Program.{ Flow /home/li/.local/bin/flow }` where it was `Configure.Program.{ Flow { /home/li/.local/bin/flow } }`. The new reader accepts the bare form and refuses the braced one; update scripts that call the meta command with the old text.

**Known and inherited.** signal-flow 57.0.0 and its flow-ethos list ethos-zero 17.0.0 (`07714b0`) as a build dependency, which carries protos 0.32.2 and datom-codec 0.32.2 into the lock beside the 0.33.0 pair until signal-flow repins its generator.

**Memory files: an envelope, and the earlier archive upgraded on open.** `energy.rkyv` (the daemon's Memory) and `energy-translator.rkyv` (the translator's programs) each begin with a 20-byte envelope: eight bytes naming the file (`ENXMEMRY`, `ENXTRNSL`), a little-endian format version (1) and the archive's length, then the rkyv archive. A file without the envelope was written before it, by 0.1.0 (the proof of concept, e5722529); it is read in that layout and upgraded on open: written in the envelope before the process serves, the old file left as it was when that write fails. Every reading, level and setting is carried. A reminder is not: its recipient names a Flow layer, Flow now addresses a model, and which model serves a layer is Flow's configuration. The daemon names each reminder it did not carry on standard error, as `Codex Low { Mind energyNexus Secondary }`; configure it again with a model, `Configure.Reminder.{ Codex Low { Mind energyNexus Sol } }`. The translator's programs are carried whole. Only a missing file makes a memory new; an empty or cut-off file, an unsupported version, a length that disagrees with the file, an invalid archive, a configuration that breaks the rules `Configure` enforces, foreign bytes and an entry that cannot be read are each refused with a typed reason, the process does not start, and the file is left as it is. A link is read through.

**Persistence is committed before it is used.** A level change, a `Configure` and a translator setting are made on a copy, saved, and only then made the memory in use and acknowledged. A failed save leaves the memory in use and the file as they were and is answered: the read is refused with `memory not persisted` and the cause, no level change is pushed and no reminder sent; the `Configure` is refused the same way. The next attempt is answered on its own. The write goes to `<file>.new`, is synced and renamed over the file; the Nexus is its memory's one writer.

**energy-nexus-poc is gone.** A deployment runs `energy-nexus-daemon` and `energy-translator` as their own units.
