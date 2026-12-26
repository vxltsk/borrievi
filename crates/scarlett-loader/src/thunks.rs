//! Dynamic x86-64 thunk emitter for unimplemented imports.

use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Result, bail};
use windows_sys::Win32::System::Diagnostics::Debug::{
    DebugBreak, FlushInstructionCache, IsDebuggerPresent,
};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_READWRITE, VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const THUNK_SIZE: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UnimplementedPolicy {
    #[default]
    Trap,
    ReturnZero,
}

#[derive(Debug)]
pub struct ImportSite {
    pub dll: String,
    pub symbol: String,
    pub policy: UnimplementedPolicy,
    pub calls: AtomicU64,
}

extern "system" fn unimplemented_handler(site: &'static ImportSite) -> u64 {
    let prev = site.calls.fetch_add(1, Ordering::Relaxed);
    match site.policy {
        UnimplementedPolicy::ReturnZero => {
            if prev == 0 {
                tracing::warn!(
                    dll = %site.dll,
                    symbol = %site.symbol,
                    "unimplemented import called -> returning 0"
                );
            }
            0
        }
        UnimplementedPolicy::Trap => {
            tracing::error!(
                dll = %site.dll,
                symbol = %site.symbol,
                "unimplemented import called -> trapping"
            );
            unsafe {
                if IsDebuggerPresent() != 0 {
                    DebugBreak();
                }
            }
            std::process::abort();
        }
    }
}

pub(crate) struct ThunkBlock {
    base: *mut u8,
    len: usize,
    used: usize,
}

impl ThunkBlock {
    pub(crate) fn new(count: usize) -> Result<Self> {
        let len = (count.max(1) * THUNK_SIZE).next_multiple_of(4096);
        let base = unsafe {
            VirtualAlloc(
                std::ptr::null(),
                len,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            )
        } as *mut u8;
        if base.is_null() {
            bail!(
                "VirtualAlloc for import thunks failed: {}",
                std::io::Error::last_os_error()
            );
        }
        Ok(Self { base, len, used: 0 })
    }

    /// Emits:
    ///   mov rcx, <site>       ; 48 B9 imm64
    ///   mov rax, <handler>    ; 48 B8 imm64
    ///   jmp rax               ; FF E0
    pub(crate) fn emit(&mut self, site: &'static ImportSite) -> Result<usize> {
        if self.used + THUNK_SIZE > self.len {
            bail!("thunk block exhausted");
        }
        let mut code = [0xCCu8; THUNK_SIZE];
        code[0..2].copy_from_slice(&[0x48, 0xB9]);
        code[2..10].copy_from_slice(&(site as *const ImportSite as u64).to_le_bytes());
        code[10..12].copy_from_slice(&[0x48, 0xB8]);
        let handler: extern "system" fn(&'static ImportSite) -> u64 = unimplemented_handler;
        code[12..20].copy_from_slice(&(handler as *const () as u64).to_le_bytes());
        code[20..22].copy_from_slice(&[0xFF, 0xE0]);

        let at = unsafe {
            let dst = self.base.add(self.used);
            std::ptr::copy_nonoverlapping(code.as_ptr(), dst, THUNK_SIZE);
            dst
        };
        self.used += THUNK_SIZE;
        Ok(at as usize)
    }

    pub(crate) fn seal(self) -> Result<()> {
        let mut old = 0u32;
        let ok = unsafe { VirtualProtect(self.base.cast(), self.len, PAGE_EXECUTE_READ, &mut old) };
        if ok == 0 {
            bail!(
                "VirtualProtect(RX) for import thunks failed: {}",
                std::io::Error::last_os_error()
            );
        }
        unsafe { FlushInstructionCache(GetCurrentProcess(), self.base.cast(), self.len) };
        Ok(())
    }
}
