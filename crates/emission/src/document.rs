//! What a provider's JSON answer is read with.

use serde_json::Value;
use signal_energy_nexus::{Allowed, At, Instant, Percent, Provider, Reading, Reset, Used, Window};

pub fn now() -> i64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}
/// A member of a provider's answer, where it is there and not null.
pub fn said<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|value| !value.is_null())
}
/// A member the reading needs, read with `as_type`.
pub fn needed<'a, T>(
    value: &'a Value,
    key: &str,
    as_type: impl FnOnce(&'a Value) -> Option<T>,
) -> Result<T, String> {
    let member = value.get(key).ok_or_else(|| format!("no {key}"))?;
    as_type(member).ok_or_else(|| format!("{key} is {member}"))
}
/// A member that may be missing or null, read with `as_type` where it is not.
pub fn optional<'a, T>(
    value: &'a Value,
    key: &str,
    as_type: impl FnOnce(&'a Value) -> Option<T>,
) -> Result<Option<T>, String> {
    said(value, key)
        .map(|_| needed(value, key, as_type))
        .transpose()
}
pub fn used(window: &Value, key: &str) -> Result<Used, String> {
    let percent = needed(window, key, Value::as_f64)?;
    Ok(Used(Percent(percent.round() as i64)))
}
/// A reading taken now; one that names no window is none.
pub fn reading(
    provider: Provider,
    allowed: Option<bool>,
    window_vector: Vec<Window>,
    reset_vector_option: Option<Vec<Reset>>,
) -> Result<Reading, String> {
    if window_vector.is_empty() {
        return Err("no window".into());
    }
    Ok(Reading {
        provider,
        allowed: Allowed(allowed),
        window_vector,
        reset_vector_option,
        at: At(Instant(now())),
    })
}
