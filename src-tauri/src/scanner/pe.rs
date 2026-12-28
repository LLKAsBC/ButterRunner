use std::fs::File;
use std::io::Read;
use std::path::Path;

use goblin::pe::PE;
use serde::{Deserialize, Serialize};

/// Limit reading large binaries; PE headers and import tables are normally well within 4 MiB.
const MAX_PE_READ_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PeInfo {
    pub arch: String, // "x86" | "x64" | "unknown"
    pub is_valid_pe: bool,
    pub imports: Vec<String>,
}

pub fn inspect_pe_file(path: &Path) -> PeInfo {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(_) => return PeInfo::unknown(),
    };
    let mut buf = Vec::new();
    if file.take(MAX_PE_READ_BYTES).read_to_end(&mut buf).is_err() {
        return PeInfo::unknown();
    }
    inspect_pe_bytes(&buf)
}

pub fn inspect_pe_bytes(bytes: &[u8]) -> PeInfo {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return PeInfo::unknown();
    }

    // Try fast header parsing first so even truncated files still report x86/x64 reliably.
    let e_lfanew = u32::from_le_bytes([bytes[0x3c], bytes[0x3d], bytes[0x3e], bytes[0x3f]]) as usize;
    let header_arch = if e_lfanew + 24 <= bytes.len() && &bytes[e_lfanew..e_lfanew + 4] == b"PE\0\0" {
        let opt_offset = e_lfanew + 24;
        if opt_offset + 2 <= bytes.len() {
            let magic = u16::from_le_bytes([bytes[opt_offset], bytes[opt_offset + 1]]);
            match magic {
                0x10b => Some("x86"),
                0x20b => Some("x64"),
                _ => None,
            }
        } else {
            let machine = u16::from_le_bytes([bytes[e_lfanew + 4], bytes[e_lfanew + 5]]);
            match machine {
                0x014c => Some("x86"),
                0x8664 => Some("x64"),
                _ => None,
            }
        }
    } else {
        None
    };

    // Use goblin for full PE parse + import table extraction; never panic on malformed files.
    match std::panic::catch_unwind(|| PE::parse(bytes)) {
        Ok(Ok(pe)) => {
            let arch = if pe.is_64 { "x64" } else { "x86" };
            let imports = pe
                .imports
                .iter()
                .map(|imp| imp.dll.to_ascii_lowercase())
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            PeInfo {
                arch: arch.to_string(),
                is_valid_pe: true,
                imports,
            }
        }
        _ => match header_arch {
            Some(arch) => PeInfo {
                arch: arch.to_string(),
                is_valid_pe: true,
                imports: Vec::new(),
            },
            None => PeInfo::unknown(),
        },
    }
}

impl PeInfo {
    pub fn unknown() -> Self {
        Self {
            arch: "unknown".into(),
            is_valid_pe: false,
            imports: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_pe(is_64: bool) -> Vec<u8> {
        let mut buf = vec![0u8; 0x200];
        buf[0] = b'M';
        buf[1] = b'Z';
        let pe_off = 0x80usize;
        buf[0x3c..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
        buf[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
        let machine: u16 = if is_64 { 0x8664 } else { 0x014c };
        buf[pe_off + 4..pe_off + 6].copy_from_slice(&machine.to_le_bytes());
        // NumberOfSections = 0, SizeOfOptionalHeader
        let opt_size: u16 = if is_64 { 0xF0 } else { 0xE0 };
        buf[pe_off + 20..pe_off + 22].copy_from_slice(&opt_size.to_le_bytes());
        let magic: u16 = if is_64 { 0x20b } else { 0x10b };
        buf[pe_off + 24..pe_off + 26].copy_from_slice(&magic.to_le_bytes());
        buf
    }

    #[test]
    fn detects_pe32_and_pe64() {
        let pe32 = inspect_pe_bytes(&minimal_pe(false));
        assert!(pe32.is_valid_pe);
        assert_eq!(pe32.arch, "x86");

        let pe64 = inspect_pe_bytes(&minimal_pe(true));
        assert!(pe64.is_valid_pe);
        assert_eq!(pe64.arch, "x64");
    }

    #[test]
    fn handles_corrupt_and_empty_safely() {
        assert_eq!(inspect_pe_bytes(&[]).arch, "unknown");
        assert_eq!(inspect_pe_bytes(b"not a pe file").arch, "unknown");
        assert_eq!(inspect_pe_bytes(b"MZ\x00\x00\xff\xff").arch, "unknown");
    }
}
