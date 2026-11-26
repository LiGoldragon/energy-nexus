//! The text boundary for the private Read slice. There is no network transport,
//! provider process, credential access, or durable state in this crate.
use datom_codec::{Actualizing, Budget, Composing, Datomizable, Potential};
use energy_v1_read_contract::{
    CodexRateLimits, CreditPresence, Duration as NativeDuration, Emittable, NativeFailure,
    NativeObservation, NativeOutcome, NativeUsed, NativeWindow, Refused, ResetAt,
};
use protos::{Compactable, Protosizable, ReaderBudget};
use serde_json::Value;
use signal_energy_nexus::{
    Allowed, At, Duration, Expires, FiniteDecimal, Instant, Minutes, Name, Percent, Provider,
    Reading, Reset, ResetId, ResetStatus, Resets, Used, Window,
};
use worded::Worded;

pub const MAX_TEXT: u64 = 65_536;

pub fn decode<T: Composing>(text: &str) -> Result<T, &'static str> {
    if text.len() as u64 > MAX_TEXT {
        return Err("Datom exceeds the private exchange limit");
    }
    let mut budget = Budget {
        remaining: 65_536,
        reader: ReaderBudget::try_from(65_536).expect("reader budget"),
        depth: 0,
        maximum_depth: 64,
    };
    Potential::<T>::from(text)
        .actualize(&mut budget)
        .map_err(|_| "invalid Datom for the generated type")
}

pub fn encode<T: Datomizable>(value: &T) -> String {
    value.datomize(Vec::new()).protosize().compact()
}

/// Transient bytes bound by the driver to this exact exchange and the instant
/// it received them. Neither this parser nor a parsed outcome authorizes a call.
pub struct NativeReply<'a> {
    pub json: &'a str,
    pub observed_at: i64,
}

impl Emittable<NativeReply<'_>> for CodexRateLimits {
    fn emit(&self, reply: &NativeReply<'_>) -> NativeOutcome {
        match self.native_observation(reply) {
            Ok(observation) => NativeOutcome::Observed(observation),
            Err(refused) => NativeOutcome::Failed(NativeFailure {
                attempt: self.attempt.clone(),
                refused,
            }),
        }
    }
}

trait ParsingObservation {
    fn native_observation(&self, raw: &NativeReply<'_>) -> Result<NativeObservation, Refused>;
}

impl ParsingObservation for CodexRateLimits {
    fn native_observation(&self, raw: &NativeReply<'_>) -> Result<NativeObservation, Refused> {
        if raw.json.trim().is_empty() {
            return Err(Refused::Unanswered);
        }
        let reply: Value = serde_json::from_str(raw.json).map_err(|_| Refused::Malformed)?;
        if reply.get("id").and_then(Value::as_i64) != Some(self.attempt.rpc_id.0) {
            return Err(Refused::Unanswered);
        }
        if reply.get("error").is_some_and(|error| !error.is_null())
            || reply
                .get("jsonrpc")
                .is_some_and(|version| version.as_str() != Some("2.0"))
        {
            return Err(Refused::Malformed);
        }
        let body = reply.get("result").ok_or(Refused::Malformed)?;
        let (reading, native_window_vector, credit_presence) =
            parse(body, raw.observed_at).ok_or(Refused::Malformed)?;
        Ok(NativeObservation {
            attempt: self.attempt.clone(),
            reading,
            native_window_vector,
            credit_presence,
        })
    }
}

/// Only fields used by the typed observation cross the boundary. Unknown
/// ordinary-usage permission, null window units, and unknown credit status
/// cannot assert a successful Reading in this bounded contract.
fn parse(body: &Value, at: i64) -> Option<(Reading, Vec<NativeWindow>, CreditPresence)> {
    let allowed = body.get("ordinaryUsageAllowed")?.as_bool()?;
    let bucket = body
        .get("rateLimits")
        .and_then(Value::as_object)
        .or_else(|| body.get("rateLimitsByLimitId")?.get("codex")?.as_object())?;
    let mut windows = Vec::new();
    let mut reports = Vec::new();
    for key in ["primary", "secondary"] {
        let Some(window) = bucket.get(key).filter(|value| !value.is_null()) else {
            continue;
        };
        let duration = window.get("windowDurationMins")?.as_i64()?;
        let resets = window.get("resetsAt")?.as_i64()?;
        let used = window.get("usedPercent")?.as_f64()?;
        if !(1..=10_080).contains(&duration) || resets < 0 || !(0.0..=100.0).contains(&used) {
            return None;
        }
        let name = if duration == 10_080 {
            Name::Week
        } else {
            Name::Session
        };
        windows.push(Window {
            name: name.clone(),
            used: Used(Percent(used.round() as i64)),
            resets: Resets(Instant(resets)),
            duration: Duration(Minutes(duration)),
        });
        reports.push(NativeWindow {
            name,
            native_used: NativeUsed(FiniteDecimal::try_from(used).ok()?),
            reset_at: ResetAt(Instant(resets)),
            duration: NativeDuration(Minutes(duration)),
        });
    }
    if windows.is_empty() || at < 0 {
        return None;
    }
    let (presence, reset_vector) = match body.get("rateLimitResetCredits") {
        None | Some(Value::Null) => (CreditPresence::Absent, Vec::new()),
        Some(summary) => {
            let mut credits = Vec::new();
            for credit in summary.get("credits")?.as_array()? {
                let id = credit.get("id")?.as_str()?;
                let expires = credit.get("expiresAt")?.as_i64()?;
                if id.is_empty() || expires < 0 {
                    return None;
                }
                credits.push(Reset {
                    reset_id: ResetId::word(id.to_owned()),
                    reset_status: match credit.get("status")?.as_str()? {
                        "available" => ResetStatus::Available,
                        "redeeming" => ResetStatus::Redeeming,
                        "redeemed" => ResetStatus::Redeemed,
                        _ => return None,
                    },
                    expires: Expires(Instant(expires)),
                });
            }
            (CreditPresence::Present, credits)
        }
    };
    Some((
        Reading {
            provider: Provider::Codex,
            allowed: Allowed(allowed),
            window_vector: windows,
            reset_vector,
            at: At(Instant(at)),
        },
        reports,
        presence,
    ))
}
