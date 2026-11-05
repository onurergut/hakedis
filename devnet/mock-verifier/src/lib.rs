//! Local development stand-in for the Reclaim verifier contract.
//!
//! Accepts every `VerifyProof` message without checking signatures. Only for local devnets and
//! tests; the real Reclaim verifier must be used on any public network.

use cosmwasm_std::{entry_point, DepsMut, Empty, Env, MessageInfo, Response, StdResult};
use hakedis::msg::VerifierMsg;

#[entry_point]
pub fn instantiate(_: DepsMut, _: Env, _: MessageInfo, _: Empty) -> StdResult<Response> {
    Ok(Response::new())
}

#[entry_point]
pub fn execute(_: DepsMut, _: Env, _: MessageInfo, msg: VerifierMsg) -> StdResult<Response> {
    match msg {
        VerifierMsg::VerifyProof(_) => Ok(Response::new().add_attribute("verified", "mock")),
    }
}
