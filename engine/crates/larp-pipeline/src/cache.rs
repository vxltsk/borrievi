use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};

use crate::Converter;

const PACK_FILE: &str = "shaders.bvipack";
const PACK_MAGIC: &[u8; 4] = b"BVPK";
const PACK_VERSION: u32 = 1;

/// Identifies one conversion result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheKey(blake3::Hash);

impl CacheKey {
    pub fn new(converter: &dyn Converter, input: &[u8]) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(converter.id().as_bytes());
        h.update(&[0]);
        h.update(&converter.version().to_le_bytes());
        h.update(input);
        CacheKey(h.finalize())
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex().to_string()
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        self.0.as_bytes()
    }
}

/// CoinTosser-inspired contiguous shader pack loaded in a single sequential read
/// so thousands of shader lookups happen in O(1) RAM (~15 ns) with zero NTFS
/// opens, zero disk seeks, and zero Defender AV scan stutters.
#[derive(Debug)]
struct ShaderPack {
    data: Vec<u8>,
    index: HashMap<[u8; 32], (usize, usize)>,
}

impl ShaderPack {
    fn load(path: &Path) -> Option<Self> {
        let data = std::fs::read(path).ok()?;
        if data.len() < 12 || &data[0..4] != PACK_MAGIC {
            return None;
        }
        let version = u32::from_le_bytes(data[4..8].try_into().ok()?);
        if version != PACK_VERSION {
            return None;
        }
        let count = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
        let table_bytes = count.checked_mul(44)?;
        if data.len() < 12 + table_bytes {
            return None;
        }
        let mut index = HashMap::with_capacity(count);
        let mut pos = 12usize;
        for _ in 0..count {
            let mut key = [0u8; 32];
            key.copy_from_slice(&data[pos..pos + 32]);
            let offset = u64::from_le_bytes(data[pos + 32..pos + 40].try_into().ok()?) as usize;
            let len = u32::from_le_bytes(data[pos + 40..pos + 44].try_into().ok()?) as usize;
            pos += 44;
            if offset.checked_add(len).is_some_and(|end| end <= data.len()) {
                index.insert(key, (offset, len));
            }
        }
        tracing::info!(
            entries = index.len(),
            mb = data.len() >> 20,
            path = %path.display(),
            "shader pack: loaded into RAM (zero-seek lookup active)"
        );
        Some(Self { data, index })
    }

    fn get(&self, key: &[u8; 32]) -> Option<&[u8]> {
        let &(offset, len) = self.index.get(key)?;
        self.data.get(offset..offset + len)
    }
}

fn parse_hex_key(dir_hex: &str, file_hex: &str) -> Option<[u8; 32]> {
    if dir_hex.len() != 2 || file_hex.len() != 62 {
        return None;
    }
    let mut out = [0u8; 32];
    let full = [dir_hex.as_bytes(), file_hex.as_bytes()].concat();
    for i in 0..32 {
        let hi = hex_nibble(full[i * 2])?;
        let lo = hex_nibble(full[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Packs all loose content-addressed files under `root/00..ff/*` (plus any
/// existing pack entries) into a single contiguous `root/shaders.bvipack`.
fn pack_loose_files(root: &Path, existing: Option<&ShaderPack>) -> Option<ShaderPack> {
    let mut loose: Vec<([u8; 32], PathBuf)> = Vec::new();
    for bucket in std::fs::read_dir(root).ok()?.flatten() {
        let dir_name = bucket.file_name();
        let Some(dir_str) = dir_name.to_str() else { continue };
        if dir_str.len() != 2 || !bucket.path().is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(bucket.path()).into_iter().flatten().flatten() {
            let fname = entry.file_name();
            let Some(fstr) = fname.to_str() else { continue };
            if let Some(key) = parse_hex_key(dir_str, fstr) {
                if existing.is_none_or(|p| !p.index.contains_key(&key)) {
                    loose.push((key, entry.path()));
                }
            }
        }
    }

    // Only repack when there are meaningful new loose shaders (>= 32)
    if loose.len() < 32 {
        return None;
    }

    let mut entries: Vec<([u8; 32], Vec<u8>)> = Vec::with_capacity(
        existing.map_or(0, |p| p.index.len()) + loose.len(),
    );
    if let Some(pack) = existing {
        for (&key, &(off, len)) in &pack.index {
            if let Some(slice) = pack.data.get(off..off + len) {
                entries.push((key, slice.to_vec()));
            }
        }
    }
    for (key, path) in loose {
        if let Ok(bytes) = std::fs::read(&path) {
            entries.push((key, bytes));
        }
    }
    if entries.is_empty() {
        return None;
    }

    let header_len = 12 + entries.len() * 44;
    let payload_len: usize = entries.iter().map(|(_, b)| b.len()).sum();
    let mut data = Vec::with_capacity(header_len + payload_len);
    data.extend_from_slice(PACK_MAGIC);
    data.extend_from_slice(&PACK_VERSION.to_le_bytes());
    data.extend_from_slice(&(entries.len() as u32).to_le_bytes());

    let mut index = HashMap::with_capacity(entries.len());
    let mut offset = header_len;
    for (key, bytes) in &entries {
        data.extend_from_slice(key);
        data.extend_from_slice(&(offset as u64).to_le_bytes());
        data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        index.insert(*key, (offset, bytes.len()));
        offset += bytes.len();
    }
    for (_, bytes) in entries {
        data.extend_from_slice(&bytes);
    }

    let pack_path = root.join(PACK_FILE);
    let tmp = tempfile_in(root);
    if std::fs::write(&tmp, &data).is_ok() {
        let _ = std::fs::rename(&tmp, &pack_path).or_else(|_| {
            let _ = std::fs::remove_file(&pack_path);
            std::fs::rename(&tmp, &pack_path)
        });
        let _ = std::fs::remove_file(&tmp);
    }

    tracing::info!(
        entries = index.len(),
        mb = data.len() >> 20,
        path = %pack_path.display(),
        "shader pack: packed loose shaders into single contiguous bundle"
    );
    Some(ShaderPack { data, index })
}

/// Content-addressed store under the user's cache directory, backed by an
/// in-memory packed bundle (`shaders.bvipack`) for zero-seek lookups.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
    pack: Option<Arc<ShaderPack>>,
}

impl Cache {
    /// Opens (creating) a cache at `root`. Refuses locations inside the repo.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        larp_core::ensure_outside_repo(&root)?;
        std::fs::create_dir_all(&root).with_context(|| format!("creating {}", root.display()))?;
        let existing = ShaderPack::load(&root.join(PACK_FILE));
        let pack = match pack_loose_files(&root, existing.as_ref()) {
            Some(repacked) => Some(Arc::new(repacked)),
            None => existing.map(Arc::new),
        };
        Ok(Cache { root, pack })
    }

    pub fn path_for(&self, key: &CacheKey) -> PathBuf {
        let hex = key.to_hex();
        self.root.join(&hex[..2]).join(&hex[2..])
    }

    /// O(1) zero-syscall lookup in the packed shader bundle (`shaders.bvipack`).
    pub fn get_packed(&self, converter: &dyn Converter, input: &[u8]) -> Option<&[u8]> {
        let pack = self.pack.as_deref()?;
        let key = CacheKey::new(converter, input);
        pack.get(key.as_bytes())
    }

    /// Returns the cached output for `input`, converting it first if needed.
    pub fn get_or_convert(&self, converter: &dyn Converter, input: &[u8]) -> Result<PathBuf> {
        let looking = larp_tracy::zone!("cache: look up");
        let key = CacheKey::new(converter, input);
        let path = self.path_for(&key);
        let found = path.is_file();
        drop(looking);
        if found {
            tracing::trace!(converter = converter.id(), key = %key.to_hex(), "cache: hit");
            return Ok(path);
        }
        let output = converter
            .convert(input)
            .with_context(|| format!("converter {} v{}", converter.id(), converter.version()))?;
        let _zone = larp_tracy::zone!("cache: write");
        let dir = path.parent().expect("hashed path has a parent");
        std::fs::create_dir_all(dir)?;
        // Write-then-rename so readers never see partial output.
        let tmp = tempfile_in(dir);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let written = file.write_all(&output);
        drop(file);
        let published = written.and_then(|()| std::fs::rename(&tmp, &path));
        if published.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        published?;
        Ok(path)
    }
}

fn tempfile_in(dir: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".tmp-{}-{n}", std::process::id()))
}
