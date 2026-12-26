//! Initial Xbox Game Runtime (`xgameruntime.dll`) HLE stubs.

use crate::{HleModule, hle_export};

pub type HRESULT = i32;
pub const S_OK: HRESULT = 0;

/// Xbox Series S = 4, Xbox Series X = 5 (XSystemDeviceType).
const XSYSTEM_DEVICE_TYPE_XBOX_SCARLETT_LOCKHART: u32 = 4;

extern "system" fn XGameRuntimeInitialize() -> HRESULT {
    tracing::info!("HLE: XGameRuntimeInitialize() -> S_OK");
    S_OK
}

extern "system" fn XGameRuntimeUninitialize() {
    tracing::info!("HLE: XGameRuntimeUninitialize()");
}

extern "system" fn XSystemGetDeviceType() -> u32 {
    tracing::debug!("HLE: XSystemGetDeviceType() -> Series S (4)");
    XSYSTEM_DEVICE_TYPE_XBOX_SCARLETT_LOCKHART
}

pub fn module() -> HleModule {
    HleModule {
        name: "xgameruntime",
        dlls: &["xgameruntime.dll"],
        exports: vec![
            hle_export!(XGameRuntimeInitialize),
            hle_export!(XGameRuntimeUninitialize),
            hle_export!(XSystemGetDeviceType),
        ],
    }
}
