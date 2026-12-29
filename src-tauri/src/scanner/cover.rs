use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

use crate::error::{AppError, AppResult};

const CANDIDATE_IMAGE_PATHS: &[&str] = &[
    "cover.png",
    "cover.jpg",
    "cover.jpeg",
    "cover.webp",
    "banner.png",
    "banner.jpg",
    "banner.webp",
    "icon.png",
    "icon.jpg",
    "icon.webp",
    "www/icon/icon.png",
    "icon/icon.png",
    "game/gui/window_icon.png",
];

/// Extract a game cover from common image files inside `game_root`, falling back to
/// embedded `RT_ICON` extraction from the main PE executable.
pub fn extract_game_cover(
    covers_dir: &Path,
    game_id: &str,
    game_root: &Path,
    exe_path: &Path,
) -> Option<String> {
    fs::create_dir_all(covers_dir).ok()?;

    // 1. Prefer high-resolution local image assets if present.
    for rel in CANDIDATE_IMAGE_PATHS {
        let candidate = game_root.join(rel);
        if candidate.is_file() {
            let ext = candidate
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "png".into());
            let dst = covers_dir.join(format!("{}.{}", game_id, ext));
            if fs::copy(&candidate, &dst).is_ok() {
                return Some(dst.to_string_lossy().to_string());
            }
        }
    }

    // 2. Fallback: safely extract the largest embedded icon from the PE `.rsrc` section.
    if exe_path.is_file() {
        if let Some((bytes, ext)) = extract_largest_pe_icon(exe_path) {
            let dst = covers_dir.join(format!("{}.{}", game_id, ext));
            if fs::write(&dst, bytes).is_ok() {
                return Some(dst.to_string_lossy().to_string());
            }
        }
    }

    None
}

/// Copy a user-selected image file into `covers_dir/<game_id>.<ext>`.
pub fn set_custom_cover(covers_dir: &Path, game_id: &str, src_image: &Path) -> AppResult<String> {
    if !src_image.is_file() {
        return Err(AppError::NotFound(format!(
            "封面图片不存在: {}",
            src_image.display()
        )));
    }
    let ext = src_image
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "ico" | "bmp") {
        return Err(AppError::InvalidInput(
            "仅支持 png / jpg / jpeg / webp / ico / bmp 图片作为封面".into(),
        ));
    }
    fs::create_dir_all(covers_dir)?;
    let dst = covers_dir.join(format!("{}.{}", game_id, ext));
    fs::copy(src_image, &dst)?;
    Ok(dst.to_string_lossy().to_string())
}

/// Safely read a cover file inside `covers_dir` as a `data:` URL for WebKitGTK rendering.
pub fn read_cover_data_url(covers_dir: &Path, cover_path: &Path) -> AppResult<String> {
    let canon_dir = fs::canonicalize(covers_dir)?;
    let canon_target = fs::canonicalize(cover_path)?;
    if !canon_target.starts_with(&canon_dir) {
        return Err(AppError::SecurityViolation("只允许读取 ButterRunner 封面目录内的图片".into()));
    }
    let bytes = fs::read(&canon_target)?;
    let ext = canon_target
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    };
    Ok(format!("data:{};base64,{}", mime, BASE64.encode(bytes)))
}

// --- Safe minimal PE RT_ICON extractor (never panics on malformed input) ---

const RT_ICON: u32 = 3;
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

fn read_u16_le(data: &[u8], off: usize) -> Option<u16> {
    let s = data.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(data: &[u8], off: usize) -> Option<u32> {
    let s = data.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

struct Section {
    vaddr: u32,
    vsize: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn rva_to_offset(sections: &[Section], rva: u32) -> Option<usize> {
    for sec in sections {
        let span = sec.vsize.max(sec.raw_size);
        if rva >= sec.vaddr && rva < sec.vaddr.saturating_add(span) {
            return Some((sec.raw_ptr + (rva - sec.vaddr)) as usize);
        }
    }
    None
}

fn extract_largest_pe_icon(exe_path: &Path) -> Option<(Vec<u8>, &'static str)> {
    // Cap memory read to 64 MiB for safety on huge Unity/Unreal launchers.
    let meta = fs::metadata(exe_path).ok()?;
    if meta.len() > 64 * 1024 * 1024 {
        return None;
    }
    let data = fs::read(exe_path).ok()?;
    if data.get(0..2)? != b"MZ" {
        return None;
    }
    let pe_off = read_u32_le(&data, 0x3c)? as usize;
    if data.get(pe_off..pe_off + 4)? != b"PE\0\0" {
        return None;
    }
    let num_sections = read_u16_le(&data, pe_off + 6)? as usize;
    let opt_size = read_u16_le(&data, pe_off + 20)? as usize;
    let opt_off = pe_off + 24;
    let magic = read_u16_le(&data, opt_off)?;
    let rsrc_dir_rva_off = match magic {
        0x10b => opt_off + 96 + 2 * 8,  // PE32 DataDirectory[2]
        0x20b => opt_off + 112 + 2 * 8, // PE32+ DataDirectory[2]
        _ => return None,
    };
    let rsrc_rva = read_u32_le(&data, rsrc_dir_rva_off)?;
    if rsrc_rva == 0 {
        return None;
    }

    let sec_table_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections);
    for i in 0..num_sections {
        let off = sec_table_off + i * 40;
        let vsize = read_u32_le(&data, off + 8)?;
        let vaddr = read_u32_le(&data, off + 12)?;
        let raw_size = read_u32_le(&data, off + 16)?;
        let raw_ptr = read_u32_le(&data, off + 20)?;
        sections.push(Section {
            vaddr,
            vsize,
            raw_ptr,
            raw_size,
        });
    }

    let rsrc_base = rva_to_offset(&sections, rsrc_rva)?;
    let mut best_blob: Option<&[u8]> = None;

    // Level 1: Resource type directory (find RT_ICON = 3)
    let l1_named = read_u16_le(&data, rsrc_base + 12)? as usize;
    let l1_id = read_u16_le(&data, rsrc_base + 14)? as usize;
    for i in 0..(l1_named + l1_id) {
        let ent = rsrc_base + 16 + i * 8;
        let name_or_id = read_u32_le(&data, ent)?;
        let offset = read_u32_le(&data, ent + 4)?;
        if name_or_id != RT_ICON || (offset & 0x8000_0000) == 0 {
            continue;
        }
        let l2_off = rsrc_base + (offset & 0x7FFF_FFFF) as usize;
        let l2_named = read_u16_le(&data, l2_off + 12)? as usize;
        let l2_id = read_u16_le(&data, l2_off + 14)? as usize;

        for j in 0..(l2_named + l2_id) {
            let e2 = l2_off + 16 + j * 8;
            let o2 = read_u32_le(&data, e2 + 4)?;
            if (o2 & 0x8000_0000) == 0 {
                continue;
            }
            let l3_off = rsrc_base + (o2 & 0x7FFF_FFFF) as usize;
            let l3_named = read_u16_le(&data, l3_off + 12)? as usize;
            let l3_id = read_u16_le(&data, l3_off + 14)? as usize;
            if l3_named + l3_id == 0 {
                continue;
            }
            let e3 = l3_off + 16;
            let o3 = read_u32_le(&data, e3 + 4)?;
            if (o3 & 0x8000_0000) != 0 {
                continue;
            }
            let data_ent = rsrc_base + o3 as usize;
            let icon_rva = read_u32_le(&data, data_ent)?;
            let icon_size = read_u32_le(&data, data_ent + 4)? as usize;
            let Some(icon_off) = rva_to_offset(&sections, icon_rva) else {
                continue;
            };
            let Some(blob) = data.get(icon_off..icon_off + icon_size) else {
                continue;
            };
            if best_blob.map(|b| blob.len() > b.len()).unwrap_or(true) {
                best_blob = Some(blob);
            }
        }
    }

    let blob = best_blob?;
    if blob.len() >= 8 && &blob[0..8] == PNG_MAGIC {
        return Some((blob.to_vec(), "png"));
    }

    // Wrap raw DIB bitmap in a minimal single-entry .ico container.
    if blob.len() >= 40 {
        let w = read_u32_le(blob, 4).unwrap_or(32).min(256) as u8;
        let h_raw = read_u32_le(blob, 8).unwrap_or(64);
        let h = (h_raw / 2).min(256) as u8;
        let bpp = read_u16_le(blob, 14).unwrap_or(32);

        let mut ico = Vec::with_capacity(22 + blob.len());
        ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
        ico.extend_from_slice(&1u16.to_le_bytes()); // count = 1
        ico.push(w);
        ico.push(h);
        ico.push(0); // color count
        ico.push(0); // reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // planes
        ico.extend_from_slice(&bpp.to_le_bytes());
        ico.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes()); // offset
        ico.extend_from_slice(blob);
        return Some((ico, "ico"));
    }

    let _ = PathBuf::new();
    None
}
