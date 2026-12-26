//! Registry of HLE-implemented Xbox / Scarlett APIs.

use std::sync::LazyLock;

use crate::modules;

#[derive(Debug, Clone, Copy)]
pub struct HleExport {
    pub name: &'static str,
    pub address: usize,
}

#[derive(Debug)]
pub struct HleModule {
    pub name: &'static str,
    /// Lower-case DLL names served; trailing `*` matches a prefix.
    pub dlls: &'static [&'static str],
    pub exports: Vec<HleExport>,
}

impl HleModule {
    pub fn serves(&self, dll: &str) -> bool {
        let lower = dll.to_ascii_lowercase();
        self.dlls.iter().any(|pat| match pat.strip_suffix('*') {
            Some(prefix) => lower.starts_with(prefix),
            None => lower == *pat,
        })
    }
}

#[macro_export]
macro_rules! hle_export {
    ($f:ident) => {
        $crate::HleExport {
            name: stringify!($f),
            address: $f as *const () as usize,
        }
    };
    ($name:expr, $f:ident) => {
        $crate::HleExport {
            name: $name,
            address: $f as *const () as usize,
        }
    };
}

static REGISTRY: LazyLock<Vec<HleModule>> = LazyLock::new(modules::all);

pub fn registry() -> &'static [HleModule] {
    &REGISTRY
}

pub(crate) fn lookup(dll: &str, name: &str) -> Option<usize> {
    registry()
        .iter()
        .filter(|m| m.serves(dll))
        .flat_map(|m| m.exports.iter())
        .find(|e| e.name == name)
        .map(|e| e.address)
}
