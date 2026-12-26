//! Static TLS redirection for executables loaded as DLLs.
//!
//! Executables assume TLS index 0 and emit `mov r64, gs:[0x58]` followed by
//! `[r64]`. When loaded as a DLL, Windows assigns a non-zero TLS index. We
//! patch each `mov r64, gs:[0x58]` to call a nearby register-preserving thunk
//! returning `&tls_array[index]`, and zero `_tls_index`.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Result, bail};
use scarlett_pe::ImageInfo;
use scarlett_pe::layout::{TLS64_ADDRESS_OF_INDEX, section_flags};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE,
    VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const LOAD_LEN: usize = 9;
const THUNK_SIZE: usize = 32;

static TITLE_TLS_INDEX: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn title_tls_index() -> Option<u32> {
    let idx = TITLE_TLS_INDEX.load(Ordering::Relaxed);
    (idx != u32::MAX).then_some(idx)
}

/// # Safety
/// `base` must point to the freshly mapped image described by `info`, before any title code runs.
pub(crate) unsafe fn redirect(base: usize, info: &ImageInfo) -> Result<usize> {
    let Some(tls) = &info.tls else {
        return Ok(0);
    };
    let index_ptr = unsafe {
        ((base + tls.directory_rva as usize + TLS64_ADDRESS_OF_INDEX) as *const usize).read()
    } as *mut u32;
    let index = unsafe { index_ptr.read() };
    TITLE_TLS_INDEX.store(index, Ordering::Relaxed);
    if index == 0 {
        return Ok(0);
    }

    let thunk_page = alloc_near(base, info.size_of_image as usize, 4096)?;
    let thunks = emit_tls_thunks(thunk_page, index)?;
    let mut patched = 0usize;

    for sec in info
        .sections
        .iter()
        .filter(|s| s.characteristics & section_flags::MEM_EXECUTE != 0)
    {
        let start = base + sec.rva as usize;
        let len = sec.virtual_size as usize;
        let mut old = 0u32;
        if unsafe { VirtualProtect(start as _, len, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
            bail!(
                "VirtualProtect(RWX) on code section {} failed: {}",
                sec.name,
                std::io::Error::last_os_error()
            );
        }
        let code = unsafe { std::slice::from_raw_parts_mut(start as *mut u8, len) };
        patched += patch_tls_loads(code, start, thunks);
        unsafe {
            VirtualProtect(start as _, len, old, &mut old);
            FlushInstructionCache(GetCurrentProcess(), start as _, len);
        }
    }

    unsafe { index_ptr.write(0) };
    tracing::info!(tls_index = index, patched, "redirected static TLS loads");
    Ok(patched)
}

fn patch_tls_loads(code: &mut [u8], base_addr: usize, thunks: usize) -> usize {
    let mut count = 0;
    let mut i = 0;
    while i + LOAD_LEN <= code.len() {
        let c = &code[i..i + LOAD_LEN];
        let rex = c[1];
        let reg = usize::from((c[3] >> 3) & 7) | if rex & 4 != 0 { 8 } else { 0 };
        if c[0] == 0x65
            && (rex == 0x48 || rex == 0x4C)
            && c[2] == 0x8B
            && (c[3] & 0xC7) == 0x04
            && c[4..] == [0x25, 0x58, 0, 0, 0]
            && reg != 4
        {
            let rel = (thunks + reg * THUNK_SIZE) as i64 - (base_addr + i + 5) as i64;
            code[i] = 0xE8;
            code[i + 1..i + 5].copy_from_slice(&(rel as i32).to_le_bytes());
            code[i + 5..i + 9].copy_from_slice(&[0x0F, 0x1F, 0x40, 0x00]); // 4-byte NOP
            count += 1;
            i += LOAD_LEN;
        } else {
            i += 1;
        }
    }
    count
}

fn emit_tls_thunks(block: *mut u8, index: u32) -> Result<usize> {
    let disp = (index * 8).to_le_bytes();
    for reg in 0..16u8 {
        let (r, low) = (reg >> 3, reg & 7);
        let mut code = vec![0x65, 0x48 | (r << 2), 0x8B, (low << 3) | 4, 0x25, 0x58, 0, 0, 0];
        code.extend([0x48 | (r << 2) | r, 0x8D, 0x80 | (low << 3) | low]);
        if low == 4 {
            code.push(0x24);
        }
        code.extend(disp);
        code.push(0xC3);
        unsafe {
            std::ptr::copy_nonoverlapping(
                code.as_ptr(),
                block.add(usize::from(reg) * THUNK_SIZE),
                code.len(),
            );
        }
    }
    let mut old = 0u32;
    if unsafe { VirtualProtect(block.cast(), 4096, PAGE_EXECUTE_READ, &mut old) } == 0 {
        bail!(
            "VirtualProtect(RX) for TLS thunks failed: {}",
            std::io::Error::last_os_error()
        );
    }
    Ok(block as usize)
}

fn alloc_near(base: usize, size: usize, len: usize) -> Result<*mut u8> {
    const GRANULE: usize = 0x1_0000;
    if size >= (1 << 30) {
        bail!("image too large for rel32-reachable thunk allocation");
    }
    let above = (base + size).next_multiple_of(GRANULE);
    for k in 0..(1usize << 14) {
        for hint in [
            base.checked_sub(len.next_multiple_of(GRANULE) + k * GRANULE),
            Some(above + k * GRANULE),
        ] {
            let Some(addr) = hint else { continue };
            let ptr = unsafe {
                VirtualAlloc(
                    addr as *const c_void,
                    len,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                )
            };
            if !ptr.is_null() {
                return Ok(ptr.cast());
            }
        }
    }
    bail!("could not allocate rel32-reachable memory near mapped image")
}
