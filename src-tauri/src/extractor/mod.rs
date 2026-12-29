pub mod encoding;

use std::ffi::CString;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zip::ZipArchive;

use crate::error::{AppError, AppResult};
use crate::extractor::encoding::{
    decode_bytes, detect_filename_encoding, encoding_from_key, ENC_AUTO, ENC_UTF8,
};

const MAX_PREVIEW_ENTRIES: usize = 30;
#[cfg(test)]
const ZIP_FLAG_UTF8: u16 = 1 << 11;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncodingOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchivePreview {
    pub archive_path: String,
    pub archive_format: String,
    pub detected_encoding: String,
    pub detected_encoding_label: String,
    pub applied_encoding: String,
    pub applied_encoding_label: String,
    pub confidence: f32,
    pub total_entries: usize,
    pub total_uncompressed_bytes: u64,
    pub suggested_folder_name: String,
    pub entries: Vec<String>,
    pub dangerous_entries: Vec<String>,
    pub encoding_options: Vec<EncodingOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractResult {
    pub extracted_dir: String,
    pub files_extracted: usize,
    pub total_bytes: u64,
    pub used_encoding: String,
}

pub fn encoding_options() -> Vec<EncodingOption> {
    vec![
        EncodingOption {
            value: "auto".into(),
            label: "自动探测".into(),
        },
        EncodingOption {
            value: "shift_jis".into(),
            label: "日文 Shift-JIS (CP932)".into(),
        },
        EncodingOption {
            value: "gbk".into(),
            label: "简中 GBK (CP936)".into(),
        },
        EncodingOption {
            value: "gb18030".into(),
            label: "简中 GB18030".into(),
        },
        EncodingOption {
            value: "utf-8".into(),
            label: "UTF-8".into(),
        },
    ]
}

fn detect_format(path: &Path) -> AppResult<&'static str> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "zip" => Ok("zip"),
        "7z" => Ok("7z"),
        "rar" => Ok("rar"),
        "001" | "part1" | "part01" => Ok("split"),
        _ => Err(AppError::InvalidInput(format!(
            "暂不支持的压缩包格式: .{}（目前支持 zip / 7z / rar / 分卷首卷 .001 / .part1）",
            ext
        ))),
    }
}

/// Normalize backslashes used in Windows archives and check for Zip-Slip or unsafe paths.
pub fn validate_archive_entry_path(raw_decoded: &str) -> Result<PathBuf, String> {
    if raw_decoded.contains('\0') {
        return Err("路径包含非法 NUL 字节".into());
    }
    let normalized = raw_decoded.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("拒绝绝对路径: {}", raw_decoded));
    }
    // Reject Windows drive letter prefixes like C:/...
    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("拒绝盘符绝对路径: {}", raw_decoded));
    }

    let mut clean = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(part) => clean.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(format!("检测到路径穿越风险 (..): {}", raw_decoded));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!("拒绝非法根路径: {}", raw_decoded));
            }
        }
    }
    Ok(clean)
}

fn suggest_folder_name(archive_path: &Path) -> String {
    let stem = archive_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("ExtractedGame")
        .trim();
    if stem.is_empty() {
        "ExtractedGame".into()
    } else {
        stem.to_string()
    }
}

fn is_zip_entry_utf8<R: io::Read + io::Seek>(archive: &mut ZipArchive<R>, idx: usize) -> bool {
    archive
        .by_index_raw(idx)
        .map(|f| std::str::from_utf8(f.name_raw()).is_ok())
        .unwrap_or(false)
}

fn available_disk_bytes(dir: &Path) -> Option<u64> {
    let probe = if dir.exists() {
        dir.to_path_buf()
    } else {
        dir.ancestors().find(|p| p.exists())?.to_path_buf()
    };
    let c_path = CString::new(probe.to_string_lossy().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc == 0 {
        Some(stat.f_bavail as u64 * stat.f_frsize as u64)
    } else {
        None
    }
}

pub fn preview_archive(
    archive_path: &Path,
    encoding_override: Option<&str>,
) -> AppResult<ArchivePreview> {
    if !archive_path.is_file() {
        return Err(AppError::NotFound(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }
    let fmt = detect_format(archive_path)?;
    match fmt {
        "zip" => preview_zip(archive_path, encoding_override),
        "7z" | "rar" | "split" => preview_external_archive(archive_path, fmt, encoding_override),
        _ => unreachable!(),
    }
}

fn preview_zip(archive_path: &Path, encoding_override: Option<&str>) -> AppResult<ArchivePreview> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;
    let len = archive.len();

    let mut raw_names: Vec<(Vec<u8>, bool, u64)> = Vec::with_capacity(len);
    let mut all_utf8_flagged = true;
    let mut total_uncompressed = 0u64;

    for i in 0..len {
        let utf8_flag = is_zip_entry_utf8(&mut archive, i);
        let entry = archive.by_index_raw(i)?;
        let raw = entry.name_raw().to_vec();
        let has_non_ascii = raw.iter().any(|&b| b >= 0x80);
        if has_non_ascii && !utf8_flag {
            all_utf8_flagged = false;
        }
        let size = entry.size();
        total_uncompressed = total_uncompressed.saturating_add(size);
        raw_names.push((raw, utf8_flag, size));
    }

    let raw_only: Vec<Vec<u8>> = raw_names.iter().map(|(r, _, _)| r.clone()).collect();
    let detected = detect_filename_encoding(&raw_only, all_utf8_flagged);

    let (applied_enc, applied_label) = match encoding_override {
        Some(ov) if !ov.trim().is_empty() && !ov.eq_ignore_ascii_case(ENC_AUTO) => {
            let (k, l, _) = encoding_from_key(ov);
            (k, l)
        }
        _ => (detected.encoding, detected.label),
    };

    let mut entries = Vec::with_capacity(len.min(MAX_PREVIEW_ENTRIES));
    let mut dangerous_entries = Vec::new();
    for (raw, utf8_flag, _) in &raw_names {
        let use_enc = if encoding_override.is_some_and(|o| !o.is_empty() && o != ENC_AUTO) {
            applied_enc
        } else if *utf8_flag {
            ENC_UTF8
        } else {
            applied_enc
        };
        let decoded = decode_bytes(raw, use_enc);
        if let Err(reason) = validate_archive_entry_path(&decoded) {
            dangerous_entries.push(reason);
        }
        if entries.len() < MAX_PREVIEW_ENTRIES {
            entries.push(decoded);
        }
    }

    Ok(ArchivePreview {
        archive_path: archive_path.to_string_lossy().to_string(),
        archive_format: "zip".into(),
        detected_encoding: detected.encoding.into(),
        detected_encoding_label: detected.label.into(),
        applied_encoding: applied_enc.into(),
        applied_encoding_label: applied_label.into(),
        confidence: detected.confidence,
        total_entries: len,
        total_uncompressed_bytes: total_uncompressed,
        suggested_folder_name: suggest_folder_name(archive_path),
        entries,
        dangerous_entries,
        encoding_options: encoding_options(),
    })
}

fn find_command(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn map_external_archive_error(action: &str, tool: &str, stderr: &str, stdout: &str) -> AppError {
    let combined = format!("{}\n{}", stderr, stdout);
    let lower = combined.to_ascii_lowercase();
    if lower.contains("wrong password")
        || lower.contains("encrypted")
        || lower.contains("can not open encrypted archive")
        || lower.contains("password required")
        || lower.contains("requires a password")
    {
        return AppError::Other("该压缩包受密码保护，当前暂不支持直接解压加密压缩包。".into());
    }
    let detail = stderr.trim();
    let msg = if detail.is_empty() {
        stdout.trim()
    } else {
        detail
    };
    AppError::Other(format!("{} ({}): {}", action, tool, msg))
}

fn preview_external_archive(
    archive_path: &Path,
    fmt: &str,
    encoding_override: Option<&str>,
) -> AppResult<ArchivePreview> {
    let has_lsar = find_command("lsar");
    let has_7z = find_command("7z");

    if !has_lsar && !has_7z {
        return Err(AppError::MissingExternalTool(format!(
            "解压 .{} 需要系统安装 `unar`（含 lsar）或 `7z`，当前环境未检测到这些工具。",
            fmt
        )));
    }

    // For 7z and split volumes (.7z.001 / .part1), prefer `7z`; for rar prefer `lsar`.
    let prefer_7z = (fmt == "7z" || fmt == "split") && has_7z;
    let use_lsar = has_lsar && !prefer_7z;

    let (entries, total_bytes, raw_names_for_detect) = if use_lsar {
        let mut cmd = Command::new("lsar");
        cmd.stdin(Stdio::null());
        if let Some(ov) = encoding_override {
            let trimmed = ov.trim();
            if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case(ENC_AUTO) {
                cmd.arg("-encoding").arg(trimmed);
            }
        }
        let out = cmd.arg(archive_path).output()?;
        if !out.status.success() {
            return Err(map_external_archive_error(
                "无法读取压缩包列表",
                "lsar",
                &String::from_utf8_lossy(&out.stderr),
                &String::from_utf8_lossy(&out.stdout),
            ));
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut list = Vec::new();
        for line in stdout.lines().skip(1) {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                list.push(trimmed.to_string());
            }
        }
        let bytes = list.iter().map(|s| s.as_bytes().to_vec()).collect::<Vec<_>>();
        (list, 0u64, bytes)
    } else {
        let out = Command::new("7z")
            .stdin(Stdio::null())
            .args(["l", "-slt", "-p"])
            .arg(archive_path)
            .output()?;
        if !out.status.success() {
            return Err(map_external_archive_error(
                "无法读取压缩包列表",
                "7z",
                &String::from_utf8_lossy(&out.stderr),
                &String::from_utf8_lossy(&out.stdout),
            ));
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut list = Vec::new();
        let mut total = 0u64;
        let mut in_entries = false;
        for line in stdout.lines() {
            if line.starts_with("----------") {
                in_entries = true;
                continue;
            }
            if !in_entries {
                continue;
            }
            if let Some(path) = line.strip_prefix("Path = ") {
                list.push(path.to_string());
            } else if let Some(sz) = line.strip_prefix("Size = ") {
                if let Ok(n) = sz.trim().parse::<u64>() {
                    total = total.saturating_add(n);
                }
            }
        }
        let bytes = list.iter().map(|s| s.as_bytes().to_vec()).collect::<Vec<_>>();
        (list, total, bytes)
    };

    let detected = detect_filename_encoding(&raw_names_for_detect, true);
    let mut dangerous_entries = Vec::new();
    for e in &entries {
        if let Err(reason) = validate_archive_entry_path(e) {
            dangerous_entries.push(reason);
        }
    }

    let (applied_enc, applied_label) = match encoding_override {
        Some(ov) if !ov.trim().is_empty() && !ov.eq_ignore_ascii_case(ENC_AUTO) => {
            let (k, l, _) = encoding_from_key(ov);
            (k, l)
        }
        _ => (detected.encoding, detected.label),
    };

    Ok(ArchivePreview {
        archive_path: archive_path.to_string_lossy().to_string(),
        archive_format: fmt.to_string(),
        detected_encoding: detected.encoding.into(),
        detected_encoding_label: detected.label.into(),
        applied_encoding: applied_enc.into(),
        applied_encoding_label: applied_label.into(),
        confidence: detected.confidence,
        total_entries: entries.len(),
        total_uncompressed_bytes: total_bytes,
        suggested_folder_name: suggest_folder_name(archive_path),
        entries: entries.into_iter().take(MAX_PREVIEW_ENTRIES).collect(),
        dangerous_entries,
        encoding_options: encoding_options(),
    })
}

pub fn extract_archive(
    archive_path: &Path,
    dest_parent_dir: &Path,
    encoding_key: &str,
) -> AppResult<ExtractResult> {
    if !archive_path.is_file() {
        return Err(AppError::NotFound(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }
    fs::create_dir_all(dest_parent_dir)?;
    let fmt = detect_format(archive_path)?;

    match fmt {
        "zip" => extract_zip(archive_path, dest_parent_dir, encoding_key),
        "7z" | "rar" | "split" => extract_external(archive_path, dest_parent_dir, fmt, encoding_key),
        _ => unreachable!(),
    }
}

fn unique_dest_dir(parent: &Path, base_name: &str) -> PathBuf {
    let candidate = parent.join(base_name);
    if !candidate.exists() {
        return candidate;
    }
    for i in 2..1000 {
        let next = parent.join(format!("{} ({})", base_name, i));
        if !next.exists() {
            return next;
        }
    }
    parent.join(format!("{}-{}", base_name, &Uuid::new_v4().to_string()[..8]))
}

/// If the staging directory contains only a single subdirectory, promote that subdirectory.
fn finalize_extracted_dir(staging_dir: &Path, dest_parent: &Path, fallback_name: &str) -> AppResult<PathBuf> {
    let entries: Vec<_> = fs::read_dir(staging_dir)?.filter_map(|e| e.ok()).collect();
    if entries.len() == 1 && entries[0].file_type().map(|t| t.is_dir()).unwrap_or(false) {
        let inner = entries[0].path();
        let inner_name = inner
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(fallback_name);
        let final_dir = unique_dest_dir(dest_parent, inner_name);
        fs::rename(&inner, &final_dir)?;
        let _ = fs::remove_dir_all(staging_dir);
        Ok(final_dir)
    } else {
        let final_dir = unique_dest_dir(dest_parent, fallback_name);
        fs::rename(staging_dir, &final_dir)?;
        Ok(final_dir)
    }
}

fn extract_zip(
    archive_path: &Path,
    dest_parent_dir: &Path,
    encoding_key: &str,
) -> AppResult<ExtractResult> {
    let preview = preview_zip(archive_path, Some(encoding_key))?;
    if !preview.dangerous_entries.is_empty() {
        return Err(AppError::SecurityViolation(format!(
            "压缩包包含危险路径，已中止解压: {}",
            preview.dangerous_entries[0]
        )));
    }

    if let Some(free) = available_disk_bytes(dest_parent_dir) {
        let needed = preview.total_uncompressed_bytes.saturating_add(32 * 1024 * 1024);
        if free < needed {
            return Err(AppError::Other(format!(
                "目标磁盘剩余空间不足：可用约 {:.1} MB，解压需要约 {:.1} MB",
                free as f64 / (1024.0 * 1024.0),
                needed as f64 / (1024.0 * 1024.0)
            )));
        }
    }

    let used_encoding = preview.applied_encoding.clone();
    let use_override = !encoding_key.trim().is_empty() && !encoding_key.eq_ignore_ascii_case(ENC_AUTO);

    let staging_dir = dest_parent_dir.join(format!(".butter-extract-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir)?;

    let extract_outcome = (|| -> AppResult<(usize, u64)> {
        let file = File::open(archive_path)?;
        let mut archive = ZipArchive::new(file)?;
        let mut files_count = 0usize;
        let mut total_bytes = 0u64;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let raw_name = entry.name_raw().to_vec();
            let enc_for_entry = if use_override {
                used_encoding.as_str()
            } else if std::str::from_utf8(&raw_name).is_ok() {
                ENC_UTF8
            } else {
                used_encoding.as_str()
            };
            let decoded = decode_bytes(&raw_name, enc_for_entry);
            let rel_path = validate_archive_entry_path(&decoded)
                .map_err(AppError::SecurityViolation)?;

            if rel_path.as_os_str().is_empty() {
                continue;
            }
            let out_path = staging_dir.join(&rel_path);
            let is_dir = decoded.ends_with('/') || decoded.ends_with('\\') || entry.is_dir();

            if is_dir {
                fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let mut out_file = File::create(&out_path)?;
                let copied = io::copy(&mut entry, &mut out_file)?;
                total_bytes = total_bytes.saturating_add(copied);
                files_count += 1;

                #[cfg(unix)]
                if let Some(mode) = entry.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    let safe_mode = mode & 0o777;
                    if safe_mode != 0 {
                        let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(safe_mode));
                    }
                }
            }
        }
        Ok((files_count, total_bytes))
    })();

    let (files_extracted, total_bytes) = match extract_outcome {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let fallback_name = suggest_folder_name(archive_path);
    let final_dir = match finalize_extracted_dir(&staging_dir, dest_parent_dir, &fallback_name) {
        Ok(d) => d,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    Ok(ExtractResult {
        extracted_dir: final_dir.to_string_lossy().to_string(),
        files_extracted,
        total_bytes,
        used_encoding,
    })
}

fn extract_external(
    archive_path: &Path,
    dest_parent_dir: &Path,
    fmt: &str,
    encoding_key: &str,
) -> AppResult<ExtractResult> {
    let has_unar = find_command("unar");
    let has_7z = find_command("7z");

    if !has_unar && !has_7z {
        return Err(AppError::MissingExternalTool(format!(
            "解压 .{} 需要系统安装 `unar` 或 `7z`，当前环境未检测到这些工具。",
            fmt
        )));
    }

    let preview = preview_external_archive(archive_path, fmt, Some(encoding_key))?;
    if !preview.dangerous_entries.is_empty() {
        return Err(AppError::SecurityViolation(format!(
            "压缩包包含危险路径，已中止解压: {}",
            preview.dangerous_entries[0]
        )));
    }

    let staging_dir = dest_parent_dir.join(format!(".butter-extract-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir)?;

    let prefer_7z = (fmt == "7z" || fmt == "split") && has_7z;
    let use_unar = has_unar && !prefer_7z;

    let status = if use_unar {
        let mut cmd = Command::new("unar");
        cmd.stdin(Stdio::null())
            .arg("-force-overwrite")
            .arg("-no-directory")
            .arg("-output-directory")
            .arg(&staging_dir);
        let enc_trimmed = encoding_key.trim();
        if !enc_trimmed.is_empty() && !enc_trimmed.eq_ignore_ascii_case(ENC_AUTO) {
            cmd.arg("-encoding").arg(enc_trimmed);
        }
        cmd.arg(archive_path).output()?
    } else {
        let out_arg = format!("-o{}", staging_dir.display());
        Command::new("7z")
            .stdin(Stdio::null())
            .args(["x", "-y", "-p", &out_arg])
            .arg(archive_path)
            .output()?
    };

    if !status.status.success() {
        let _ = fs::remove_dir_all(&staging_dir);
        let tool = if use_unar { "unar" } else { "7z" };
        return Err(map_external_archive_error(
            "解压失败",
            tool,
            &String::from_utf8_lossy(&status.stderr),
            &String::from_utf8_lossy(&status.stdout),
        ));
    }

    let fallback_name = suggest_folder_name(archive_path);
    let final_dir = finalize_extracted_dir(&staging_dir, dest_parent_dir, &fallback_name)?;

    Ok(ExtractResult {
        extracted_dir: final_dir.to_string_lossy().to_string(),
        files_extracted: preview.total_entries,
        total_bytes: preview.total_uncompressed_bytes,
        used_encoding: preview.applied_encoding,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{GBK, SHIFT_JIS};
    use std::io::Write;
    use tempfile::TempDir;

    fn build_raw_zip(entries: &[(&[u8], &[u8], bool)]) -> Vec<u8> {
        // Minimal hand-crafted ZIP writer so we can embed raw Shift-JIS / GBK bytes without UTF-8 flag.
        let mut buf = Vec::new();
        let mut cd = Vec::new();

        for (name, data, utf8_flag) in entries {
            let offset = buf.len() as u32;
            let flags: u16 = if *utf8_flag { ZIP_FLAG_UTF8 } else { 0 };
            let crc = crc32_simple(data);
            let size = data.len() as u32;

            // Local file header
            buf.extend_from_slice(&0x04034b50u32.to_le_bytes());
            buf.extend_from_slice(&20u16.to_le_bytes()); // version needed
            buf.extend_from_slice(&flags.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // method: store
            buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
            buf.extend_from_slice(&0u16.to_le_bytes()); // mod date
            buf.extend_from_slice(&crc.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
            buf.extend_from_slice(name);
            buf.extend_from_slice(data);

            // Central directory header
            cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&flags.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&offset.to_le_bytes());
            cd.extend_from_slice(name);
        }

        let cd_offset = buf.len() as u32;
        let cd_size = cd.len() as u32;
        let count = entries.len() as u16;
        buf.extend_from_slice(&cd);

        // End of central directory
        buf.extend_from_slice(&0x06054b50u32.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf.extend_from_slice(&cd_size.to_le_bytes());
        buf.extend_from_slice(&cd_offset.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf
    }

    fn crc32_simple(data: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                if (crc & 1) != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        !crc
    }

    #[test]
    fn detects_and_extracts_shift_jis_zip() {
        let tmp = TempDir::new().unwrap();
        let (n1, _, _) = SHIFT_JIS.encode("さくらノ詩/ゲーム本体.exe");
        let (n2, _, _) = SHIFT_JIS.encode("さくらノ詩/マニュアル.txt");
        let (n3, _, _) = SHIFT_JIS.encode("さくらノ詩/セーブデータ/readme.txt");
        let zip_bytes = build_raw_zip(&[
            (&n1, b"MZfake", false),
            (&n2, b"manual", false),
            (&n3, b"save", false),
        ]);
        let zip_path = tmp.path().join("sjis_test.zip");
        fs::File::create(&zip_path).unwrap().write_all(&zip_bytes).unwrap();

        let preview = preview_archive(&zip_path, None).unwrap();
        assert_eq!(preview.detected_encoding, "shift_jis");
        assert!(preview.entries.iter().any(|e| e.contains("ゲーム本体.exe")));

        let out_dir = tmp.path().join("out");
        let res = extract_archive(&zip_path, &out_dir, "auto").unwrap();
        let extracted = PathBuf::from(res.extracted_dir);
        assert!(extracted.join("ゲーム本体.exe").is_file());
        assert!(extracted.join("マニュアル.txt").is_file());
    }

    #[test]
    fn detects_and_extracts_gbk_zip() {
        let tmp = TempDir::new().unwrap();
        let (n1, _, _) = GBK.encode("星之梦汉化版/游戏说明.txt");
        let (n2, _, _) = GBK.encode("星之梦汉化版/汉化补丁说明.txt");
        let (n3, _, _) = GBK.encode("星之梦汉化版/数据/data.xp3");
        let zip_bytes = build_raw_zip(&[
            (&n1, b"hello", false),
            (&n2, b"patch", false),
            (&n3, b"xp3", false),
        ]);
        let zip_path = tmp.path().join("gbk_test.zip");
        fs::File::create(&zip_path).unwrap().write_all(&zip_bytes).unwrap();

        let preview = preview_archive(&zip_path, None).unwrap();
        assert!(
            preview.detected_encoding == "gbk" || preview.detected_encoding == "gb18030",
            "expected gbk/gb18030, got {}",
            preview.detected_encoding
        );
        assert!(preview.entries.iter().any(|e| e.contains("游戏说明.txt")));
    }

    #[test]
    fn detects_utf8_flagged_zip() {
        let tmp = TempDir::new().unwrap();
        let zip_bytes = build_raw_zip(&[("日本語ゲーム/起動.exe".as_bytes(), b"MZ", true)]);
        let zip_path = tmp.path().join("utf8_test.zip");
        fs::File::create(&zip_path).unwrap().write_all(&zip_bytes).unwrap();

        let preview = preview_archive(&zip_path, None).unwrap();
        assert_eq!(preview.detected_encoding, "utf-8");
        assert!(preview.entries.iter().any(|e| e.contains("起動.exe")));
    }

    #[test]
    fn blocks_zip_slip_entries() {
        let tmp = TempDir::new().unwrap();
        let zip_bytes = build_raw_zip(&[("../evil.txt".as_bytes(), b"bad", true)]);
        let zip_path = tmp.path().join("slip.zip");
        fs::File::create(&zip_path).unwrap().write_all(&zip_bytes).unwrap();

        let preview = preview_archive(&zip_path, None).unwrap();
        assert!(!preview.dangerous_entries.is_empty());

        let err = extract_archive(&zip_path, &tmp.path().join("out"), "auto").unwrap_err();
        assert!(matches!(err, AppError::SecurityViolation(_)));
    }
}
