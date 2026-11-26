"""Use only child stdin/stdout and synthetic documents; never a provider or a listener."""
import hashlib
import json
import os
import pwd
import re
import selectors
import subprocess
import sys
from pathlib import Path

assert os.uname().nodename.split(".")[0] == "prometheus" and os.getuid() != 0
assert pwd.getpwuid(os.getuid()).pw_name == "li"
os.umask(0o077)
actor, cli, decoder, proof = [Path(a).resolve(strict=True) for a in sys.argv[1:]]
assert proof.is_dir() and not list(proof.iterdir())
ROUTE = "FieldOuranosPlain"
AT = 1_800_000_000
INPUT = "Read.Codex"
calls = proof / "commands.jsonl"
fixture_calls = 0


def run(args, source="", check=True):
    command = list(map(str, args))
    with calls.open("a") as log:
        log.write(json.dumps(command) + "\n")
    proc = subprocess.run(command, input=source, text=True, capture_output=True, timeout=10)
    if check:
        assert proc.returncode == 0, (command, proc.stderr, proc.stdout)
    return proc


def invoke(state, verb, *args, check=True):
    return run([cli, actor, state, verb, *args], check=check)


def install(name, route=ROUTE):
    state = proof / name
    state.mkdir(mode=0o700)
    assert invoke(state, "install", route).stdout.strip() == "Installed"
    return state


def snapshot(state):
    path = state / "codex-read.v1.rkyv"
    stat = path.stat()
    return [stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns,
            hashlib.sha256(path.read_bytes()).hexdigest()]


def decoded(output):
    return json.loads(run([decoder, "output"], output).stdout)


def admit_pending(state, label):
    args = list(map(str, [cli, actor, state, "read", INPUT]))
    with calls.open("a") as log:
        log.write(json.dumps(args) + "\n")
    proc = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, text=True)
    try:
        with selectors.DefaultSelector() as ready:
            ready.register(proc.stdout, selectors.EVENT_READ)
            assert ready.select(timeout=10), label
            line = proc.stdout.readline().strip()
            assert line.startswith("CodexRateLimits."), (label, line)
            assert not ready.select(timeout=0.1), (label, "reply before return")
        assert proc.poll() is None, label
        desc = json.loads(run([decoder, "emission", line]).stdout)
        assert desc["route"] in {ROUTE, "OfflineFixture"}
        assert 2 <= desc["rpc"] < 2**53
        assert desc["rpc"] == desc["operation"] % (2**53 - 2) + 2
        (proof / f"{label}.emission.datom").write_text(line + "\n")
        (proof / f"{label}.pending.json").write_text(
            json.dumps({"emission": desc, "store_before_return": snapshot(state),
                        "cli_pid": proc.pid, "final_reply_waiting": True}) + "\n")
        # A concurrently started process cannot own the same actor state.
        blocked = invoke(state, "inspect", check=False)
        assert blocked.returncode != 0 and not blocked.stdout, blocked
        return proc, line, desc
    except BaseException:
        proc.kill()
        proc.communicate()
        raise


def finish(proc, returned, label):
    try:
        result, trace = proc.communicate(input=returned, timeout=10)
    except BaseException:
        proc.kill()
        proc.communicate()
        raise
    assert proc.returncode == 0, (label, trace, result)
    assert len(result.strip().splitlines()) == 1, (label, result)
    (proof / f"{label}.output.datom").write_text(result)
    (proof / f"{label}.actor.trace").write_text(trace)
    return result, trace


def observe(emission, native):
    global fixture_calls
    fixture_calls += 1
    source = native if isinstance(native, str) else json.dumps(native)
    return run([decoder, "observe", emission, AT], source + "\n").stdout


def sample(rpc):
    # Synthetic native JSON conforming to the pinned 0.171.0 DTO.
    return {"jsonrpc": "2.0", "id": rpc, "result": {
        "ordinaryUsageAllowed": False,
        "rateLimits": {
            "limitId": "codex",
            "primary": {"usedPercent": 99, "windowDurationMins": 300, "resetsAt": AT + 3600},
            "secondary": {"usedPercent": 44, "windowDurationMins": 10080, "resetsAt": AT + 7200},
        },
        "rateLimitsByLimitId": None,
        "rateLimitResetCredits": {"availableCount": 1, "credits": [
            {"id": "fixture-credit-a", "resetType": "codexRateLimits", "status": "available",
             "grantedAt": AT - 60, "expiresAt": AT + 8640, "title": None, "description": None}
        ]},
        "accountId": "synthetic-account-must-not-cross",
    }}


def keyed_snapshot(body, key, limit_id):
    return {key: {**body["rateLimits"], "limitId": limit_id}}


def replace_once(text, known, replacement):
    assert text.count(known) == 1, known
    return text.replace(known, replacement, 1)


def unchanged_retry(state, expected):
    before = snapshot(state)
    second = invoke(state, "read", INPUT)
    assert len(second.stdout.strip().splitlines()) == 1
    assert decoded(second.stdout) == {"refused": expected}, second.stdout
    assert before == snapshot(state)
    return second


unconfigured = proof / "unconfigured"
unconfigured.mkdir(mode=0o700)
assert decoded(invoke(unconfigured, "read", INPUT).stdout) == {"refused": "NotConfigured"}
assert not (unconfigured / "codex-read.v1.rkyv").exists()
assert invoke(unconfigured, "read", "not a Datom", check=False).returncode != 0
assert not (unconfigured / "codex-read.v1.rkyv").exists()

hold = install("no-release")
before = snapshot(hold)
assert decoded(invoke(hold, "read", "Read.Claude").stdout) == {"refused": "NotCodex"}
assert before == snapshot(hold)
child, line, desc = admit_pending(hold, "no-release")
assert desc["route"] == ROUTE
out, _ = finish(child, "", "no-release")
assert decoded(out) == {"refused": "Unanswered"}
assert "Pending." in invoke(hold, "inspect").stdout
unchanged_retry(hold, "Unanswered")

for label, expected in [("wrong-rpc", "Unanswered"), ("malformed", "Malformed"),
                        ("duplicate", "Unanswered")]:
    state = install(label)
    child, emission, desc = admit_pending(state, label)
    doc = sample(desc["rpc"])
    if label == "wrong-rpc":
        doc["id"] -= 1
    elif label == "malformed":
        doc["result"]["ordinaryUsageAllowed"] = None
    returned = observe(emission, doc)
    if label == "duplicate":
        returned += returned
    output, trace = finish(child, returned, label)
    assert decoded(output) == {"refused": expected}, output
    assert "actor-commit" not in trace
    if label == "duplicate":
        assert "exactly one generated outcome required" in trace
    assert "Committed." not in invoke(state, "inspect").stdout
    unchanged_retry(state, expected)

# All refused native inputs cross the actual admitted exchange. They
# produce Failed, never Committed, and a second read does not emit again.
rejections = [
    ("wrong-single-bucket", lambda b: b["rateLimits"].update(limitId="other")),
    ("missing-rate-limits", lambda b: b.pop("rateLimits")),
    ("missing-single-bucket-id", lambda b: b["rateLimits"].pop("limitId")),
    ("null-single-bucket-id", lambda b: b["rateLimits"].update(limitId=None)),
    ("missing-codex-key", lambda b: b.update(rateLimitsByLimitId=keyed_snapshot(b, "other", "other"))),
    ("contradictory-codex-key", lambda b: b.update(rateLimitsByLimitId=keyed_snapshot(b, "codex", "other"))),
    ("contradictory-other-key", lambda b: b.update(rateLimitsByLimitId={
        **keyed_snapshot(b, "codex", "codex"), **keyed_snapshot(b, "other", "codex")
    })),
    ("invalid-keyed-no-fallback", lambda b: b.update(rateLimitsByLimitId={"codex": {
        **b["rateLimits"], "primary": {**b["rateLimits"]["primary"], "usedPercent": 98.6}
    }})),
    ("missing-reset-type", lambda b: b["rateLimitResetCredits"]["credits"][0].pop("resetType")),
    ("null-reset-type", lambda b: b["rateLimitResetCredits"]["credits"][0].update(resetType=None)),
    ("unknown-reset-type", lambda b: b["rateLimitResetCredits"]["credits"][0].update(resetType="futureLimit")),
    ("fractional-percent", lambda b: b["rateLimits"]["primary"].update(usedPercent=98.6)),
    ("floating-percent-token", lambda b: b["rateLimits"]["primary"].update(usedPercent=99.0)),
    ("negative-percent", lambda b: b["rateLimits"]["primary"].update(usedPercent=-1)),
    ("above-100-percent", lambda b: b["rateLimits"]["primary"].update(usedPercent=101)),
    ("out-of-i32-percent", lambda b: b["rateLimits"]["primary"].update(usedPercent=2**31)),
    ("null-credit-details", lambda b: b["rateLimitResetCredits"].update(credits=None)),
    ("null-credit-expiry", lambda b: b["rateLimitResetCredits"]["credits"][0].update(expiresAt=None)),
    ("null-duration", lambda b: b["rateLimits"]["primary"].update(windowDurationMins=None)),
    ("conflicting-reset-type", lambda b: None),
    ("conflicting-limit-id", lambda b: None),
    ("duplicate-codex-key", lambda b: b.update(rateLimitsByLimitId=keyed_snapshot(b, "codex", None))),
]
for label, change in rejections:
    state = install(label)
    child, emission, desc = admit_pending(state, label)
    doc = sample(desc["rpc"])
    change(doc["result"])
    source = json.dumps(doc)
    if label == "conflicting-reset-type":
        known = '"resetType": "codexRateLimits"'
        source = replace_once(source, known, '"resetType": "futureLimit", ' + known)
    if label == "conflicting-limit-id":
        known = '"limitId": "codex"'
        source = replace_once(source, known, '"limitId": "other", ' + known)
    if label == "duplicate-codex-key":
        known = '"codex": {'
        source = replace_once(source, known, '"codex": {"limitId": null}, ' + known)
    returned = observe(emission, source)
    (proof / f"{label}.return.datom").write_text(returned)
    output, trace = finish(child, returned, label)
    assert decoded(output) == {"refused": "Malformed"}, output
    assert "actor-commit" not in trace
    store = invoke(state, "inspect").stdout
    assert "Failed." in store and "Committed." not in store
    (proof / f"{label}.store.datom").write_text(store)
    unchanged_retry(state, "Malformed")

# A valid typed return with a forged fractional report is also refused by
# the actor itself; an integral Reading is no longer compared by rounding.
state = install("fractional-typed-report")
child, emission, desc = admit_pending(state, "fractional-typed-report")
returned = observe(emission, sample(desc["rpc"]))
returned = replace_once(returned, "{ Session 99.0 ", "{ Session 98.6 ")
out, trace = finish(child, returned, "fractional-typed-report")
assert decoded(out) == {"refused": "Mismatched"}
assert "actor-commit" not in trace
unchanged_retry(state, "Unanswered")

# A correctly decoded, successful return from another operation is not this
# actor's response. Use two distinct private stores and never rerun either.
first = install("mismatch-source", "OfflineFixture")
first_child, first_emission, first_desc = admit_pending(first, "mismatch-source")
other_outcome = observe(first_emission, sample(first_desc["rpc"]))
first_output, _ = finish(first_child, "", "mismatch-source")
assert decoded(first_output) == {"refused": "Unanswered"}
second = install("mismatched-operation")
second_child, _, second_desc = admit_pending(second, "mismatched-operation")
assert second_desc["operation"] != first_desc["operation"]
out, trace = finish(second_child, other_outcome, "mismatched-operation")
assert decoded(out) == {"refused": "Mismatched"}
assert "actor-commit" not in trace
unchanged_retry(second, "Unanswered")

# Matching numeric IDs still do not authorize an observation of a different route.
state = install("wrong-route")
child, emission, desc = admit_pending(state, "wrong-route")
wrong_route = emission.replace(ROUTE, "OfflineFixture", 1)
other = json.loads(run([decoder, "emission", wrong_route]).stdout)
assert other == {**desc, "route": "OfflineFixture"}
returned = observe(wrong_route, sample(desc["rpc"]))
out, trace = finish(child, returned, "wrong-route")
assert decoded(out) == {"refused": "Mismatched"}
assert "actor-commit" not in trace
unchanged_retry(state, "Unanswered")

def check_matched(label, session_only):
    # This exercises the actual Field route and completion code with an
    # isolated, non-provider peer. It is an offline control, not a live receipt.
    state = install(label)
    child, emission, desc = admit_pending(state, label)
    assert desc["route"] == ROUTE
    native = sample(desc["rpc"])
    body = native["result"]
    if session_only:
        # Documented single-bucket view: no keyed map, explicit Codex ID.
        body["rateLimits"]["primary"]["usedPercent"] = 100
        del body["rateLimits"]["secondary"]
        body["rateLimitResetCredits"] = None
    else:
        # Exact native construction: null ID keys this as Codex, but the
        # legacy view falls back to the first (non-Codex) snapshot because
        # no snapshot explicitly identifies as Codex.
        codex = {**body["rateLimits"], "limitId": None}
        other = {"limitId": "other", "primary": {
            "usedPercent": 12, "windowDurationMins": 300, "resetsAt": AT + 1800
        }}
        body["rateLimits"] = other
        body["rateLimitsByLimitId"] = {"other": other, "codex": codex}
    (proof / f"{label}.synthetic.json").write_text(json.dumps(native) + "\n")
    returned = observe(emission, native)
    assert "synthetic-account-must-not-cross" not in returned
    (proof / f"{label}.observation.datom").write_text(returned)
    out, trace = finish(child, returned, label)
    assert trace.count("actor-commit") == 1
    assert f"operation={desc['operation']} rpc={desc['rpc']} sequence=3" in trace
    assert trace.index("actor-commit") < trace.index("actor-reaped")

    windows = [
        {"name": "Session", "used_percent": 100 if session_only else 99,
         "resets_at_epoch_seconds": AT + 3600, "duration_minutes": 300},
    ]
    pace = []
    if not session_only:
        windows.append({"name": "Week", "used_percent": 44,
                        "resets_at_epoch_seconds": AT + 7200, "duration_minutes": 10080})
        pace.append({
            "name": "Week", "target": "Even", "expected_percent": 99,
            "used_percent": 44, "standing": "Under", "hours_left": 2,
            "useful_hours_left": 2.0, "percent_per_useful_hour": 28.0,
        })
    receipt = decoded(out)
    assert receipt == {
        "provider": "Codex", "allowed": False, "at": AT,
        "windows": windows,
        "credits": [] if session_only else [
            {"status": "Available", "expires_at_epoch_seconds": AT + 8640}
        ],
        "pace": pace,
    }
    (proof / f"{label}.decoded.json").write_text(json.dumps(receipt, indent=2) + "\n")

    committed = snapshot(state)
    opened = invoke(state, "inspect")
    reopened = invoke(state, "read", INPUT)
    assert reopened.stdout == out and decoded(reopened.stdout) == receipt
    assert "actor-commit" not in reopened.stderr
    assert snapshot(state) == committed
    store = opened.stdout
    assert "Committed." in store and ROUTE in store
    assert run([decoder, "store"], store).stdout == store
    assert store == invoke(state, "inspect").stdout
    match = r"actor-open pid=(\d+) dev=(\d+) ino=(\d+)"
    initial_pid, initial_dev, initial_ino = re.search(match, trace).groups()
    reopen_pid, reopen_dev, reopen_ino = re.search(match, reopened.stderr).groups()
    assert initial_pid != reopen_pid and (initial_dev, initial_ino) == (reopen_dev, reopen_ino)
    assert f"actor-reaped pid={initial_pid} status=exit status: 0" in trace
    assert f"actor-reaped pid={reopen_pid} status=exit status: 0" in reopened.stderr
    (proof / f"{label}.restart.store.datom").write_text(store)
    (proof / f"{label}.restart.output.datom").write_text(reopened.stdout)
    (proof / f"{label}.restart.actor.trace").write_text(reopened.stderr)
    (proof / f"{label}.restart.json").write_text(json.dumps({
        "initial_actor": initial_pid, "reopened_actor": reopen_pid,
        "same_store": committed, "readback_equal": True, "second_emission": False,
        "reading_windows": [window["name"] for window in windows],
        "pace_windows": [target["name"] for target in pace],
    }) + "\n")


check_matched("session-week", session_only=False)
check_matched("session-only", session_only=True)
print(f"Offline controls passed; {fixture_calls} synthetic decodes; zero provider calls, no listener.")
