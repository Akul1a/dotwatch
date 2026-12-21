use anyhow::Result;
use sha2::{Digest, Sha256};

const COMPRESSION_LEVEL: i32 = 3;

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub fn compress(data: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::encode_all(data, COMPRESSION_LEVEL)?)
}

pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::decode_all(data)?)
}

/// True for our own backups, editor swap/temp files and VCS internals.
pub fn is_ignored_name(path: &str) -> bool {
    const SUFFIXES: [&str; 5] = [".bak", ".swp", ".swx", ".tmp", ".part"];
    if SUFFIXES.iter().any(|suffix| path.ends_with(suffix)) {
        return true;
    }
    let name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.ends_with('~') || path.contains("/.git/") || name == ".git"
}
