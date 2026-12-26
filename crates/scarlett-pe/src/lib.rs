//! Pure-Rust PE32+ (AMD64) parser for Xbox Series X|S (Scarlett) executables.

pub mod layout;
pub mod parser;

pub use parser::{
    CodeViewInfo, ExportInfo, ImageInfo, ImportEntry, ImportModule, ImportSymbol, SectionInfo,
    TlsInfo,
};

pub const MACHINE_AMD64: u16 = 0x8664;

#[derive(Debug, thiserror::Error)]
pub enum PeError {
    #[error("truncated or out-of-bounds PE data: {0}")]
    Truncated(&'static str),
    #[error("invalid PE header: {0}")]
    Invalid(&'static str),
    #[error("unsupported PE format: {0}")]
    Unsupported(String),
    #[error("malformed PE structure: {0}")]
    Malformed(String),
}
