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
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
#[rkyv(derive(PartialEq, Eq, PartialOrd, Ord))]
pub struct Idempotency(pub alloc::string::String);
#[cfg(feature = "datom")]
#[rustfmt::skip]
impl datom_codec::Keying for Idempotency {
    fn as_word(&self) -> &str {
        datom_codec::Keying::as_word(&self.0)
    }
    fn from_word(word: &str) -> Self {
        Self(datom_codec::Keying::from_word(word))
    }
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct CodexConsumeReset {
    pub reset_id: signal_energy_nexus::ResetId,
    pub idempotency: Idempotency,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Send {
    pub recipient: signal_energy_nexus::Recipient,
    pub provider: signal_energy_nexus::Provider,
    pub level: signal_energy_nexus::Level,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Spent {
    pub recipient: signal_energy_nexus::Recipient,
    pub provider: signal_energy_nexus::Provider,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Consumption {
    Reset,
    NothingToReset,
    NoCredit,
    AlreadyRedeemed,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Delivery {
    Sent,
    Untaken(signal_flow::Output),
    Unanswered(alloc::string::String),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct CodexRateLimits {}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct ClaudeUsage {}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Emission {
    CodexRateLimits,
    CodexConsumeReset(CodexConsumeReset),
    ClaudeUsage,
    Send(Send),
    Spent(Spent),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Outcome {
    CodexRateLimitsObserved(
        core::result::Result<signal_energy_nexus::Reading, signal_energy_nexus::Failure>,
    ),
    CodexResetConsumed(core::result::Result<Consumption, signal_energy_nexus::Failure>),
    ClaudeUsageObserved(
        core::result::Result<signal_energy_nexus::Reading, signal_energy_nexus::Failure>,
    ),
    ReminderSent(Delivery),
    FaultSent(Delivery),
}
#[rustfmt::skip]
pub trait Emitted {
    type Outcome;
}
#[rustfmt::skip]
impl Emitted for CodexRateLimits {
    type Outcome = core::result::Result<
        signal_energy_nexus::Reading,
        signal_energy_nexus::Failure,
    >;
}
#[rustfmt::skip]
impl Emitted for CodexConsumeReset {
    type Outcome = core::result::Result<Consumption, signal_energy_nexus::Failure>;
}
#[rustfmt::skip]
impl Emitted for ClaudeUsage {
    type Outcome = core::result::Result<
        signal_energy_nexus::Reading,
        signal_energy_nexus::Failure,
    >;
}
#[rustfmt::skip]
impl Emitted for Send {
    type Outcome = Delivery;
}
#[rustfmt::skip]
impl Emitted for Spent {
    type Outcome = Delivery;
}
