//! The frozen 0.9.22 archive shapes. New vocabulary can wrap a field that
//! was mandatory, or rename it, but it cannot be used to decode a new layout.
//! Unchanged leaves and closed sums retain their version-six representation.
use energy_nexus_core::{
    Configuration, History, Latest, Memory, RedeemExpiring, RedeemUsedAtLeast, Schedule, Targets,
    Validating,
};
use energy_nexus_emission::tuning::Tuning;
use rkyv::{Archive, Deserialize, Serialize};
use signal_energy_nexus::*;
use signal_flow::{Address, Domain, Role};
use std::{io, path::Path};

#[derive(Archive, Serialize, Deserialize)]
struct Six {
    latest: Vec<Held>,
    history: Vec<Observation>,
    rules: Rules,
}
#[derive(Archive, Serialize, Deserialize)]
struct Held {
    provider: Provider,
    reading: Observation,
    level: Level,
}
#[derive(Archive, Serialize, Deserialize)]
struct Observation {
    provider: Provider,
    allowed: bool,
    windows: Vec<Limit>,
    credits: Vec<Credit>,
    at: At,
}
#[derive(Archive, Serialize, Deserialize)]
struct Limit {
    name: Name,
    used: Used,
    resets: Instant,
    duration: Duration,
}
#[derive(Archive, Serialize, Deserialize)]
struct Credit {
    id: ResetId,
    status: Status6,
    expires: Instant,
}
#[derive(Archive, Serialize, Deserialize)]
enum Status6 {
    Available,
    Redeeming,
    Redeemed,
}

impl std::convert::From<Observation> for Reading {
    fn from(old: Observation) -> Self {
        let windows = old
            .windows
            .into_iter()
            .map(|limit| Window {
                name: limit.name,
                used: limit.used,
                resets: Resets(Some(limit.resets)),
                duration: limit.duration,
            })
            .collect();
        let resets = old
            .credits
            .into_iter()
            .map(|credit| Reset {
                reset_id: credit.id,
                reset_status: match credit.status {
                    Status6::Available => ResetStatus::Available,
                    Status6::Redeeming => ResetStatus::Redeeming,
                    Status6::Redeemed => ResetStatus::Redeemed,
                },
                expires: Expires(Some(credit.expires)),
            })
            .collect();
        Self {
            provider: old.provider,
            allowed: Allowed(Some(old.allowed)),
            window_vector: windows,
            reset_vector_option: Some(resets),
            at: old.at,
        }
    }
}

// Flow 0.9 stored open enums: fixed tags, then the added word with unit
// payload. The serving contract names the same parts by strings.
#[derive(Archive, Serialize, Deserialize)]
enum OldRole {
    Direction,
    Design,
    Code,
    Audit,
    Operation,
    Added(String),
}
#[derive(Archive, Serialize, Deserialize)]
enum OldDomain {
    System,
    Added(String),
}
#[derive(Archive, Serialize, Deserialize)]
struct OldReminder {
    provider: Provider,
    level: Level,
    role: OldRole,
    domain: OldDomain,
}
fn word(mut name: String) -> String {
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}
impl std::convert::From<OldReminder> for Reminder {
    fn from(old: OldReminder) -> Self {
        let role = match old.role {
            OldRole::Direction => "Direction".into(),
            OldRole::Design => "Design".into(),
            OldRole::Code => "Code".into(),
            OldRole::Audit => "Audit".into(),
            OldRole::Operation => "Operation".into(),
            OldRole::Added(name) => word(name),
        };
        let domain = match old.domain {
            OldDomain::System => "System".into(),
            OldDomain::Added(name) => word(name),
        };
        Self {
            provider: old.provider,
            level: old.level,
            recipient: Recipient(Address {
                role: Role(role),
                domain: Domain(domain),
            }),
        }
    }
}

#[derive(Archive, Serialize, Deserialize)]
struct Rules {
    thresholds: Vec<Threshold>,
    reminders: Vec<OldReminder>,
    lead: RedeemExpiring,
    minimum: RedeemUsedAtLeast,
    targets: Targets,
    schedule: Schedule,
    overrides: Vec<Override>,
    baseline: Baseline,
    zone: Option<TimeZone>,
    programs: Paths,
}
#[derive(Archive, Serialize, Deserialize)]
struct Paths {
    codex: Option<String>,
    claude: Option<String>,
}

fn invalid(error: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

fn payload<'a>(bytes: &'a [u8], magic: &[u8; 8], version: u32) -> io::Result<&'a [u8]> {
    let Some(header) = bytes.get(..20) else {
        return Err(invalid("short Energy envelope"));
    };
    let body = &bytes[header.len()..];
    if &header[..8] != magic
        || header[8..12] != version.to_le_bytes()
        || header[12..] != (body.len() as u64).to_le_bytes()
    {
        return Err(invalid("wrong Energy archive kind, version or length"));
    }
    Ok(body)
}

pub fn admit(path: &Path, mut tuning: Tuning) -> io::Result<(Memory, Tuning)> {
    let bytes = std::fs::read(path)?;
    let old = rkyv::from_bytes::<Six, rkyv::rancor::Error>(payload(&bytes, b"ENXMEMRY", 6)?)
        .map_err(invalid)?;
    let rules = old.rules;
    let configuration = Configuration {
        threshold_vector: rules.thresholds,
        reminder_vector: rules.reminders.into_iter().map(Reminder::from).collect(),
        redeem_expiring: rules.lead,
        redeem_used_at_least: rules.minimum,
        targets: rules.targets,
        schedule: rules.schedule,
        override_vector: rules.overrides,
        baseline: rules.baseline,
        time_zone_option: rules.zone,
    };
    configuration.validate().map_err(invalid)?;
    tuning.codex.0.path.0 = rules.programs.codex.unwrap_or_default();
    tuning.claude.credentials.0 = rules.programs.claude.unwrap_or_default();
    let latest_vector = old
        .latest
        .into_iter()
        .map(|entry| Latest {
            provider: entry.provider,
            level: entry.level,
            reading: entry.reading.into(),
        })
        .collect();
    let history = History(old.history.into_iter().map(Reading::from).collect());
    Ok((
        Memory {
            latest_vector,
            history,
            configuration,
        },
        tuning,
    ))
}

// ENXSPENT, version 1. RetryAt is absolute: never restart the budget or
// derive another relative delay when crossing the version boundary.
#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
enum Decision {
    Redeemed,
    AlreadyRedeemed,
    NoCredit,
    BelowMinimum,
    RetryAt(i64),
    Failed,
    ObservationFailed,
}
#[derive(Archive, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct Entry {
    id: String,
    expires: i64,
    at: i64,
    decision: Decision,
}
#[derive(Archive, Serialize, Deserialize, Debug, Default)]
struct Ledger(Vec<Entry>);

fn ledger(path: &Path) -> io::Result<Ledger> {
    match std::fs::read(path) {
        Ok(bytes) => {
            rkyv::from_bytes::<Ledger, rkyv::rancor::Error>(payload(&bytes, b"ENXSPENT", 1)?)
                .map_err(invalid)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Ledger::default()),
        Err(error) => Err(error),
    }
}

pub fn credits(path: &Path) -> io::Result<energy_nexus_core::Redemptions> {
    Ok(energy_nexus_core::Redemptions(
        ledger(path)?
            .0
            .into_iter()
            .map(|entry| {
                let refused_option = match entry.decision {
                    Decision::Redeemed => None,
                    Decision::AlreadyRedeemed => Some(Refused::AlreadyRedeemed),
                    Decision::NoCredit => Some(Refused::NoCredit),
                    Decision::BelowMinimum => Some(Refused::BelowMinimum),
                    Decision::RetryAt(at) => Some(Refused::RetryAt(Instant(at))),
                    Decision::Failed => Some(Refused::RetryExhausted),
                    Decision::ObservationFailed => Some(Refused::ObservationFailed),
                };
                Redemption {
                    reset: Reset {
                        reset_id: ResetId(entry.id),
                        expires: Expires(Some(Instant(entry.expires))),
                        reset_status: if matches!(
                            refused_option,
                            None | Some(Refused::AlreadyRedeemed)
                        ) {
                            ResetStatus::Redeemed
                        } else {
                            ResetStatus::Available
                        },
                    },
                    instant: Instant(entry.at),
                    refused_option,
                }
            })
            .collect(),
    ))
}

pub fn give_back(path: &Path, journal: &energy_nexus_core::Redemptions) -> io::Result<()> {
    use std::io::Write;
    let mut entries = vec![];
    for attempt in &journal.0 {
        let Some(expires) = attempt.reset.expires.0 else {
            // v6 has no undated credit. A success must still retire its id.
            if attempt.refused_option.is_some()
                && !matches!(
                    attempt.refused_option,
                    Some(Refused::AlreadyRedeemed | Refused::NoCredit)
                )
            {
                return Err(invalid(
                    "cannot return an unsettled credit without expiry to version six",
                ));
            }
            let decision = match &attempt.refused_option {
                Some(Refused::NoCredit) => Decision::NoCredit,
                Some(Refused::AlreadyRedeemed) => Decision::AlreadyRedeemed,
                _ => Decision::Redeemed,
            };
            entries.push(Entry {
                id: attempt.reset.reset_id.0.clone(),
                expires: 0,
                at: attempt.instant.0,
                decision,
            });
            continue;
        };
        let decision = match &attempt.refused_option {
            None => Decision::Redeemed,
            Some(Refused::AlreadyRedeemed) => Decision::AlreadyRedeemed,
            Some(Refused::NoCredit) => Decision::NoCredit,
            Some(Refused::RetryAt(at)) => Decision::RetryAt(at.0),
            Some(Refused::BelowMinimum | Refused::RuleRefused(_)) => Decision::BelowMinimum,
            Some(Refused::ObservationFailed) => Decision::ObservationFailed,
            Some(Refused::ProviderDown(_) | Refused::NothingToReset | Refused::RetryExhausted) => {
                Decision::Failed
            }
            Some(Refused::NoReset) => Decision::NoCredit,
        };
        entries.push(Entry {
            id: attempt.reset.reset_id.0.clone(),
            expires: expires.0,
            at: attempt.instant.0,
            decision,
        });
    }
    let original = ledger(path)?;
    if !entries.starts_with(&original.0) {
        return Err(invalid(
            "release journal advanced independently; not replacing it",
        ));
    }
    if entries == original.0 {
        return Ok(());
    }
    let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&Ledger(entries)).map_err(invalid)?;
    let staged = path.with_extension("new");
    let mut file = std::fs::File::create(&staged)?;
    file.write_all(b"ENXSPENT")?;
    file.write_all(&1u32.to_le_bytes())?;
    file.write_all(&(bytes.len() as u64).to_le_bytes())?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    std::fs::rename(staged, path)?;
    std::fs::File::open(path.parent().unwrap())?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_seven_decisions_round_trip_with_the_exact_retry_deadline() {
        let here = std::env::temp_dir().join(format!("energy-trial-{}", std::process::id()));
        std::fs::create_dir(&here).unwrap();
        let path = here.join("energy-redemptions.rkyv");
        let rows = [
            Decision::Redeemed,
            Decision::AlreadyRedeemed,
            Decision::NoCredit,
            Decision::BelowMinimum,
            Decision::RetryAt(129),
            Decision::Failed,
            Decision::ObservationFailed,
        ];
        let old = Ledger(
            rows.into_iter()
                .enumerate()
                .map(|(i, decision)| Entry {
                    id: i.to_string(),
                    expires: 200,
                    at: 100 + i as i64,
                    decision,
                })
                .collect(),
        );
        let archived = rkyv::to_bytes::<rkyv::rancor::Error>(&old).unwrap();
        let mut bytes = b"ENXSPENT".to_vec();
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.extend_from_slice(&(archived.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&archived);
        std::fs::write(&path, &bytes).unwrap();
        let decisions = credits(&path).unwrap();
        assert_eq!(
            decisions.0[4].refused_option,
            Some(Refused::RetryAt(Instant(129)))
        );
        let missing = here.join("returned.rkyv");
        give_back(&missing, &decisions).unwrap();
        assert_eq!(ledger(&missing).unwrap().0, old.0);
        give_back(&missing, &decisions).unwrap();
        assert_eq!(credits(&missing).unwrap(), decisions);
        assert!(give_back(&path, &energy_nexus_core::Redemptions(vec![])).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::write(&missing, &bytes[..bytes.len() - 1]).unwrap();
        assert!(credits(&missing).is_err());
        std::fs::remove_dir_all(&here).unwrap();
    }

    #[test]
    fn nested_v6_records_keep_each_observation_program_and_recipient() {
        let sample = || Observation {
            provider: Provider::Codex,
            allowed: false,
            windows: vec![Limit {
                name: Name::Week,
                used: Used(Percent(55)),
                resets: Instant(45200),
                duration: Duration(Minutes(10080)),
            }],
            credits: vec![Credit {
                id: ResetId("saved".into()),
                status: Status6::Available,
                expires: Instant(6000),
            }],
            at: At(Instant(59)),
        };
        let data = Six {
            latest: vec![Held {
                provider: Provider::Codex,
                reading: sample(),
                level: Level::Out,
            }],
            history: vec![sample(), sample()],
            rules: Rules {
                thresholds: vec![Threshold {
                    level: Level::Low,
                    left: Left(Percent(0)),
                }],
                reminders: vec![OldReminder {
                    provider: Provider::Codex,
                    level: Level::Low,
                    role: OldRole::Code,
                    domain: OldDomain::Added("energy".into()),
                }],
                lead: RedeemExpiring(Minutes(60)),
                minimum: RedeemUsedAtLeast(Percent(7)),
                targets: Targets(vec![]),
                schedule: Schedule(vec![]),
                overrides: vec![],
                baseline: Baseline(Percent(100)),
                zone: Some(TimeZone("Etc/UTC".into())),
                programs: Paths {
                    codex: Some("/fixture/app".into()),
                    claude: Some("/fixture/auth".into()),
                },
            },
        };
        let old = rkyv::to_bytes::<rkyv::rancor::Error>(&data).unwrap();
        let mut bytes = b"ENXMEMRY".to_vec();
        bytes.extend_from_slice(&6u32.to_le_bytes());
        bytes.extend_from_slice(&(old.len() as u64).to_le_bytes());
        bytes.extend_from_slice(&old);
        let memory: Six =
            rkyv::from_bytes::<Six, rkyv::rancor::Error>(payload(&bytes, b"ENXMEMRY", 6).unwrap())
                .unwrap();
        assert!(payload(&bytes, b"ENXMEMRY", 5).is_err());
        let reading = Reading::from(memory.latest.into_iter().next().unwrap().reading);
        assert_eq!(reading.allowed, Allowed(Some(false)));
        assert_eq!(
            reading.window_vector[0].resets,
            Resets(Some(Instant(45200)))
        );
        assert_eq!(
            reading.reset_vector_option.unwrap()[0].expires,
            Expires(Some(Instant(6000)))
        );
        assert_eq!(memory.history.len(), 2);
        let reminder = Reminder::from(memory.rules.reminders.into_iter().next().unwrap());
        assert_eq!(reminder.recipient.0.domain.0, "Energy");
        assert_eq!(memory.rules.programs.codex.as_deref(), Some("/fixture/app"));
        assert_eq!(
            memory.rules.programs.claude.as_deref(),
            Some("/fixture/auth")
        );
    }
}
