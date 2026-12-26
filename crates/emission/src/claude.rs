//! Claude's usage, asked at its provider over HTTP.

use std::fs::read_to_string;
use std::time::Duration as Wait;

use serde_json::Value;
use signal_energy_nexus::{
    failed, Cause, Duration, Failure, HttpStatus, Instant, Minutes, Name, Percent, Provider,
    Reading, Resets, RetryAfter, Seconds, Status, Used, Window,
};

use crate::document::{needed, optional, reading, said, used};

/// Reads Claude's usage at `endpoint` with the credentials at
/// `credentials_path`, waiting at most `wait`; a reading that fails comes back
/// as its `Failure`, with the answer's status and the `retry-after` it
/// carried, in whole seconds from `now`.
pub fn claude_reading(
    endpoint: &str,
    credentials_path: &str,
    now: i64,
    wait: Wait,
) -> Result<Reading, Failure> {
    let token = read_to_string(credentials_path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str::<Value>(&text).map_err(|error| error.to_string()))
        .and_then(|credentials| {
            let token = credentials.pointer("/claudeAiOauth/accessToken");
            let token = token.and_then(Value::as_str).map(str::to_owned);
            token.ok_or_else(|| "no claudeAiOauth.accessToken".to_owned())
        })
        .map_err(|words| failed(Cause::CredentialsUnreadable(words)))?;
    let unreached = |error: ureq::Error| failed(Cause::Unreached(error.to_string()));
    let mut response = ureq::get(endpoint)
        .config()
        .http_status_as_error(false)
        .timeout_global(Some(wait))
        .build()
        .header("Authorization", &format!("Bearer {token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .call()
        .map_err(unreached)?;
    let status = response.status();
    let retry_after = response.headers().get("retry-after");
    let retry_after = retry_after
        .and_then(|value| value.to_str().ok())
        .and_then(|value| retry_after_seconds(value, now));
    let answered = |cause| Failure {
        cause,
        status: Status(Some(HttpStatus(i64::from(status.as_u16())))),
        retry_after: RetryAfter(retry_after.map(Seconds)),
    };
    if !status.is_success() {
        return Err(answered(Cause::Refused));
    }
    let body = response.body_mut().read_to_string().map_err(unreached)?;
    serde_json::from_str::<Value>(&body)
        .map_err(|error| error.to_string())
        .and_then(|body| claude_document(&body))
        .map_err(|words| answered(Cause::AnswerUnreadable(words)))
}
/// A `retry-after` header: whole seconds, or an HTTP date taken against
/// `now`.
fn retry_after_seconds(value: &str, now: i64) -> Option<i64> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<i64>() {
        return Some(seconds.max(0));
    }
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc2822)
        .ok()
        .map(|date| (date.unix_timestamp() - now).max(0))
}
/// The instant a window of Claude's resets, an RFC 3339 text.
fn claude_reset(window: &Value) -> Result<Resets, String> {
    let instant = |value: &Value| {
        time::OffsetDateTime::parse(
            value.as_str()?,
            &time::format_description::well_known::Rfc3339,
        )
        .ok()
    };
    let resets = optional(window, "resets_at", instant)?;
    Ok(Resets(resets.map(|date| Instant(date.unix_timestamp()))))
}
/// Claude says neither whether usage is allowed nor which resets there are.
fn claude_document(value: &Value) -> Result<Reading, String> {
    let mut windows = Vec::new();
    for (key, name, duration) in [
        ("five_hour", Name::Session, 300),
        ("seven_day", Name::Week, 10080),
    ] {
        if let Some(window) = said(value, key) {
            windows.push(Window {
                name,
                used: used(window, "utilization")?,
                resets: claude_reset(window)?,
                duration: Duration(Minutes(duration)),
            });
        }
    }
    let shares = optional(value, "weekly_scoped_shares", Value::as_array)?;
    if let (Some(week), Some(share)) = (
        said(value, "seven_day"),
        shares.and_then(|shares| shares.first()),
    ) {
        let allowance = needed(share, "allowance_percent_of_weekly", Value::as_f64)?;
        let spent = needed(share, "used_percent_of_weekly", Value::as_f64)?;
        if allowance > 0.0 {
            windows.push(Window {
                name: Name::FableWeek,
                used: Used(Percent((spent * 100.0 / allowance).round() as i64)),
                resets: claude_reset(week)?,
                duration: Duration(Minutes(10080)),
            });
        }
    }
    reading(Provider::Claude, None, windows, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    #[test]
    fn an_answer_without_what_a_reading_needs_is_unreadable_and_says_what() {
        for (value, words) in [
            (json!({"five_hour":null}), "no window"),
            (json!({"five_hour":{"resets_at":null}}), "no utilization"),
            (
                json!({"five_hour":{"utilization":1.0,"resets_at":"soon"}}),
                "resets_at is \"soon\"",
            ),
        ] {
            assert_eq!(claude_document(&value), Err(words.to_owned()));
        }
    }
    #[test]
    fn claude_fixture_maps_named_windows() {
        let value = json!({"five_hour":{"utilization":8.0,"resets_at":"2026-11-04T10:00:00Z"},"seven_day":{"utilization":34.0,"resets_at":"2026-11-08T10:00:00Z"},"weekly_scoped_shares":[{"allowance_percent_of_weekly":50.0,"used_percent_of_weekly":31.5} ]});
        let reading = claude_document(&value).unwrap();
        assert_eq!(reading.window_vector[1].name, Name::Week);
        assert_eq!(reading.window_vector[1].used, Used(Percent(34)));
        assert_eq!(reading.window_vector[2].name, Name::FableWeek);
        assert_eq!(reading.window_vector[2].used, Used(Percent(63)));
    }
    /// A provider at a local address that answers one request with `answer`,
    /// header lines and all, and goes.
    fn answering(answer: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/api/oauth/usage", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                let _ = stream.write_all(answer.as_bytes());
            }
        });
        endpoint
    }
    fn credentials(directory: &std::path::Path) -> String {
        let path = directory.join("credentials.json");
        std::fs::write(&path, r#"{"claudeAiOauth":{"accessToken":"token"}}"#).unwrap();
        path.to_string_lossy().into_owned()
    }
    const WAIT: Wait = Wait::from_secs(5);
    fn answered(status: i64, retry_after: Option<i64>, cause: Cause) -> Failure {
        Failure {
            cause,
            status: Status(Some(HttpStatus(status))),
            retry_after: RetryAfter(retry_after.map(Seconds)),
        }
    }
    #[test]
    fn claude_read_refused_is_recorded_with_its_status_and_retry_after() {
        let directory = tempfile::tempdir().unwrap();
        let endpoint = answering(
            "HTTP/1.1 429 Too Many Requests\r\nretry-after: 30\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        );
        assert_eq!(
            claude_reading(&endpoint, &credentials(directory.path()), 1_000, WAIT),
            Err(answered(429, Some(30), Cause::Refused))
        );
    }
    #[test]
    fn claude_read_refused_names_the_retry_after_given_as_a_date() {
        let directory = tempfile::tempdir().unwrap();
        let endpoint = answering(
            "HTTP/1.1 429 Too Many Requests\r\nretry-after: Wed, 21 Oct 2015 07:28:00 GMT\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        );
        // the date is 1445412480; read 100 seconds before it
        assert_eq!(
            claude_reading(
                &endpoint,
                &credentials(directory.path()),
                1_445_412_380,
                WAIT
            ),
            Err(answered(429, Some(100), Cause::Refused))
        );
        assert_eq!(retry_after_seconds("7", 0), Some(7));
        assert_eq!(retry_after_seconds("soon", 0), None);
        assert_eq!(
            retry_after_seconds("Wed, 21 Oct 2015 07:28:00 GMT", 1_445_412_580),
            Some(0)
        );
    }
    #[test]
    fn claude_read_refused_without_a_retry_after_records_none() {
        let directory = tempfile::tempdir().unwrap();
        let endpoint = answering(
            "HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        );
        assert_eq!(
            claude_reading(&endpoint, &credentials(directory.path()), 1_000, WAIT),
            Err(answered(503, None, Cause::Refused))
        );
    }
    #[test]
    fn claude_read_answered_is_the_reading() {
        let directory = tempfile::tempdir().unwrap();
        let endpoint = answering(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{\"seven_day\":{\"utilization\":34.0,\"resets_at\":\"2026-11-08T10:00:00Z\"},\"five_hour\":null}",
        );
        let reading =
            claude_reading(&endpoint, &credentials(directory.path()), 1_000, WAIT).unwrap();
        assert_eq!(reading.window_vector.len(), 1);
        assert_eq!(reading.window_vector[0].name, Name::Week);
    }
    #[test]
    fn claude_read_answered_with_no_json_is_unreadable_with_its_status() {
        let directory = tempfile::tempdir().unwrap();
        let endpoint =
            answering("HTTP/1.1 200 OK\r\ncontent-length: 4\r\nconnection: close\r\n\r\nnope");
        assert_eq!(
            claude_reading(&endpoint, &credentials(directory.path()), 1_000, WAIT),
            Err(answered(
                200,
                None,
                Cause::AnswerUnreadable("expected ident at line 1 column 2".into())
            ))
        );
    }
    #[test]
    fn claude_read_with_no_credentials_or_no_provider_says_which() {
        let directory = tempfile::tempdir().unwrap();
        let read = |endpoint: &str, path: &str, wait| {
            let failure = claude_reading(endpoint, path, 0, wait).unwrap_err();
            assert_eq!(failure, failed(failure.cause.clone()));
            failure.cause
        };
        let missing = directory.path().join("absent.json");
        assert!(matches!(
            read("http://127.0.0.1:9/", &missing.to_string_lossy(), WAIT),
            Cause::CredentialsUnreadable(words) if words.contains("No such file")
        ));
        let tokenless = directory.path().join("tokenless.json");
        std::fs::write(&tokenless, r#"{"claudeAiOauth":{}}"#).unwrap();
        assert_eq!(
            read("http://127.0.0.1:9/", &tokenless.to_string_lossy(), WAIT),
            Cause::CredentialsUnreadable("no claudeAiOauth.accessToken".into())
        );
        // nothing listens at a port that was just released
        let held = credentials(directory.path());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/", listener.local_addr().unwrap());
        assert!(matches!(
            read(&endpoint, &held, Wait::from_millis(100)),
            Cause::Unreached(words) if words.contains("timeout")
        ));
        drop(listener);
        assert!(matches!(read(&endpoint, &held, WAIT), Cause::Unreached(_)));
    }
    #[test]
    fn claude_missing_window_is_absent() {
        let value = json!({"five_hour":{"utilization":8.0,"resets_at":"2026-11-04T10:00:00Z"},"seven_day":{"utilization":34.0,"resets_at":"2026-11-08T10:00:00Z"},"weekly_scoped_shares":[]});
        let reading = claude_document(&value).unwrap();
        assert_eq!(reading.window_vector.len(), 2);
        assert!(reading
            .window_vector
            .iter()
            .all(|window| window.name != Name::FableWeek));
    }
}
