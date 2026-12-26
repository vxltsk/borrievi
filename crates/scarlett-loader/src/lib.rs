//! Windows x64 loader for Xbox Series X|S (Scarlett) PE32+ images.

pub mod mapper;
pub mod prepare;
pub mod thunks;
pub mod tls;

use scarlett_pe::ImportSymbol;

pub use mapper::{BindReport, LoadedImage, MissingImport, WithTitleDlls, load, load_title_dlls};
pub use prepare::{PrepareError, PreparedImage, prepare};
pub use thunks::UnimplementedPolicy;

pub const DLL_PROCESS_ATTACH: u32 = 1;
pub const DLL_PROCESS_DETACH: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    Hle,
    Host,
    Title,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    Found { address: usize, provenance: Provenance },
    Missing,
}

pub trait ImportResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution;
}
