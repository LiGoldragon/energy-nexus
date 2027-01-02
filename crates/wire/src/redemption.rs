//! The redemption journal is separate so the version-six store stays readable
//! in both directions. Only the daemon writes it, under the existing State lock.
use super::{Earlier, Envelope, MemoryRefusal, Persisted, Place, Upgrade};

#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Redeemed,
    AlreadyRedeemed,
    NoCredit,
    BelowMinimum,
    RetryAt(i64),
    Failed,
    ObservationFailed,
}

#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Debug, Clone)]
pub struct Redemption {
    pub id: String,
    pub expires: i64,
    pub at: i64,
    pub decision: Decision,
}

#[derive(rkyv::Archive, rkyv::Serialize, rkyv::Deserialize, Debug, Default)]
pub struct Redemptions(pub Vec<Redemption>);

impl Place {
    pub fn redemptions(&self) -> std::path::PathBuf {
        self.state.join("energy-redemptions.rkyv")
    }
    pub fn redemption_history(&self) -> Result<Redemptions, MemoryRefusal> {
        Ok(Upgrade::from(Redemptions::admit(&self.redemptions())?).memory)
    }
}

impl Persisted for Redemptions {
    const ENVELOPE: Envelope = Envelope {
        magic: *b"ENXSPENT",
        version: 1,
    };
    type Uncarried = std::convert::Infallible;
    fn from_archive(archive: &[u8]) -> Result<Self, String> {
        rkyv::from_bytes::<Self, rkyv::rancor::Error>(archive).map_err(|error| error.to_string())
    }
    fn upgrade(earlier: Earlier, _: &[u8]) -> Result<Upgrade<Self>, String> {
        Err(format!("no redemption journal for {earlier:?}"))
    }
    fn to_archive(&self) -> Result<rkyv::util::AlignedVec, String> {
        rkyv::to_bytes::<rkyv::rancor::Error>(self).map_err(|error| error.to_string())
    }
    fn validate(&self) -> Result<(), String> {
        Ok(())
    }
}
