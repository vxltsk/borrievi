//! High-Level Emulation (HLE) registry and Windows host pass-through for Scarlett titles.
#![allow(non_snake_case)]

pub mod host;
pub mod modules;
pub mod registry;

use scarlett_loader::{ImportResolver, Provenance, Resolution};
use scarlett_pe::ImportSymbol;

pub use host::HostPolicy;
pub use registry::{HleExport, HleModule, registry};

/// Resolves imports in priority order: HLE overrides first, then allow-listed host System32 DLLs.
pub struct CombinedResolver {
    pub host: HostPolicy,
}

impl Default for CombinedResolver {
    fn default() -> Self {
        Self {
            host: HostPolicy::default(),
        }
    }
}

impl ImportResolver for CombinedResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        let name = symbol.to_string();
        if let Some(address) = registry::lookup(dll, &name) {
            return Resolution::Found {
                address,
                provenance: Provenance::Hle,
            };
        }
        if let Some(address) = self.host.resolve(dll, symbol) {
            return Resolution::Found {
                address,
                provenance: Provenance::Host,
            };
        }
        Resolution::Missing
    }
}
