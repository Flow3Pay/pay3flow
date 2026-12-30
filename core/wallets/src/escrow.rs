use super::{
    error::{invalid, Result},
    wallet,
};
use serde::{Deserialize, Serialize};
/// A quote snapshots the deployment identity so configuration changes cannot retarget it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EscrowPolicy {
    pub factory: String,
    pub factory_code_hash: String,
    pub arbitrator: String,
    pub singleton: String,
    pub singleton_code_hash: String,
}
impl EscrowPolicy {
    pub fn validate(&self) -> Result<()> {
        for value in [&self.factory, &self.arbitrator, &self.singleton] {
            if wallet::address("ethereum", value)? != *value
                || value == &format!("0x{}", "0".repeat(40))
            {
                return Err(invalid(
                    "escrow addresses must be nonzero canonical Ethereum addresses",
                ));
            }
        }
        for value in [&self.factory_code_hash, &self.singleton_code_hash] {
            if !value.starts_with("0x") || wallet::unhex(value)?.len() != 32 {
                return Err(invalid("escrow requires pinned deployment bytecode hashes"));
            }
        }
        Ok(())
    }
}
