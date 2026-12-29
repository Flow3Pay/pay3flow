use crate::{core::jwt::Jwt, db::DbPool};
pub use pay3flow_otc::{OtcState, UsersState};

#[derive(Clone)]
pub struct B2bState {
    pub pool: DbPool,
    pub jwt: Jwt,
    // Merchant login uses the same wallet proof verifier as user login.
    pub otc: crate::otc::Service,
    pub b2b: crate::b2b::Service,
}
