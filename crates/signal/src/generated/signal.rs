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
pub struct Redemption {
    pub reset: crate::Reset,
    pub instant: crate::Instant,
    pub refused_option: core::option::Option<Refused>,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Refused {
    ProviderDown(crate::Failure),
    NoReset,
    NothingToReset,
    NoCredit,
    AlreadyRedeemed,
    RetryAt(crate::Instant),
    RetryExhausted,
    BelowMinimum,
    ObservationFailed,
    RuleRefused(alloc::string::String),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Input {
    Read(crate::Provider),
    Subscribe,
    Redeem(crate::Provider),
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Read_Data {
    pub reading: crate::Reading,
    pub pace_vector: alloc::vec::Vec<crate::Pace>,
    pub failure_option: core::option::Option<crate::Failure>,
    pub redemption_option: core::option::Option<Redemption>,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub struct Changed_Data {
    pub provider: crate::Provider,
    pub level: crate::Level,
    pub reading: crate::Reading,
}
#[rustfmt::skip]
#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Compositional)
)]
pub enum Output {
    Read(Read_Data),
    Subscribed,
    Redeemed(crate::Reset),
    Changed(Changed_Data),
    Refused(Refused),
}
#[rustfmt::skip]
#[allow(clippy::result_large_err, clippy::ptr_arg, clippy::borrowed_box)]
pub trait Answering {
    fn read(
        &self,
        provider: &crate::Provider,
    ) -> core::result::Result<Read_Data, Output>;
    fn subscribe(&self) -> core::result::Result<(), Output>;
    fn redeem(
        &self,
        provider: &crate::Provider,
    ) -> core::result::Result<crate::Reset, Output>;
}
#[rustfmt::skip]
pub trait Answerable {
    type Answer;
    fn answer<Nexus: Answering>(&self, nexus: &Nexus) -> Self::Answer;
}
#[rustfmt::skip]
impl Answerable for Input {
    type Answer = Output;
    fn answer<Nexus: Answering>(&self, nexus: &Nexus) -> Output {
        match self {
            Input::Read(carried) => {
                nexus.read(carried).map_or_else(|refusal| refusal, Output::Read)
            }
            Input::Subscribe => {
                nexus.subscribe().map_or_else(|refusal| refusal, |()| Output::Subscribed)
            }
            Input::Redeem(carried) => {
                nexus.redeem(carried).map_or_else(|refusal| refusal, Output::Redeemed)
            }
        }
    }
}
#[rustfmt::skip]
pub const DIGEST: ::signal::ContractDigest = ::signal::Handshake::composed(
    ::signal::ContractDigest(1532061671346289087i64),
    &[],
);
#[rustfmt::skip]
impl ::signal::Contracted for Input {
    const CONTRACT_DIGEST: ::signal::ContractDigest = DIGEST;
}
#[rustfmt::skip]
impl ::signal::Greeting for Input {
    const GREETING: ::signal::ContractDigest = DIGEST;
}
