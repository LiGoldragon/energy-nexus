#![allow(
    dead_code,
    non_camel_case_types,
    non_snake_case,
    unused_extern_crates,
    clippy::type_complexity
)]
#[rustfmt::skip]
extern crate alloc;
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Memory {
    pub latest_vector: alloc::vec::Vec<Latest>,
    pub history: History,
    pub configuration: Configuration,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Latest {
    pub provider: signal_energy_nexus::Provider,
    pub reading: signal_energy_nexus::Reading,
    pub level: signal_energy_nexus::Level,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct History(pub alloc::vec::Vec<signal_energy_nexus::Reading>);
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct RedeemExpiring(pub signal_energy_nexus::Minutes);
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct RedeemUsedAtLeast(pub signal_energy_nexus::Percent);
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Targets(pub alloc::vec::Vec<signal_energy_nexus::ProviderTarget>);
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Schedule(pub alloc::vec::Vec<signal_energy_nexus::Span>);
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Configuration {
    pub threshold_vector: alloc::vec::Vec<signal_energy_nexus::Threshold>,
    pub reminder_vector: alloc::vec::Vec<signal_energy_nexus::Reminder>,
    pub redeem_expiring: RedeemExpiring,
    pub redeem_used_at_least: RedeemUsedAtLeast,
    pub targets: Targets,
    pub schedule: Schedule,
    pub override_vector: alloc::vec::Vec<signal_energy_nexus::Override>,
    pub baseline: signal_energy_nexus::Baseline,
    pub time_zone_option: core::option::Option<signal_energy_nexus::TimeZone>,
    pub programs: Programs,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Programs {
    pub codex_program_option: core::option::Option<
        meta_signal_energy_nexus::CodexProgram,
    >,
    pub claude_credentials_option: core::option::Option<
        meta_signal_energy_nexus::ClaudeCredentials,
    >,
}
