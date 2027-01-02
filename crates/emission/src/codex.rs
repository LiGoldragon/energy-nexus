//! Codex, asked through its own program, `codex app-server`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::Duration as Wait;

use serde_json::{json, Value};
use signal_energy_nexus::{
    failed, Cause, Duration, Expires, Failure, Instant, Minutes, Name, Provider, Reading, Reset,
    ResetId, ResetStatus, Resets, Window,
};
use translator_contract::Program;

use crate::document::{needed, optional, reading, said, used};
use crate::tuning::Tuning;
use crate::{CodexConsumeReset, Consumption};

pub fn rate_limits(tuning: &Tuning) -> Result<Reading, Failure> {
    let limits = call(tuning, "account/rateLimits/read", json!({}))?;
    codex_reading(&limits).map_err(|words| failed(Cause::AnswerUnreadable(words)))
}
pub fn consume(tuning: &Tuning, consume: &CodexConsumeReset) -> Result<Consumption, Failure> {
    let answer = call(
        tuning,
        "account/rateLimitResetCredit/consume",
        json!({"creditId":consume.reset_id.0,"idempotencyKey":consume.idempotency.0}),
    )?;
    consumption(&answer).map_err(|words| failed(Cause::AnswerUnreadable(words)))
}
/// One call: the result Codex answers within the tuned time, or the words that
/// came instead.
fn call(tuning: &Tuning, method: &str, params: Value) -> Result<Value, Failure> {
    AppServer::start(&tuning.codex.0)
        .and_then(|server| server.call(method, params, tuning.wait()))
        .map_err(|words| failed(Cause::Unreached(words)))
}
/// A spawned app-server, killed and reaped once it answered.
struct AppServer(Child);
impl AppServer {
    fn start(program: &Program) -> Result<Self, String> {
        Command::new(&program.path.0)
            .args(program.word_vector.iter().map(|word| &word.0))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map(Self)
            .map_err(|error| format!("{}: {error}", program.path.0))
    }
    fn call(mut self, method: &str, params: Value, wait: Wait) -> Result<Value, String> {
        let mut input = self.0.stdin.take().ok_or("app-server stdin")?;
        for request in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"energy-nexus","title":"energy-nexus","version":"1"}}}),
            json!({"jsonrpc":"2.0","method":"initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":method,"params":params}),
        ] {
            writeln!(input, "{request}").map_err(|error| error.to_string())?;
        }
        let output = self.0.stdout.take().ok_or("app-server stdout")?;
        let (answer, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let answers = BufReader::new(output).lines().map_while(Result::ok);
            let mut answers = answers.filter_map(|line| serde_json::from_str::<Value>(&line).ok());
            let second = answers.find(|value| value.get("id").and_then(Value::as_i64) == Some(2));
            let _ = answer.send(second);
        });
        let mut answer = answered
            .recv_timeout(wait)
            .map_err(|_| format!("app-server gave no answer within {wait:?}"))?
            .ok_or("app-server closed without an answer")?;
        match answer.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(format!("app-server answered {answer}")),
        }
    }
}
impl Drop for AppServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn codex_reading(value: &Value) -> Result<Reading, String> {
    let limits = needed(value, "rateLimits", Some)?;
    let mut windows = Vec::new();
    for window in ["primary", "secondary"]
        .iter()
        .filter_map(|key| said(limits, key))
    {
        let duration = needed(window, "windowDurationMins", Value::as_i64)?;
        windows.push(Window {
            name: if duration == 10080 {
                Name::Week
            } else {
                Name::Session
            },
            used: used(window, "usedPercent")?,
            resets: Resets(optional(window, "resetsAt", Value::as_i64)?.map(Instant)),
            duration: Duration(Minutes(duration)),
        });
    }
    let credits = said(value, "rateLimitResetCredits")
        .map(|resets| optional(resets, "credits", Value::as_array))
        .transpose()?
        .flatten();
    let resets = credits.map(|credits| credits.iter().map(codex_reset).collect());
    reading(
        Provider::Codex,
        optional(value, "ordinaryUsageAllowed", Value::as_bool)?,
        windows,
        resets.transpose()?,
    )
}
fn codex_reset(credit: &Value) -> Result<Reset, String> {
    Ok(Reset {
        reset_id: ResetId(needed(credit, "id", Value::as_str)?.to_owned()),
        reset_status: match needed(credit, "status", Value::as_str)? {
            "available" => ResetStatus::Available,
            "redeeming" => ResetStatus::Redeeming,
            "redeemed" => ResetStatus::Redeemed,
            "unknown" => ResetStatus::Unknown,
            other => return Err(format!("status is {other}")),
        },
        expires: Expires(optional(credit, "expiresAt", Value::as_i64)?.map(Instant)),
    })
}
fn consumption(answer: &Value) -> Result<Consumption, String> {
    match needed(answer, "outcome", Value::as_str)? {
        "reset" | "consumed" => Ok(Consumption::Reset),
        "nothingToReset" => Ok(Consumption::NothingToReset),
        "noCredit" => Ok(Consumption::NoCredit),
        "alreadyRedeemed" => Ok(Consumption::AlreadyRedeemed),
        other => Err(format!("outcome is {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use signal_energy_nexus::Allowed;
    use std::io::Read;
    use translator_contract::{Path, Word};
    fn app_server(path: &str) -> Program {
        Program {
            path: Path(path.into()),
            word_vector: vec![Word("app-server".into())],
        }
    }
    #[test]
    fn codex_fixture_maps_windows_and_resets() {
        let value = json!({"ordinaryUsageAllowed":false,"rateLimits":{"primary":{"usedPercent":8,"resetsAt":20,"windowDurationMins":300},"secondary":{"usedPercent":34,"resetsAt":30,"windowDurationMins":10080}},"rateLimitResetCredits":{"credits":[{"id":"rc_1","status":"available","expiresAt":40}]}});
        let reading = codex_reading(&value).unwrap();
        assert_eq!(reading.allowed, Allowed(Some(false)));
        assert_eq!(reading.window_vector.len(), 2);
        let resets = reading.reset_vector_option.unwrap();
        assert_eq!(resets[0].reset_id.0, "rc_1");
        assert_eq!(resets[0].expires, Expires(Some(Instant(40))));
    }
    #[test]
    fn what_codex_does_not_say_is_none() {
        let value = json!({"ordinaryUsageAllowed":null,"rateLimits":{"primary":{"usedPercent":8,"resetsAt":null,"windowDurationMins":300},"secondary":null},"rateLimitResetCredits":{"availableCount":2,"credits":null}});
        let reading = codex_reading(&value).unwrap();
        assert_eq!(reading.allowed, Allowed(None));
        assert_eq!(reading.window_vector.len(), 1);
        assert_eq!(reading.window_vector[0].resets, Resets(None));
        assert_eq!(reading.reset_vector_option, None);
        let credit = json!({"id":"rc_1","status":"unknown","expiresAt":null});
        let reset = codex_reset(&credit).unwrap();
        assert_eq!(reset.reset_status, ResetStatus::Unknown);
        assert_eq!(reset.expires, Expires(None));
    }
    #[test]
    fn an_answer_without_what_a_reading_needs_is_unreadable_and_says_what() {
        for (value, words) in [
            (json!({}), "no rateLimits"),
            (json!({"rateLimits":{"primary":null}}), "no window"),
            (
                json!({"rateLimits":{"primary":{"resetsAt":20,"windowDurationMins":300}}}),
                "no usedPercent",
            ),
            (
                json!({"rateLimits":{"primary":{"usedPercent":8,"windowDurationMins":null}}}),
                "windowDurationMins is null",
            ),
            (
                json!({"ordinaryUsageAllowed":"yes","rateLimits":{"primary":{"usedPercent":8,"windowDurationMins":300}}}),
                "ordinaryUsageAllowed is \"yes\"",
            ),
        ] {
            assert_eq!(codex_reading(&value), Err(words.to_owned()));
        }
    }
    #[test]
    fn a_consume_is_answered_with_codexs_own_word() {
        let said = |word: &str| consumption(&json!({ "outcome": word }));
        assert_eq!(said("reset"), Ok(Consumption::Reset));
        assert_eq!(said("nothingToReset"), Ok(Consumption::NothingToReset));
        assert_eq!(said("noCredit"), Ok(Consumption::NoCredit));
        assert_eq!(said("alreadyRedeemed"), Ok(Consumption::AlreadyRedeemed));
        assert_eq!(said("consumed"), Ok(Consumption::Reset));
    }
    #[test]
    fn codex_app_server_is_reaped_after_its_answer() {
        // Execute an existing file: a concurrent fork cannot inherit a
        // descriptor opened for writing it and cause ETXTBSY at exec.
        let program = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/codex-app-server.sh");
        let server = AppServer::start(&app_server(program.to_str().unwrap())).unwrap();
        let child = server.0.id();
        // This open file refers to the original child even after PID reuse.
        // A zombie still has a readable stat; a reaped child returns ESRCH.
        let mut stat = std::fs::File::open(format!("/proc/{child}/stat")).unwrap();
        let value = server
            .call("account/rateLimits/read", json!({}), Wait::from_secs(5))
            .unwrap();
        assert_eq!(value, json!({"ok": true, "pid": child}));
        let status = stat.read_to_string(&mut String::new());
        assert!(
            matches!(&status, Err(error) if error.raw_os_error() == Some(3)),
            "app-server {child} was not reaped: {status:?}"
        );
    }
    #[test]
    fn a_codex_that_does_not_answer_is_waited_for_no_longer_than_the_wait() {
        let call = |program: &str| {
            AppServer::start(&app_server(program))
                .and_then(|server| server.call("x", json!({}), Wait::from_millis(100)))
                .unwrap_err()
        };
        let silent = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/codex-silent.sh"
        );
        assert_eq!(call(silent), "app-server gave no answer within 100ms");
        assert!(call("/no/such/codex").starts_with("/no/such/codex: "));
    }
}
