//! Transforms a Scarlett PE32+ binary into a Windows-loadable DLL image.
//!
//! By marking the copy as a DLL, clearing its entry point, pointing its import
//! table at the null terminator, and neutralizing TLS callbacks, we let the
//! Windows kernel loader (`LoadLibraryExW`) handle section mapping, base
//! relocations, SEH unwind table registration, and static TLS allocation
//! without executing any title code prematurely.

use scarlett_pe::layout::{
    self, DATA_DIRECTORY_SIZE, FILE_HEADER_CHARACTERISTICS, IMPORT_DESCRIPTOR_SIZE,
    OPT_ADDRESS_OF_ENTRY_POINT, OPT_CHECKSUM, OPT_DLL_CHARACTERISTICS, TLS64_ADDRESS_OF_CALLBACKS,
    dir, dll_flags, file_flags,
};
use scarlett_pe::{ImageInfo, PeError};

#[derive(Debug, thiserror::Error)]
pub enum PrepareError {
    #[error(transparent)]
    Pe(#[from] PeError),
    #[error("failed to patch PE header: {0}")]
    Patch(&'static str),
}

#[derive(Debug, Clone)]
pub struct PreparedImage {
    pub info: ImageInfo,
    pub bytes: Vec<u8>,
    pub fingerprint: u64,
}

impl PreparedImage {
    pub fn file_name(&self) -> String {
        format!("scarlett-img-{:016x}.dll", self.fingerprint)
    }
}

/// Computes a fast FNV-1a 64-bit fingerprint of the original image bytes.
fn fnv1a_64(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub fn prepare(original: &[u8]) -> Result<PreparedImage, PrepareError> {
    let info = ImageInfo::parse(original)?;
    let mut bytes = original.to_vec();

    let fh = layout::file_header_offset(&bytes).ok_or(PrepareError::Patch("no file header"))?;
    let opt =
        layout::optional_header_offset(&bytes).ok_or(PrepareError::Patch("no optional header"))?;

    // 1. Mark as DLL, zero entry point & checksum, drop FORCE_INTEGRITY.
    write_u16(
        &mut bytes,
        fh + FILE_HEADER_CHARACTERISTICS,
        info.characteristics | file_flags::DLL,
    )?;
    write_u32(&mut bytes, opt + OPT_ADDRESS_OF_ENTRY_POINT, 0)?;
    write_u32(&mut bytes, opt + OPT_CHECKSUM, 0)?;
    write_u16(
        &mut bytes,
        opt + OPT_DLL_CHARACTERISTICS,
        info.dll_characteristics & !dll_flags::FORCE_INTEGRITY,
    )?;

    // 2. Redirect import directory to its null terminator so Windows still
    //    assigns static TLS but does not attempt to load Xbox DLLs.
    if let Some(at) = layout::data_directory_offset(&bytes, dir::IMPORT) {
        let rva = layout::read_u32(&bytes, at).ok_or(PrepareError::Patch("no import RVA"))?;
        if rva != 0 {
            let term = u32::try_from(info.imports.len())
                .ok()
                .and_then(|n| n.checked_mul(IMPORT_DESCRIPTOR_SIZE as u32))
                .and_then(|off| rva.checked_add(off))
                .ok_or(PrepareError::Patch("import terminator overflow"))?;
            write_u32(&mut bytes, at, term)?;
            write_u32(&mut bytes, at + 4, IMPORT_DESCRIPTOR_SIZE as u32)?;
        }
    }
    if let Some(at) = layout::data_directory_offset(&bytes, dir::BOUND_IMPORT) {
        write_slice(&mut bytes, at, &[0u8; DATA_DIRECTORY_SIZE])?;
    }

    // 3. Clear TLS callbacks VA and neutralize its DIR64 base relocation so
    //    callbacks only execute when our runtime invokes them after IAT binding.
    if let Some(tls) = &info.tls {
        if tls.callbacks_va != 0 {
            let at = info
                .rva_to_file_offset(tls.directory_rva)
                .ok_or(PrepareError::Patch("TLS directory not file-backed"))?;
            write_u64(&mut bytes, at as usize + TLS64_ADDRESS_OF_CALLBACKS, 0)?;

            let field_rva = tls.directory_rva + TLS64_ADDRESS_OF_CALLBACKS as u32;
            for (reloc_off, target_rva) in find_dir64_relocations(&bytes, &info) {
                if target_rva == field_rva {
                    write_u16(&mut bytes, reloc_off, 0)?; // IMAGE_REL_BASED_ABSOLUTE
                }
            }
        }
    }

    Ok(PreparedImage {
        info,
        bytes,
        fingerprint: fnv1a_64(original),
    })
}

fn find_dir64_relocations(bytes: &[u8], info: &ImageInfo) -> Vec<(usize, u32)> {
    const IMAGE_REL_BASED_DIR64: u16 = 10;
    let mut out = Vec::new();
    let Some(dir_off) = layout::data_directory_offset(bytes, dir::BASERELOC) else {
        return out;
    };
    let (Some(rva), Some(size)) = (
        layout::read_u32(bytes, dir_off),
        layout::read_u32(bytes, dir_off + 4),
    ) else {
        return out;
    };
    let Some(start) = info.rva_to_file_offset(rva).filter(|_| size != 0) else {
        return out;
    };
    let (mut at, end) = (start as usize, start as usize + size as usize);
    while at + 8 <= end {
        let (Some(page), Some(block_size)) = (
            layout::read_u32(bytes, at),
            layout::read_u32(bytes, at + 4),
        ) else {
            break;
        };
        let block = block_size as usize;
        if block < 8 || at + block > end {
            break;
        }
        for entry_off in (at + 8..at + block).step_by(2) {
            let Some(val) = layout::read_u16(bytes, entry_off) else {
                break;
            };
            if (val >> 12) == IMAGE_REL_BASED_DIR64 {
                out.push((entry_off, page + u32::from(val & 0x0FFF)));
            }
        }
        at += block;
    }
    out
}

fn write_u16(buf: &mut [u8], at: usize, val: u16) -> Result<(), PrepareError> {
    write_slice(buf, at, &val.to_le_bytes())
}

fn write_u32(buf: &mut [u8], at: usize, val: u32) -> Result<(), PrepareError> {
    write_slice(buf, at, &val.to_le_bytes())
}

fn write_u64(buf: &mut [u8], at: usize, val: u64) -> Result<(), PrepareError> {
    write_slice(buf, at, &val.to_le_bytes())
}

fn write_slice(buf: &mut [u8], at: usize, src: &[u8]) -> Result<(), PrepareError> {
    buf.get_mut(at..at + src.len())
        .ok_or(PrepareError::Patch("header offset out of bounds"))?
        .copy_from_slice(src);
    Ok(())
}
