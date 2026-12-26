//! Low-level PE32+ header offsets, constants, and byte readers.

pub const DOS_MAGIC: u16 = 0x5A4D; // "MZ"
pub const PE_SIGNATURE: u32 = 0x0000_4550; // "PE\0\0"
pub const OPT_MAGIC_PE32_PLUS: u16 = 0x020B;

pub const DOS_LFANEW_OFFSET: usize = 0x3C;

/// Offsets relative to the start of `IMAGE_FILE_HEADER` (after "PE\0\0").
pub const FILE_HEADER_SIZE: usize = 20;
pub const FILE_HEADER_MACHINE: usize = 0;
pub const FILE_HEADER_NUM_SECTIONS: usize = 2;
pub const FILE_HEADER_TIMESTAMP: usize = 4;
pub const FILE_HEADER_SIZE_OF_OPT_HEADER: usize = 16;
pub const FILE_HEADER_CHARACTERISTICS: usize = 18;

/// Offsets relative to the start of `IMAGE_OPTIONAL_HEADER64`.
pub const OPT_MAGIC: usize = 0;
pub const OPT_ADDRESS_OF_ENTRY_POINT: usize = 16;
pub const OPT_IMAGE_BASE: usize = 24;
pub const OPT_SECTION_ALIGNMENT: usize = 32;
pub const OPT_FILE_ALIGNMENT: usize = 36;
pub const OPT_SIZE_OF_IMAGE: usize = 56;
pub const OPT_SIZE_OF_HEADERS: usize = 60;
pub const OPT_CHECKSUM: usize = 64;
pub const OPT_SUBSYSTEM: usize = 68;
pub const OPT_DLL_CHARACTERISTICS: usize = 70;
pub const OPT_SIZE_OF_STACK_RESERVE: usize = 72;
pub const OPT_SIZE_OF_STACK_COMMIT: usize = 80;
pub const OPT_NUMBER_OF_RVA_AND_SIZES: usize = 108;
pub const OPT_DATA_DIRECTORIES: usize = 112;

pub const DATA_DIRECTORY_SIZE: usize = 8;
pub const SECTION_HEADER_SIZE: usize = 40;
pub const IMPORT_DESCRIPTOR_SIZE: usize = 20;
pub const DELAY_IMPORT_DESCRIPTOR_SIZE: usize = 32;

/// Offsets inside `IMAGE_TLS_DIRECTORY64`.
pub const TLS64_START_OF_RAW_DATA: usize = 0;
pub const TLS64_END_OF_RAW_DATA: usize = 8;
pub const TLS64_ADDRESS_OF_INDEX: usize = 16;
pub const TLS64_ADDRESS_OF_CALLBACKS: usize = 24;

pub mod dir {
    pub const EXPORT: usize = 0;
    pub const IMPORT: usize = 1;
    pub const RESOURCE: usize = 2;
    pub const EXCEPTION: usize = 3;
    pub const SECURITY: usize = 4;
    pub const BASERELOC: usize = 5;
    pub const DEBUG: usize = 6;
    pub const TLS: usize = 9;
    pub const LOAD_CONFIG: usize = 10;
    pub const BOUND_IMPORT: usize = 11;
    pub const IAT: usize = 12;
    pub const DELAY_IMPORT: usize = 13;
}

pub mod file_flags {
    pub const RELOCS_STRIPPED: u16 = 0x0001;
    pub const EXECUTABLE_IMAGE: u16 = 0x0002;
    pub const LARGE_ADDRESS_AWARE: u16 = 0x0020;
    pub const DLL: u16 = 0x2000;
}

pub mod dll_flags {
    pub const HIGH_ENTROPY_VA: u16 = 0x0020;
    pub const DYNAMIC_BASE: u16 = 0x0040;
    pub const FORCE_INTEGRITY: u16 = 0x0080;
    pub const NX_COMPAT: u16 = 0x0100;
}

pub mod section_flags {
    pub const MEM_EXECUTE: u32 = 0x2000_0000;
    pub const MEM_READ: u32 = 0x4000_0000;
    pub const MEM_WRITE: u32 = 0x8000_0000;
}

pub mod subsystem {
    pub const WINDOWS_GUI: u16 = 2;
    pub const WINDOWS_CUI: u16 = 3;
    pub const XBOX: u16 = 14;
    pub const XBOX_CODE_CATALOG: u16 = 17;
}

#[inline]
pub fn read_u16(data: &[u8], offset: usize) -> Option<u16> {
    let bytes: [u8; 2] = data.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

#[inline]
pub fn read_u32(data: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[inline]
pub fn read_u64(data: &[u8], offset: usize) -> Option<u64> {
    let bytes: [u8; 8] = data.get(offset..offset + 8)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

/// Returns the file offset of `IMAGE_FILE_HEADER` (immediately after `PE\0\0`).
pub fn file_header_offset(data: &[u8]) -> Option<usize> {
    if read_u16(data, 0)? != DOS_MAGIC {
        return None;
    }
    let pe_off = read_u32(data, DOS_LFANEW_OFFSET)? as usize;
    if read_u32(data, pe_off)? != PE_SIGNATURE {
        return None;
    }
    let fh = pe_off.checked_add(4)?;
    if fh.checked_add(FILE_HEADER_SIZE)? > data.len() {
        return None;
    }
    Some(fh)
}

/// Returns the file offset of `IMAGE_OPTIONAL_HEADER64`.
pub fn optional_header_offset(data: &[u8]) -> Option<usize> {
    let fh = file_header_offset(data)?;
    let opt = fh + FILE_HEADER_SIZE;
    let opt_size = read_u16(data, fh + FILE_HEADER_SIZE_OF_OPT_HEADER)? as usize;
    if opt_size < OPT_DATA_DIRECTORIES || opt.checked_add(opt_size)? > data.len() {
        return None;
    }
    if read_u16(data, opt + OPT_MAGIC)? != OPT_MAGIC_PE32_PLUS {
        return None;
    }
    Some(opt)
}

/// Returns the file offset of the `index`-th `IMAGE_DATA_DIRECTORY` entry.
pub fn data_directory_offset(data: &[u8], index: usize) -> Option<usize> {
    let opt = optional_header_offset(data)?;
    let count = read_u32(data, opt + OPT_NUMBER_OF_RVA_AND_SIZES)? as usize;
    if index >= count {
        return None;
    }
    let off = opt
        .checked_add(OPT_DATA_DIRECTORIES)?
        .checked_add(index.checked_mul(DATA_DIRECTORY_SIZE)?)?;
    if off.checked_add(DATA_DIRECTORY_SIZE)? > data.len() {
        return None;
    }
    Some(off)
}
