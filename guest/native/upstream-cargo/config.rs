// SPDX-License-Identifier: MIT
use crate::{CargoResult, GlobalContext};
#[derive(Debug)]
pub struct HandleConfiguration {
    pub offline: bool,
}
impl HandleConfiguration {
    pub fn new(gctx: &GlobalContext) -> CargoResult<Self> {
        Ok(Self {
            offline: !gctx.network_allowed(),
        })
    }
}
