//! Complete PE32+ image parser implemented from scratch.

use crate::layout::{
    self, DATA_DIRECTORY_SIZE, DELAY_IMPORT_DESCRIPTOR_SIZE, FILE_HEADER_CHARACTERISTICS,
    FILE_HEADER_MACHINE, FILE_HEADER_NUM_SECTIONS, FILE_HEADER_SIZE_OF_OPT_HEADER,
    FILE_HEADER_TIMESTAMP, IMPORT_DESCRIPTOR_SIZE, OPT_ADDRESS_OF_ENTRY_POINT, OPT_DATA_DIRECTORIES,
    OPT_DLL_CHARACTERISTICS, OPT_IMAGE_BASE, OPT_NUMBER_OF_RVA_AND_SIZES, OPT_SIZE_OF_IMAGE,
    OPT_SIZE_OF_STACK_COMMIT, OPT_SIZE_OF_STACK_RESERVE, OPT_SUBSYSTEM, SECTION_HEADER_SIZE,
    TLS64_ADDRESS_OF_CALLBACKS, dir, file_flags, read_u16, read_u32, read_u64, subsystem,
};
use crate::{MACHINE_AMD64, PeError};

const MAX_TLS_CALLBACKS: usize = 1024;
const IMAGE_ORDINAL_FLAG64: u64 = 1 << 63;
const IMAGE_DEBUG_TYPE_CODEVIEW: u32 = 2;
const CODEVIEW_RSDS_SIGNATURE: &[u8; 4] = b"RSDS";

#[derive(Debug, Clone)]
pub struct ImageInfo {
    pub machine: u16,
    pub characteristics: u16,
    pub timestamp: u32,
    pub subsystem: u16,
    pub dll_characteristics: u16,
    pub image_base: u64,
    pub size_of_image: u32,
    pub entry_rva: u32,
    pub stack_reserve: u64,
    pub stack_commit: u64,
    pub sections: Vec<SectionInfo>,
    pub imports: Vec<ImportModule>,
    pub delay_imports: Vec<ImportModule>,
    pub exports: Vec<ExportInfo>,
    pub tls: Option<TlsInfo>,
    pub has_relocations: bool,
    pub has_exception_table: bool,
    pub has_load_config: bool,
    pub codeview: Option<CodeViewInfo>,
}

#[derive(Debug, Clone)]
pub struct SectionInfo {
    pub name: String,
    pub rva: u32,
    pub virtual_size: u32,
    pub file_offset: u32,
    pub file_size: u32,
    pub characteristics: u32,
}

#[derive(Debug, Clone)]
pub struct ImportModule {
    pub dll: String,
    pub entries: Vec<ImportEntry>,
}

#[derive(Debug, Clone)]
pub struct ImportEntry {
    pub symbol: ImportSymbol,
    pub iat_slot_rva: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImportSymbol {
    Name { hint: u16, name: String },
    Ordinal(u16),
}

impl std::fmt::Display for ImportSymbol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportSymbol::Name { name, .. } => f.write_str(name),
            ImportSymbol::Ordinal(o) => write!(f, "#{o}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportInfo {
    pub name: Option<String>,
    pub ordinal: u16,
    pub rva: Option<u32>,
    pub forward: Option<String>,
}

#[derive(Debug, Clone)]
pub struct TlsInfo {
    pub directory_rva: u32,
    pub callbacks_va: u64,
    pub callback_rvas: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct CodeViewInfo {
    pub pdb_path: String,
    pub guid: [u8; 16],
    pub age: u32,
}

impl CodeViewInfo {
    pub fn symbol_key(&self) -> String {
        let g = &self.guid;
        let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
        let d2 = u16::from_le_bytes([g[4], g[5]]);
        let d3 = u16::from_le_bytes([g[6], g[7]]);
        let mut s = format!("{d1:08X}{d2:04X}{d3:04X}");
        for b in &g[8..] {
            s.push_str(&format!("{b:02X}"));
        }
        s.push_str(&format!("{:X}", self.age));
        s
    }
}

#[derive(Debug, Clone, Copy)]
struct DataDir {
    rva: u32,
    size: u32,
}

impl DataDir {
    fn is_present(self) -> bool {
        self.rva != 0 && self.size != 0
    }
}

impl ImageInfo {
    /// Parses a complete PE32+ (AMD64) binary from raw file bytes.
    pub fn parse(data: &[u8]) -> Result<Self, PeError> {
        let fh = layout::file_header_offset(data)
            .ok_or(PeError::Invalid("missing or invalid DOS/PE signature"))?;
        let opt = layout::optional_header_offset(data)
            .ok_or(PeError::Unsupported("not a valid PE32+ (64-bit) image".into()))?;

        let machine = read_u16(data, fh + FILE_HEADER_MACHINE)
            .ok_or(PeError::Truncated("file header machine"))?;
        if machine != MACHINE_AMD64 {
            return Err(PeError::Unsupported(format!(
                "machine 0x{machine:04x} is not AMD64 (0x8664)"
            )));
        }

        let num_sections = read_u16(data, fh + FILE_HEADER_NUM_SECTIONS)
            .ok_or(PeError::Truncated("number of sections"))? as usize;
        let timestamp = read_u32(data, fh + FILE_HEADER_TIMESTAMP)
            .ok_or(PeError::Truncated("timestamp"))?;
        let opt_size = read_u16(data, fh + FILE_HEADER_SIZE_OF_OPT_HEADER)
            .ok_or(PeError::Truncated("size of optional header"))? as usize;
        let characteristics = read_u16(data, fh + FILE_HEADER_CHARACTERISTICS)
            .ok_or(PeError::Truncated("file characteristics"))?;

        let entry_rva = read_u32(data, opt + OPT_ADDRESS_OF_ENTRY_POINT)
            .ok_or(PeError::Truncated("entry point"))?;
        let image_base =
            read_u64(data, opt + OPT_IMAGE_BASE).ok_or(PeError::Truncated("image base"))?;
        let size_of_image = read_u32(data, opt + OPT_SIZE_OF_IMAGE)
            .ok_or(PeError::Truncated("size of image"))?;
        let subsystem_val =
            read_u16(data, opt + OPT_SUBSYSTEM).ok_or(PeError::Truncated("subsystem"))?;
        let dll_characteristics = read_u16(data, opt + OPT_DLL_CHARACTERISTICS)
            .ok_or(PeError::Truncated("dll characteristics"))?;
        let stack_reserve = read_u64(data, opt + OPT_SIZE_OF_STACK_RESERVE)
            .ok_or(PeError::Truncated("stack reserve"))?;
        let stack_commit = read_u64(data, opt + OPT_SIZE_OF_STACK_COMMIT)
            .ok_or(PeError::Truncated("stack commit"))?;
        let num_dirs = read_u32(data, opt + OPT_NUMBER_OF_RVA_AND_SIZES)
            .ok_or(PeError::Truncated("data directory count"))? as usize;

        let mut dirs = Vec::with_capacity(num_dirs.min(16));
        for i in 0..num_dirs.min(16) {
            let off = opt + OPT_DATA_DIRECTORIES + i * DATA_DIRECTORY_SIZE;
            let rva = read_u32(data, off).unwrap_or(0);
            let size = read_u32(data, off + 4).unwrap_or(0);
            dirs.push(DataDir { rva, size });
        }
        let get_dir = |idx: usize| dirs.get(idx).copied().unwrap_or(DataDir { rva: 0, size: 0 });

        // Parse sections
        let sec_table_off = opt
            .checked_add(opt_size)
            .ok_or(PeError::Truncated("section table offset overflow"))?;
        let mut sections = Vec::with_capacity(num_sections);
        for i in 0..num_sections {
            let off = sec_table_off + i * SECTION_HEADER_SIZE;
            let raw_name = data
                .get(off..off + 8)
                .ok_or(PeError::Truncated("section header"))?;
            let end = raw_name.iter().position(|&b| b == 0).unwrap_or(8);
            let name = String::from_utf8_lossy(&raw_name[..end]).into_owned();
            sections.push(SectionInfo {
                name,
                virtual_size: read_u32(data, off + 8).ok_or(PeError::Truncated("sec vsize"))?,
                rva: read_u32(data, off + 12).ok_or(PeError::Truncated("sec rva"))?,
                file_size: read_u32(data, off + 16).ok_or(PeError::Truncated("sec fsize"))?,
                file_offset: read_u32(data, off + 20).ok_or(PeError::Truncated("sec foff"))?,
                characteristics: read_u32(data, off + 36)
                    .ok_or(PeError::Truncated("sec chars"))?,
            });
        }

        let imports = parse_imports(data, &sections, get_dir(dir::IMPORT), size_of_image)?;
        let delay_imports = parse_delay_imports(
            data,
            &sections,
            get_dir(dir::DELAY_IMPORT),
            image_base,
            size_of_image,
        )?;
        let exports = parse_exports(data, &sections, get_dir(dir::EXPORT))?;
        let tls = parse_tls(data, &sections, get_dir(dir::TLS), image_base)?;
        let codeview = parse_codeview(data, &sections, get_dir(dir::DEBUG));

        Ok(ImageInfo {
            machine,
            characteristics,
            timestamp,
            subsystem: subsystem_val,
            dll_characteristics,
            image_base,
            size_of_image,
            entry_rva,
            stack_reserve,
            stack_commit,
            sections,
            imports,
            delay_imports,
            exports,
            tls,
            has_relocations: get_dir(dir::BASERELOC).is_present()
                && (characteristics & file_flags::RELOCS_STRIPPED == 0),
            has_exception_table: get_dir(dir::EXCEPTION).is_present(),
            has_load_config: get_dir(dir::LOAD_CONFIG).is_present(),
            codeview,
        })
    }

    pub fn is_dll(&self) -> bool {
        self.characteristics & file_flags::DLL != 0
    }

    pub fn rva_to_file_offset(&self, rva: u32) -> Option<u32> {
        rva_to_offset(&self.sections, rva)
    }

    pub fn import_count(&self) -> usize {
        self.imports.iter().map(|m| m.entries.len()).sum()
    }

    pub fn delay_import_count(&self) -> usize {
        self.delay_imports.iter().map(|m| m.entries.len()).sum()
    }

    pub fn subsystem_name(&self) -> &'static str {
        match self.subsystem {
            subsystem::WINDOWS_GUI => "windows-gui",
            subsystem::WINDOWS_CUI => "windows-cui",
            subsystem::XBOX => "xbox",
            subsystem::XBOX_CODE_CATALOG => "xbox-code-catalog",
            _ => "other",
        }
    }
}

fn rva_to_offset(sections: &[SectionInfo], rva: u32) -> Option<u32> {
    sections.iter().find_map(|s| {
        let delta = rva.checked_sub(s.rva)?;
        let backed = match s.virtual_size {
            0 => s.file_size,
            vs => vs.min(s.file_size),
        };
        (delta < backed).then(|| s.file_offset.checked_add(delta))?
    })
}

fn read_cstr_at_rva(data: &[u8], sections: &[SectionInfo], rva: u32) -> Result<String, PeError> {
    let off = rva_to_offset(sections, rva)
        .ok_or_else(|| PeError::Malformed(format!("RVA {rva:#x} is not file-backed")))?
        as usize;
    let tail = data
        .get(off..)
        .ok_or(PeError::Truncated("cstr start out of bounds"))?;
    let len = tail
        .iter()
        .position(|&b| b == 0)
        .ok_or(PeError::Malformed("unterminated C string in PE".into()))?;
    Ok(String::from_utf8_lossy(&tail[..len]).into_owned())
}

fn parse_thunk_list(
    data: &[u8],
    sections: &[SectionInfo],
    int_rva: u32,
    iat_rva: u32,
    size_of_image: u32,
) -> Result<Vec<ImportEntry>, PeError> {
    let mut entries = Vec::new();
    let Some(mut cur_off) = rva_to_offset(sections, int_rva).map(|o| o as usize) else {
        return Err(PeError::Malformed(format!(
            "import thunk table at RVA {int_rva:#x} is not file-backed"
        )));
    };

    loop {
        let val = read_u64(data, cur_off).ok_or(PeError::Truncated("import thunk64"))?;
        if val == 0 {
            break;
        }
        let iat_slot_rva = u32::try_from(entries.len() * 8)
            .ok()
            .and_then(|d| iat_rva.checked_add(d))
            .filter(|&rva| rva.checked_add(8).is_some_and(|end| end <= size_of_image))
            .ok_or_else(|| {
                PeError::Malformed(format!("IAT slot at {iat_rva:#x} runs outside image"))
            })?;

        let symbol = if val & IMAGE_ORDINAL_FLAG64 != 0 {
            ImportSymbol::Ordinal((val & 0xFFFF) as u16)
        } else {
            let ibn_rva = (val & 0x7FFF_FFFF) as u32;
            let ibn_off = rva_to_offset(sections, ibn_rva).ok_or_else(|| {
                PeError::Malformed(format!("IMAGE_IMPORT_BY_NAME at {ibn_rva:#x} unmapped"))
            })? as usize;
            let hint = read_u16(data, ibn_off).ok_or(PeError::Truncated("import hint"))?;
            let tail = data
                .get(ibn_off + 2..)
                .ok_or(PeError::Truncated("import name"))?;
            let len = tail
                .iter()
                .position(|&b| b == 0)
                .ok_or(PeError::Malformed("unterminated import name".into()))?;
            let name = String::from_utf8_lossy(&tail[..len]).into_owned();
            ImportSymbol::Name { hint, name }
        };

        entries.push(ImportEntry {
            symbol,
            iat_slot_rva,
        });
        cur_off += 8;
    }

    Ok(entries)
}

fn parse_imports(
    data: &[u8],
    sections: &[SectionInfo],
    import_dir: DataDir,
    size_of_image: u32,
) -> Result<Vec<ImportModule>, PeError> {
    if !import_dir.is_present() {
        return Ok(Vec::new());
    }
    let mut off = rva_to_offset(sections, import_dir.rva)
        .ok_or_else(|| PeError::Malformed("import directory not file-backed".into()))?
        as usize;

    let mut modules = Vec::new();
    loop {
        let orig_first_thunk =
            read_u32(data, off).ok_or(PeError::Truncated("import desc orig_first_thunk"))?;
        let name_rva = read_u32(data, off + 12).ok_or(PeError::Truncated("import desc name"))?;
        let first_thunk =
            read_u32(data, off + 16).ok_or(PeError::Truncated("import desc first_thunk"))?;

        if orig_first_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            break;
        }
        let int_rva = if orig_first_thunk != 0 {
            orig_first_thunk
        } else {
            first_thunk
        };
        let dll = read_cstr_at_rva(data, sections, name_rva)?;
        let entries = parse_thunk_list(data, sections, int_rva, first_thunk, size_of_image)?;
        modules.push(ImportModule { dll, entries });
        off += IMPORT_DESCRIPTOR_SIZE;
    }
    Ok(modules)
}

fn parse_delay_imports(
    data: &[u8],
    sections: &[SectionInfo],
    delay_dir: DataDir,
    image_base: u64,
    size_of_image: u32,
) -> Result<Vec<ImportModule>, PeError> {
    if !delay_dir.is_present() {
        return Ok(Vec::new());
    }
    let mut off = rva_to_offset(sections, delay_dir.rva)
        .ok_or_else(|| PeError::Malformed("delay import directory not file-backed".into()))?
        as usize;

    let mut modules = Vec::new();
    loop {
        let attrs = read_u32(data, off).ok_or(PeError::Truncated("delay desc attrs"))?;
        let dll_name = read_u32(data, off + 4).ok_or(PeError::Truncated("delay desc dll_name"))?;
        let iat = read_u32(data, off + 12).ok_or(PeError::Truncated("delay desc iat"))?;
        let int = read_u32(data, off + 16).ok_or(PeError::Truncated("delay desc int"))?;

        if attrs == 0 && dll_name == 0 && iat == 0 && int == 0 {
            break;
        }
        // Bit 0 of attributes == 1 means RVA-based (standard for PE32+).
        let to_rva = |val: u32| -> u32 {
            if attrs & 1 != 0 {
                val
            } else {
                (val as u64).saturating_sub(image_base) as u32
            }
        };
        let dll = read_cstr_at_rva(data, sections, to_rva(dll_name))?;
        let entries = parse_thunk_list(data, sections, to_rva(int), to_rva(iat), size_of_image)?;
        modules.push(ImportModule { dll, entries });
        off += DELAY_IMPORT_DESCRIPTOR_SIZE;
    }
    Ok(modules)
}

fn parse_exports(
    data: &[u8],
    sections: &[SectionInfo],
    export_dir: DataDir,
) -> Result<Vec<ExportInfo>, PeError> {
    if !export_dir.is_present() {
        return Ok(Vec::new());
    }
    let Some(off) = rva_to_offset(sections, export_dir.rva).map(|o| o as usize) else {
        return Ok(Vec::new());
    };
    let ordinal_base = read_u32(data, off + 16).ok_or(PeError::Truncated("export base"))?;
    let num_funcs = read_u32(data, off + 20).ok_or(PeError::Truncated("export num_funcs"))? as usize;
    let num_names = read_u32(data, off + 24).ok_or(PeError::Truncated("export num_names"))? as usize;
    let addr_rva = read_u32(data, off + 28).ok_or(PeError::Truncated("export addr_rva"))?;
    let names_rva = read_u32(data, off + 32).ok_or(PeError::Truncated("export names_rva"))?;
    let ords_rva = read_u32(data, off + 36).ok_or(PeError::Truncated("export ords_rva"))?;

    let addr_off = rva_to_offset(sections, addr_rva)
        .ok_or_else(|| PeError::Malformed("export address table unmapped".into()))?
        as usize;

    // Map function index -> optional name
    let mut names_by_idx: Vec<Option<String>> = vec![None; num_funcs];
    if num_names > 0 {
        if let (Some(n_off), Some(o_off)) = (
            rva_to_offset(sections, names_rva).map(|o| o as usize),
            rva_to_offset(sections, ords_rva).map(|o| o as usize),
        ) {
            for i in 0..num_names {
                let name_rva = read_u32(data, n_off + i * 4).unwrap_or(0);
                let func_idx = read_u16(data, o_off + i * 2).unwrap_or(u16::MAX) as usize;
                if func_idx < num_funcs {
                    if let Ok(name) = read_cstr_at_rva(data, sections, name_rva) {
                        names_by_idx[func_idx] = Some(name);
                    }
                }
            }
        }
    }

    let dir_start = export_dir.rva;
    let dir_end = export_dir.rva.saturating_add(export_dir.size);
    let mut exports = Vec::with_capacity(num_funcs);
    for (idx, name) in names_by_idx.into_iter().enumerate() {
        let func_rva = read_u32(data, addr_off + idx * 4).unwrap_or(0);
        if func_rva == 0 {
            continue;
        }
        let ordinal = (ordinal_base + idx as u32) as u16;
        if func_rva >= dir_start && func_rva < dir_end {
            let forward = read_cstr_at_rva(data, sections, func_rva).ok();
            exports.push(ExportInfo {
                name,
                ordinal,
                rva: None,
                forward,
            });
        } else {
            exports.push(ExportInfo {
                name,
                ordinal,
                rva: Some(func_rva),
                forward: None,
            });
        }
    }
    Ok(exports)
}

fn parse_tls(
    data: &[u8],
    sections: &[SectionInfo],
    tls_dir: DataDir,
    image_base: u64,
) -> Result<Option<TlsInfo>, PeError> {
    if !tls_dir.is_present() {
        return Ok(None);
    }
    let off = rva_to_offset(sections, tls_dir.rva)
        .ok_or_else(|| PeError::Malformed("TLS directory not file-backed".into()))?
        as usize;
    let callbacks_va = read_u64(data, off + TLS64_ADDRESS_OF_CALLBACKS)
        .ok_or(PeError::Truncated("TLS callbacks VA"))?;

    let mut callback_rvas = Vec::new();
    if callbacks_va != 0 {
        let cb_rva = u32::try_from(callbacks_va.saturating_sub(image_base))
            .map_err(|_| PeError::Malformed("TLS callbacks VA outside 4GiB RVA range".into()))?;
        if let Some(mut cb_off) = rva_to_offset(sections, cb_rva).map(|o| o as usize) {
            for _ in 0..MAX_TLS_CALLBACKS {
                let va = read_u64(data, cb_off).unwrap_or(0);
                if va == 0 {
                    break;
                }
                if let Some(rva) = va.checked_sub(image_base).and_then(|d| u32::try_from(d).ok()) {
                    callback_rvas.push(rva);
                }
                cb_off += 8;
            }
        }
    }

    Ok(Some(TlsInfo {
        directory_rva: tls_dir.rva,
        callbacks_va,
        callback_rvas,
    }))
}

fn parse_codeview(data: &[u8], sections: &[SectionInfo], debug_dir: DataDir) -> Option<CodeViewInfo> {
    if !debug_dir.is_present() {
        return None;
    }
    let base_off = rva_to_offset(sections, debug_dir.rva)? as usize;
    let count = (debug_dir.size as usize) / 28;
    for i in 0..count {
        let entry = base_off + i * 28;
        let debug_type = read_u32(data, entry + 12)?;
        if debug_type != IMAGE_DEBUG_TYPE_CODEVIEW {
            continue;
        }
        let size_of_data = read_u32(data, entry + 16)? as usize;
        let ptr_raw = read_u32(data, entry + 24)? as usize;
        let raw = data.get(ptr_raw..ptr_raw + size_of_data)?;
        if raw.len() >= 25 && &raw[0..4] == CODEVIEW_RSDS_SIGNATURE {
            let mut guid = [0u8; 16];
            guid.copy_from_slice(&raw[4..20]);
            let age = u32::from_le_bytes([raw[20], raw[21], raw[22], raw[23]]);
            let path_bytes = &raw[24..];
            let end = path_bytes
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(path_bytes.len());
            let pdb_path = String::from_utf8_lossy(&path_bytes[..end]).into_owned();
            return Some(CodeViewInfo {
                pdb_path,
                guid,
                age,
            });
        }
    }
    None
}
