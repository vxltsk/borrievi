//! Initial Direct3D 12.X (`d3d12_xs.dll`) HLE stubs.

use crate::{HleModule, hle_export};

pub type HRESULT = i32;
const E_NOTIMPL: HRESULT = -2147467263i32; // 0x80004001

extern "system" fn D3D12CreateDevice(
    _adapter: *mut core::ffi::c_void,
    _min_feature_level: u32,
    _riid: *const core::ffi::c_void,
    _out_device: *mut *mut core::ffi::c_void,
) -> HRESULT {
    tracing::warn!("HLE: D3D12CreateDevice (d3d12_xs.dll) not yet implemented");
    E_NOTIMPL
}

pub fn module() -> HleModule {
    HleModule {
        name: "d3d12x",
        dlls: &["d3d12_xs.dll", "d3d12_x.dll"],
        exports: vec![hle_export!(D3D12CreateDevice)],
    }
}
