# Energy Nexus v1

Energy Nexus reads Claude and Codex quota usage on events, levels the typed readings, retains history across restarts, pushes level changes, sends configured reminders through Flow, compares each provider with its pace target, and applies the Codex reset rule.

The Nix default package contains all five executables. Build-base builds each
crate separately; `checks.<system>.default` runs the test and dependency gates
and checks the committed `Cargo.nix`. After changing a manifest or `Cargo.lock`,
regenerate `Cargo.nix` and `crate-hashes.json` with the pinned generator:
`nix develop -c crate2nix generate`.

The processes stay separated:

- `energy-nexus-daemon` owns typed Memory, Operation, public Signal, and meta Signal.
- `energy-translator` alone holds provider API words, JSON, credential contents, Datom, process calls, and reminder prose.
- `energy-nexus` and `energy-nexus-meta` are text-only clients.
- `energy-pace` shows both providers' usage per period, target, standing, hours left, useful hours left, and the share per useful hour.

All process-to-process traffic behind the translator is length-prefixed, validated rkyv signal. A place names an instance; its runtime and state paths are passed once when its processes start. The text clients take the datom and nothing else: the place is their configuration's, one datom at `$XDG_CONFIG_HOME/nexus/energy-nexus.datom` (`~/.config/nexus/energy-nexus.datom` when the variable is unset or empty), `CliConfiguration.{ PlaceName }`, and the place name is resolved below the standard XDG runtime and state roots. No place is typed: a second argument is refused. A configuration that is missing, cannot be read or names no place is a typed refusal naming the file (`Missing.<path>`, `Unreadable.{ <path> <reason> }`, `Invalid.{ <path> <reason> }`, exit 2), and nothing is sent.

```sh
energy-nexus-daemon main /run/user/1001/nexus/main ~/.local/state/nexus/main
energy-translator main /run/user/1001/nexus/main ~/.local/state/nexus/main
# optionally a fourth argument, whole seconds: how long each read of Flow's greeting receipt waits (30 when absent)
energy-translator main /run/user/1001/nexus/main ~/.local/state/nexus/main 30
# ~/.config/nexus/energy-nexus.datom
{ main }
energy-nexus 'Read.Codex'
energy-nexus-meta 'Configure.RedeemExpiring.720'
energy-nexus-meta 'Configure.Baseline.20'
energy-nexus-meta 'Configure.Span.{ [ Monday Tuesday Wednesday Thursday Friday Saturday Sunday ] 8 22 100 }'
energy-nexus-meta 'Configure.Override.{ 1794859200 1794866400 0 }'
energy-nexus-meta 'Configure.TimeZone.America/Mexico_City'
energy-nexus-meta 'Configure.Target.{ Codex SpendBy.{ 24 80 } }'
energy-pace
```

Pace counts time in useful hours. Each hour of the week counts at the usefulness its owner gave it, in the owner's local time: the zone set by `Configure.TimeZone` (an IANA name, read from the zone database bundled into the daemon), and the system's zone until one is set. An override set over that stretch of time counts first (the shorter of two overlapping overrides, then the later configured), then the most specific span naming the hour (the one naming fewer days, then fewer hours, then the later configured), then the baseline, 100 until configured. A span names hours From to To on each of its days; one whose To is before its From runs past midnight into the next day. An override names its stretch from Since to Until; one whose Until has passed is removed at the next change of the schedule (a span, an override, the baseline or the zone configured or removed). A target spends the window evenly by its reset, or `SpendBy.{ <hours> <percent> }`, that percent of it that many whole hours before the window resets; the target recurs, falling that many hours before every reset, so it is set once. A target governs both week windows, Week and FableWeek, each paced by it on its own use; the Session takes none (the session is a ceiling on the rate of work) and is paced evenly. `Configure` refuses a target whose hours exceed the Week window's duration as the held reading says (`ConfigureRefused.TargetExceedsWeek`). A Session used to 100 percent stands `Spent` in its pace, a fault in the pace of work, and is told once per session window to whoever a reminder of the provider names. `Read` answers each window's pace: what the target says is used by now counted in useful hours, used, the standing, the hours left to the target's end, those hours counted at their usefulness to a tenth, and the percent left to the target per useful hour to a hundredth (the whole percent left when no useful hour is left):

```datom
Read.{ { Codex True [ { Week 35 1795054860 10080 } ] [] 1794610200 }
       [ { Codex Week Even 25 35 Over 124 83.5 0.78 } ] }
```

A place's two directories are shared with every other Nexus at the place and are declared by the environment (CriomOS-home declares them as user tmpfiles rules); no Energy process makes or removes them, and a process whose place is absent does not start. Each process makes only its own sockets there and removes only those when it is stopped (SIGTERM or SIGINT): the daemon `energy.sock` and `energy-meta.sock`, the translator `energy-translator.sock`, `energy-meta-translator.sock` and `energy-emission.sock`. Every Nexus at a place places a socket at its name only once it listens: it is bound under a temporary name beside it, `.<name>.<pid>`, its mode set to `0600`, made to listen, then renamed to its name. A stale socket a crashed process left at the name is replaced by the rename; one that accepts a connection is refused. A peer waiting for a Nexus waits on its socket's name moved in (inotify `IN_MOVED_TO`) and connects at once. Its only Memory is the daemon’s `energy.rkyv` in State. It holds the program and credentials paths, set with `Configure.CodexProgram.<path>` and `Configure.Credentials.<path>` on the meta socket; the translator receives those paths on each provider emission and keeps no Memory. On startup the daemon fills missing provider paths from a readable legacy `energy-translator.rkyv`, without overwriting any configured path. The journal says which paths were carried, which were kept from Memory (naming any archive value set aside), and which were absent in both. A readable archive is removed after any required save succeeds, including when existing Memory supersedes it. When there was no Memory, the archive seeds a new Memory and is not called superseded. An unreadable legacy archive stays in place and is journaled at every start without preventing it. The Memory file is an envelope (its kind, a format version, the archive's length) around an rkyv archive. A file of an earlier format version is upgraded on open: version 2 (0.3.x) begins an empty schedule at the default baseline and the system's zone, and each of its `SpendBy` targets spends the whole window; version 4 (0.5.0 to 0.6.6) is carried equal but for its reminders, whose recipient is the three-field address and not a Flow faculty, so every reminder of format version 4 or earlier is not carried and is named on the daemon's standard error to be set again on the new wire (`Configure.Reminder.{ <Provider> <Level> { <Role> <Domain> } }`). A file written before the envelope, by the proof of concept, is upgraded on open; every reading and setting is carried, and each reminder, whose recipient named a Flow layer, is named on the daemon's standard error to be set again with a faculty. Only a missing file makes a memory new; a file that cannot be read keeps the process from starting and is left as it is. Every change is saved before it is used, and a failed save is answered as a refusal.

Each process sends `READY=1` to `$NOTIFY_SOCKET`, when it is set, once all its sockets listen, so each runs as a systemd unit of `Type=notify`. The daemon's unit is ordered after the translator's and bound to it. The translator's unit wants the Flow Nexus's unit at the place and is ordered after it, and is not bound to it: Energy keeps running when Flow stops, and takes Flow back when it returns.

Energy reads a provider on three events and never on an interval:

- A turn ends on it. The daemon holds `TurnEnds` (the emission Signal's subscription) open on the translator, which subscribes to the Flow Nexus at the place (`Observe.TurnEnds` on `flow.sock`, signal, after the Signal greeting that signal-flow requires of every ordinary connection: the translator writes signal-flow's `Handshake`, reads the receipt, and sends its query only on `Greeted` naming its own contract's digest; a `ContractMismatch` receipt, a receipt that never comes, or any other answer is a typed subscription failure that closes the connection and waits for the next event below; the receipt's reads each wait the configured greeting wait, the translator's optional fourth start argument in whole seconds, thirty by default: a per-read timeout, not a deadline for the whole handshake) and hands each turn end on as the provider its harness spends. A turn end that arrives while a read of that provider is in flight owes one more read when it ends: a burst is one read and at most one follow-up. The subscription's opening, the last turn end on each provider, reads each provider whose latest reading is older than it; this is the first reading at start. When Flow goes the subscription closes and Energy runs on, answering from memory and reading nothing for Flow's absence. The translator watches the place's runtime directory with inotify, armed before it first looks for Flow, and subscribes again on the event of `flow.sock` being moved to its name (`IN_MOVED_TO`), which Flow does only once the socket listens; an attempt the socket refuses waits for the next event. Nothing is tried on a timer. The new opening reaches the daemon on the same connection and is taken as the first one was.
- Its window resets. Each reading names when its provider's next window resets; the provider's alarm is set for that instant and reads once when it fires, and a newer reading replaces it. The alarm is a timerfd on `CLOCK_REALTIME` set with `TFD_TIMER_ABSTIME` at the reset's Unix time: it fires at that wall-clock moment across a suspend or a clock step, at once on resume when the moment passed during it.
- It is asked. `Read.Provider` answers the latest reading, read first when it is older than the last turn end on the provider or there is none.

When nothing happens, nothing is read.

A reminder, and a Session spent out, is a Notice the translator sends to the Flow Nexus at the place as Signal on `flow.sock`, as the turn-end subscription is: a connection of its own, the same greeting, one `Send.{ <recipient> Notice.«…» }` of signal-flow 0.93.0 (the contract inside the `flow` repository, Flow 0.99.0), the recipient a faculty, `{ Role Domain }`, as `{ Code energyNexus }`, and Flow's one answer, each read waiting the greeting wait. `SendAccepted` is the notice sent; any other answer, a refused greeting or no Flow at the place is the notice down, told on the translator's journal. No Flow program is configured or run: the translator sends directly to Flow's socket.

An explicit `Redeem.Codex` is treated as evidence that work is waiting. It never redeems a later available reset while an earlier one stands. Tests use recorded provider documents and a fake Flow peer; they do not read live providers or consume a real reset.
