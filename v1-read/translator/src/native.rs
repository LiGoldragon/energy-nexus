//! Fields read from Codex 0.171.0, ccf9be8cc458bd6b8336fe84d68d8893f2691a5e.
//! app-server/src/request_processors/account_processor.rs:1238–1255
//! determines which views identify the Codex bucket. The v2 wire DTOs are in
//! app-server-protocol/src/protocol/v2/account.rs:361–427,760–772,848–861.
//! This is a strict subset: unrelated native data is neither retained nor
//! needed to identify a bucket, credit or usage percentage.

use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{value::RawValue, Value};
use std::collections::HashSet;
use std::fmt;
use std::marker::PhantomData;

const CODEX: &str = "codex";

#[derive(Deserialize)]
pub(crate) struct RpcReply<'a> {
    pub(crate) id: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    pub(crate) jsonrpc: Option<Value>,
    pub(crate) error: Option<Value>,
    #[serde(borrow)]
    pub(crate) result: Option<&'a RawValue>,
}

fn present<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(input).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AccountRates<'a> {
    pub(crate) ordinary_usage_allowed: bool,
    #[serde(borrow)]
    rate_limits: Option<&'a RawValue>,
    #[serde(borrow)]
    rate_limits_by_limit_id: Option<KeyedLimits<'a>>,
    pub(crate) rate_limit_reset_credits: Option<CreditDetails>,
}

impl AccountRates<'_> {
    pub(crate) fn codex_bucket(&self) -> Option<Bucket> {
        if let Some(keyed) = &self.rate_limits_by_limit_id {
            // A present keyed view is authoritative. Neither an absent Codex
            // entry nor an unparseable entry permits falling back to another
            // view. In the native constructor, any explicit Codex ID would
            // also have produced a keyed Codex entry.
            return serde_json::from_str(keyed.codex?.get()).ok();
        }
        // The single-bucket view may instead be the first returned snapshot.
        // Without any keyed view, only an explicit Codex ID proves identity.
        let bucket: Bucket = serde_json::from_str(self.rate_limits?.get()).ok()?;
        (bucket.limit_id.as_deref() == Some(CODEX)).then_some(bucket)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BucketId {
    limit_id: Option<String>,
}

struct KeyedLimits<'a> {
    codex: Option<&'a RawValue>,
}

impl<'de: 'a, 'a> Deserialize<'de> for KeyedLimits<'a> {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        struct KeyedVisitor<'a>(PhantomData<&'a RawValue>);

        impl<'de: 'a, 'a> Visitor<'de> for KeyedVisitor<'a> {
            type Value = KeyedLimits<'a>;

            fn expecting(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt.write_str("rate-limit snapshots keyed by their native limit ID")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut names = HashSet::new();
                let mut codex = None;
                while let Some((key, snapshot)) = map.next_entry::<String, &'a RawValue>()? {
                    let id: BucketId =
                        serde_json::from_str(snapshot.get()).map_err(Error::custom)?;
                    // The server keys a snapshot with no limitId as "codex".
                    if key != id.limit_id.as_deref().unwrap_or(CODEX) || !names.insert(key.clone())
                    {
                        return Err(Error::custom(
                            "contradictory or duplicate bucket identifier",
                        ));
                    }
                    if key == CODEX {
                        codex = Some(snapshot);
                    }
                }
                Ok(KeyedLimits { codex })
            }
        }

        input.deserialize_map(KeyedVisitor(PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Bucket {
    limit_id: Option<String>,
    pub(crate) primary: Option<Window>,
    pub(crate) secondary: Option<Window>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Window {
    pub(crate) used_percent: i32,
    pub(crate) window_duration_mins: i64,
    pub(crate) resets_at: i64,
}

#[derive(Deserialize)]
pub(crate) struct CreditDetails {
    pub(crate) credits: Vec<Credit>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Credit {
    pub(crate) id: String,
    // The one constructible native reset kind. Missing, unknown and duplicate
    // discriminators fail deserialization before any credit crosses the pipe.
    #[serde(rename = "resetType")]
    _reset_type: ResetType,
    pub(crate) status: Status,
    pub(crate) expires_at: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum ResetType {
    CodexRateLimits,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Status {
    Available,
    Redeeming,
    Redeemed,
}
