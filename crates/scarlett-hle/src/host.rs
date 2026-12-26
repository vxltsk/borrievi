//! Allow-listed Windows System32 pass-through resolver for standard Win32/CRT APIs.

use std::collections::HashMap;
use std::ffi::CString;
use std::sync::{LazyLock, Mutex};

use scarlett_pe::ImportSymbol;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExA,
};

#[derive(Debug, Clone)]
pub struct HostPolicy {
    pub allow: Vec<String>,
}

impl Default for HostPolicy {
    fn default() -> Self {
        let allow = [
            "api-ms-win-core-*",
            "api-ms-win-eventing-*",
            "api-ms-win-security-*",
            "api-ms-win-crt-*",
            "api-ms-win-shcore-*",
            "ext-ms-win-rtcore-ntuser-*",
            "kernel32.dll",
            "kernelbase.dll",
            "ntdll.dll",
            "ucrtbase.dll",
            "vcruntime140*",
            "msvcp140*",
            "msvcp_win.dll",
            "ws2_32.dll",
            "bcrypt.dll",
            "crypt32.dll",
            "ncrypt.dll",
            "winhttp.dll",
            "sspicli.dll",
            "cabinet.dll",
            "avrt.dll",
            "ole32.dll",
            "advapi32.dll",
            "iphlpapi.dll",
            "dbghelp.dll",
            "xaudio2_9.dll",
            "mfplat.dll",
            "mfreadwrite.dll",
        ];
        Self {
            allow: allow.into_iter().map(String::from).collect(),
        }
    }
}

impl HostPolicy {
    pub fn none() -> Self {
        Self { allow: Vec::new() }
    }

    pub fn allows(&self, dll: &str) -> bool {
        let lower = dll.to_ascii_lowercase();
        self.allow.iter().any(|pat| match pat.strip_suffix('*') {
            Some(prefix) => lower.starts_with(prefix),
            None => lower == *pat,
        })
    }

    pub fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Option<usize> {
        if !self.allows(dll) {
            return None;
        }
        resolve_system32(dll, symbol)
    }
}

static MODULES: LazyLock<Mutex<HashMap<String, usize>>> = LazyLock::new(Default::default);

fn resolve_system32(dll: &str, symbol: &ImportSymbol) -> Option<usize> {
    let module = load_system32(dll)?;
    let proc = match symbol {
        ImportSymbol::Name { name, .. } => {
            let cname = CString::new(name.as_str()).ok()?;
            unsafe { GetProcAddress(module as _, cname.as_ptr().cast()) }
        }
        ImportSymbol::Ordinal(o) => {
            unsafe { GetProcAddress(module as _, *o as usize as *const u8) }
        }
    };
    proc.map(|f| f as usize)
}

fn load_system32(dll: &str) -> Option<usize> {
    let key = dll.to_ascii_lowercase();
    let mut map = MODULES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&h) = map.get(&key) {
        return Some(h);
    }
    let cname = CString::new(key.as_str()).ok()?;
    let handle = unsafe {
        LoadLibraryExA(
            cname.as_ptr().cast(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    } as usize;
    if handle != 0 {
        map.insert(key, handle);
        Some(handle)
    } else {
        None
    }
}
