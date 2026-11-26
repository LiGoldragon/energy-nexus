# Private Energy v1 Read slice

This is one private ordinary Signal, authored in `contract/ethos/ordinary.ethos`.
Its generated input is `Read.Provider`; its two-field reply is
`Read.{ Reading Vector<Pace> }`, in that order. It imports Provider, Reading
and Pace from the frozen closed-word Signal producer. It is not wire-compatible
with the legacy three-field Read reply; no turn-end subscription was opened
or assumed. The legacy Energy workspace, configuration and store are untouched.

The generated Answerable dispatch reaches the actor's Read body. The actor
has no text codec or Worded dependency of its own. The contract digest comes
from Signal's Contracted greeting. Internally, the actor and driver use the
existing `energy-nexus-wire` length framing and Signal's validated archives
of generated Request and Reply over two inherited process pipes. The actor
and the translator have no listener, socket forwarder or provider launcher.
The driver retains the exact child and reaps it before printing final Datom.

The actor is the sole writer of one explicit private state directory. It
exclusively locks it, admits validated archives, and writes the typed route
and one Pending attempt durably before exposing the generated CodexRateLimits
emission. It accepts a matching typed outcome on that same outstanding pipe.
It checks operation, native RPC ID, route and typed Reading consistency before
committing. A success reply follows the durable observation commit, not merely
a provider answer. Eligible windows use default Even pacing, baseline 100,
and no overrides. Session is a ceiling: it remains in Reading and takes no
Pace. A Session-only Reading is valid with an empty Pace vector. A response
without a window, or without known ordinary usage permission, is refused.
Reset IDs remain closed in the actor; the stateless text boundary constructs
them with Worded only for the native codexRateLimits reset type.

The native decoder follows Codex 0.171.0
`ccf9be8cc458bd6b8336fe84d68d8893f2691a5e`. In
`account_processor.rs:1238–1255`, a null limit ID is keyed as Codex but
the legacy view can still contain a different first bucket. We prefer the
unambiguous keyed Codex entry and refuse any key/ID disagreement. Without
a keyed view, the single-bucket view must explicitly identify as Codex.
Credit discriminators and integral usage percentages follow
`protocol/v2/account.rs:393–427,848–861`. Missing, contradictory or
unrecognized credit types and percentages outside 0–100 (including
fractional wire values) refuse the observation rather than committing it.

Reopen reads the same private Memory. A committed result returns the same
typed reading and pace with no second emission. A pending or unanswered
attempt is not permission to retry, even after a process dies. This is a
single-read proof policy, not a refresh policy for a full Energy nexus.

## Inherited-pipe interface and release boundary

The build produces three binaries: `energy-v1-read-actor`, `energy-v1-read`
and `energy-v1-read-native`. Their paths must be absolute and their bytes
verified independently before use. The artifact digest is distinct from the
ordinary Signal greeting digest.

1. Install the typed route once in a fresh mode-0700 state directory:
   `energy-v1-read /exact/actor /absolute/private/state install FieldOuranosPlain`.
   The route has no user-supplied endpoint, method, parameters or live flag.
2. On the existing host-key-verified, no-PTY/no-forwarding li SSH channel,
   Field may launch the exact driver and actor with
   `energy-v1-read /exact/actor /absolute/private/state read Read.Codex`.
   The first stdout line is the generated Emission Datom from that live child
   exchange. The following stdout line, if any, is the generated Output
   Datom. Do not treat the emission itself as authorization.
3. On Field's side, `energy-v1-read-native emission "$emission"` validates
   and decodes the generated emission. Field must check the fixed
   FieldOuranosPlain route, exact child/run/artifact and causal IDs. The
   operation is positive; the native RPC ID is
   `operation % ((1<<53)-2) + 2`, leaving 1 for an identified initialize.
4. Only Field's separate, run-bound lead grant and durable one-use claim
   permit submission on its owned native connection. That authority is
   outside these binaries. If it is later granted, Field supplies only
   the exact matching native reply bytes from its own connection to the
   same frozen local converter:
   `energy-v1-read-native observe "$emission" "$received_epoch_seconds"`.
   Native JSON stays on Field's side and is never emitted by the converter.
   Only the generated Outcome Datom goes back on the original driver's
   stdin, one line followed by EOF; the driver writes generated Request.Return
   to the original child. A malformed or duplicate line does not advance it.
   No reply after possible effect is Unanswered, not a retry authorization.
5. Independently decode the printed reply with
   `energy-v1-read-native output` (stdin). The private readback uses
   `energy-v1-read /exact/actor /absolute/private/state inspect`.
   The pure converter does not open the store or grant access to a provider.

The offline gate, `proof/offline.py`, uses anonymous pipes only, and its
synthetic input is not a provider sample, preflight or live receipt. It checks
the actual binaries and same Field route with an isolated non-provider peer,
including no-grant/disconnect, wrong RPC, malformed result, duplicate and
cross-attempt returns, writer contention, and commit-before-output. It reopens
both a keyed Session-and-Week reading (one Week pace, despite the legacy view)
and a single-bucket Session-only reading (empty pace) in distinct actors
without another emission. The rejection controls also exercise bucket identity,
credit discriminators, native integer usage and strict null handling. Live
release and the native effect are separate and neither is exercised here.
