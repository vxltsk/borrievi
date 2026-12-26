//! Maps prepared Scarlett images into the Windows process and binds IAT slots.

use std::collections::HashSet;
use std::ffi::CString;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;

use anyhow::{Context, Result, bail};
use scarlett_pe::{ImageInfo, ImportSymbol};
use windows_sys::Win32::Foundation::{FreeLibrary, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW};
use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

use crate::prepare::{PreparedImage, prepare};
use crate::thunks::{ImportSite, ThunkBlock, UnimplementedPolicy};
use crate::{DLL_PROCESS_ATTACH, ImportResolver, Provenance, Resolution};

#[derive(Debug, Clone)]
pub struct LoadedImage {
    module: HMODULE,
    path: PathBuf,
    info: ImageInfo,
    tls_patched: usize,
}

unsafe impl Send for LoadedImage {}
unsafe impl Sync for LoadedImage {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingImport {
    pub dll: String,
    pub symbol: String,
}

#[derive(Debug, Default, Clone)]
pub struct BindReport {
    pub hle: usize,
    pub host: usize,
    pub title: usize,
    pub missing: Vec<MissingImport>,
}

pub fn load(prepared: &PreparedImage, cache_dir: &Path) -> Result<LoadedImage> {
    std::fs::create_dir_all(cache_dir)
        .with_context(|| format!("creating cache dir {}", cache_dir.display()))?;
    let path = cache_dir.join(prepared.file_name());
    if std::fs::metadata(&path)
        .map(|m| m.len() as usize != prepared.bytes.len())
        .unwrap_or(true)
    {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, &prepared.bytes)
            .with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, &path)
            .with_context(|| format!("renaming to {}", path.display()))?;
    }

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), 0) };
    if module.is_null() {
        bail!(
            "LoadLibraryExW({}) failed: {}",
            path.display(),
            std::io::Error::last_os_error()
        );
    }

    let mut loaded = LoadedImage {
        module,
        path,
        info: prepared.info.clone(),
        tls_patched: 0,
    };

    if !loaded.info.is_dll() {
        loaded.tls_patched = unsafe { crate::tls::redirect(loaded.base(), &loaded.info) }?;
    }

    tracing::info!(
        base = format_args!("{:#x}", loaded.base()),
        preferred = format_args!("{:#x}", loaded.info.image_base),
        tls_patched = loaded.tls_patched,
        "mapped Scarlett image"
    );
    Ok(loaded)
}

pub fn load_title_dlls(
    main: &ImageInfo,
    title_dir: &Path,
    cache_dir: &Path,
    wanted: &dyn Fn(&str) -> bool,
) -> Result<Vec<(String, LoadedImage)>> {
    let mut loaded = Vec::new();
    let mut seen = HashSet::new();
    map_imports(main, title_dir, cache_dir, wanted, &mut seen, &mut loaded)?;
    Ok(loaded)
}

fn map_imports(
    info: &ImageInfo,
    title_dir: &Path,
    cache_dir: &Path,
    wanted: &dyn Fn(&str) -> bool,
    seen: &mut HashSet<String>,
    loaded: &mut Vec<(String, LoadedImage)>,
) -> Result<()> {
    for m in info.imports.iter().chain(&info.delay_imports) {
        let lower = m.dll.to_ascii_lowercase();
        let path = title_dir.join(&lower);
        if !seen.insert(lower.clone()) || !wanted(&lower) || !path.is_file() {
            continue;
        }
        let raw = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let prep = prepare(&raw).with_context(|| format!("preparing {}", path.display()))?;
        let img = load(&prep, cache_dir).with_context(|| format!("loading {}", path.display()))?;
        map_imports(&img.info, title_dir, cache_dir, wanted, seen, loaded)?;
        loaded.push((lower, img));
    }
    Ok(())
}

pub struct WithTitleDlls<'a> {
    pub inner: &'a dyn ImportResolver,
    pub dlls: &'a [(String, LoadedImage)],
}

impl ImportResolver for WithTitleDlls<'_> {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        let found = self.inner.resolve(dll, symbol);
        if found != Resolution::Missing {
            return found;
        }
        self.dlls
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(dll))
            .and_then(|(_, img)| img.export_symbol(symbol))
            .map_or(Resolution::Missing, |address| Resolution::Found {
                address,
                provenance: Provenance::Title,
            })
    }
}

impl LoadedImage {
    pub fn base(&self) -> usize {
        self.module as usize
    }

    pub fn info(&self) -> &ImageInfo {
        &self.info
    }

    pub fn tls_patched(&self) -> usize {
        self.tls_patched
    }

    pub fn export(&self, name: &str) -> Option<usize> {
        let cstr = CString::new(name).ok()?;
        unsafe { GetProcAddress(self.module, cstr.as_ptr().cast()) }.map(|f| f as usize)
    }

    pub fn export_symbol(&self, symbol: &ImportSymbol) -> Option<usize> {
        match symbol {
            ImportSymbol::Name { name, .. } => self.export(name),
            ImportSymbol::Ordinal(o) => {
                unsafe { GetProcAddress(self.module, *o as usize as *const u8) }.map(|f| f as usize)
            }
        }
    }

    pub fn bind_imports(
        &self,
        resolver: &dyn ImportResolver,
        policy: UnimplementedPolicy,
    ) -> Result<BindReport> {
        let mut report = BindReport::default();
        let mut slots: Vec<(u32, usize)> =
            Vec::with_capacity(self.info.import_count() + self.info.delay_import_count());
        let mut unresolved: Vec<(u32, &str, &ImportSymbol)> = Vec::new();

        for module in self.info.imports.iter().chain(&self.info.delay_imports) {
            for entry in &module.entries {
                match resolver.resolve(&module.dll, &entry.symbol) {
                    Resolution::Found {
                        address,
                        provenance,
                    } => {
                        match provenance {
                            Provenance::Hle => report.hle += 1,
                            Provenance::Host => report.host += 1,
                            Provenance::Title => report.title += 1,
                        }
                        slots.push((entry.iat_slot_rva, address));
                    }
                    Resolution::Missing => {
                        unresolved.push((entry.iat_slot_rva, &module.dll, &entry.symbol));
                    }
                }
            }
        }

        if !unresolved.is_empty() {
            let mut block = ThunkBlock::new(unresolved.len())?;
            for (slot_rva, dll, sym) in unresolved {
                let site: &'static ImportSite = Box::leak(Box::new(ImportSite {
                    dll: dll.to_owned(),
                    symbol: sym.to_string(),
                    policy,
                    calls: AtomicU64::new(0),
                }));
                slots.push((slot_rva, block.emit(site)?));
                report.missing.push(MissingImport {
                    dll: site.dll.clone(),
                    symbol: site.symbol.clone(),
                });
            }
            block.seal()?;
        }

        self.write_iat_slots(&slots)?;
        Ok(report)
    }

    fn write_iat_slots(&self, slots: &[(u32, usize)]) -> Result<()> {
        if slots.is_empty() {
            return Ok(());
        }
        // Group writes by 4 KiB page to minimize VirtualProtect transitions.
        let mut sorted = slots.to_vec();
        sorted.sort_unstable_by_key(|(rva, _)| *rva);

        let mut i = 0;
        while i < sorted.len() {
            let page = (self.base() + sorted[i].0 as usize) & !0xFFF;
            let mut j = i + 1;
            while j < sorted.len() && ((self.base() + sorted[j].0 as usize) & !0xFFF) == page {
                j += 1;
            }
            let mut old = 0u32;
            if unsafe { VirtualProtect(page as _, 4096, PAGE_READWRITE, &mut old) } == 0 {
                bail!(
                    "VirtualProtect(RW) on IAT page {page:#x} failed: {}",
                    std::io::Error::last_os_error()
                );
            }
            for &(rva, addr) in &sorted[i..j] {
                let dst = (self.base() + rva as usize) as *mut usize;
                unsafe { dst.write_volatile(addr) };
            }
            unsafe { VirtualProtect(page as _, 4096, old, &mut old) };
            i = j;
        }
        Ok(())
    }

    /// Runs TLS callbacks with `DLL_PROCESS_ATTACH`.
    /// # Safety
    /// All imports must be bound before calling title code.
    pub unsafe fn run_tls_callbacks(&self) {
        let Some(tls) = &self.info.tls else { return };
        type TlsCallback = extern "system" fn(HMODULE, u32, *mut core::ffi::c_void);
        for &rva in &tls.callback_rvas {
            let cb: TlsCallback = unsafe { std::mem::transmute(self.base() + rva as usize) };
            tracing::debug!(rva = format_args!("{rva:#x}"), "invoking TLS callback");
            cb(self.module, DLL_PROCESS_ATTACH, std::ptr::null_mut());
        }
    }

    /// Invokes the executable entry point (`mainCRTStartup`).
    /// # Safety
    /// All imports must be bound and TLS callbacks executed first.
    pub unsafe fn run_entry_point(&self) -> u32 {
        type EntryFn = extern "system" fn() -> u32;
        let entry: EntryFn =
            unsafe { std::mem::transmute(self.base() + self.info.entry_rva as usize) };
        entry()
    }

    pub fn unload(self) {
        unsafe { FreeLibrary(self.module) };
    }
}
