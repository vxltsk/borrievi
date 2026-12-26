//! Initial Xbox Kernel (`kernelx.dll`) HLE stubs.

use crate::{HleModule, hle_export};

/// Console type: 4 = Xbox Series S, 5 = Xbox Series X.
extern "system" fn GetConsoleType() -> u32 {
    tracing::debug!("HLE: GetConsoleType() -> Series S (4)");
    4
}

pub fn module() -> HleModule {
    HleModule {
        name: "kernel_xbox",
        dlls: &["kernelx.dll", "xgameplatform.dll"],
        exports: vec![hle_export!(GetConsoleType)],
    }
}
