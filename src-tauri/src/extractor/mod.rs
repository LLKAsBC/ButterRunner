pub mod encoding;
pub mod sevenz;

use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zip::ZipArchive;

use crate::error::{AppError, AppResult};
use crate::extractor::encoding::{
    decode_bytes, detect_filename_encoding, encoding_from_key, ENC_AUTO, ENC_UTF8,
};
use crate::extractor::sevenz::{extract_7z, preview_7z};
use crate::launcher::env_clean::sanitize_std_command;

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
    pub engine_used: String,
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
    pub is_encrypted: bool,
    pub password_needed: bool,
    pub matched_password: Option<String>,
    pub archive_comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractResult {
    pub extracted_dir: String,
    pub files_extracted: usize,
    pub total_bytes: u64,
    pub used_encoding: String,
    pub matched_password: Option<String>,
    pub engine_used: String,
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

/// Detect real archive format by magic bytes first (handles `.part1` RAR5 without `.rar` extension),
/// then fall back to file extension.
pub fn detect_format_by_magic(path: &Path) -> AppResult<&'static str> {
    let mut header = [0u8; 16];
    let n = File::open(path)?.read(&mut header)?;
    let slice = &header[..n];

    // 7z magic: 37 7A BC AF 27 1C
    if slice.len() >= 6 && slice[..6] == [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C] {
        return Ok("7z");
    }
    // RAR4/RAR5 magic: 52 61 72 21 1A 07
    if slice.len() >= 6 && slice[..6] == [0x52, 0x61, 0x72, 0x21, 0x1A, 0x07] {
        return Ok("rar");
    }
    // ZIP magic: PK\x03\x04 / PK\x05\x06 / PK\x07\x08
    if slice.len() >= 4
        && slice[0] == 0x50
        && slice[1] == 0x4B
        && matches!((slice[2], slice[3]), (0x03, 0x04) | (0x05, 0x06) | (0x07, 0x08))
    {
        return Ok("zip");
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "zip" => Ok("zip"),
        "7z" | "001" => Ok("7z"),
        "rar" | "part1" | "part01" => Ok("rar"),
        _ => Err(AppError::InvalidInput(format!(
            "暂不支持的压缩包格式: .{}（目前支持 zip / 7z / 7z-zstd / rar / rar5 及分卷首卷）",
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
    let fname = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("ExtractedGame");
    let stripped = fname
        .strip_suffix(".7z.001")
        .or_else(|| fname.strip_suffix(".part1.rar"))
        .or_else(|| fname.strip_suffix(".part01.rar"))
        .or_else(|| fname.strip_suffix(".part1"))
        .or_else(|| fname.strip_suffix(".part01"))
        .unwrap_or_else(|| {
            archive_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("ExtractedGame")
        })
        .trim();
    if stripped.is_empty() {
        "ExtractedGame".into()
    } else {
        stripped.to_string()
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

fn find_command(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Collapse noisy per-file error output (e.g. thousands of `Unsupported Method` lines)
/// into a crisp top-line summary plus full collapsible details.
pub fn summarize_external_error(action: &str, tool: &str, stderr: &str, stdout: &str) -> AppError {
    let combined = format!("{}\n{}", stderr, stdout);
    let lower = combined.to_ascii_lowercase();

    if lower.contains("wrong password")
        || lower.contains("incorrect password")
        || lower.contains("encrypted archive")
        || lower.contains("encrypted headers")
        || lower.contains("password required")
        || lower.contains("requires a password")
        || lower.contains("bad password")
    {
        return AppError::PasswordRequired(
            "该压缩包受密码保护，密码未填写或不正确。请在下方输入密码或加入常用密码本后重试。".into(),
        );
    }

    let non_empty_lines: Vec<&str> = combined
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();
    let full_details = non_empty_lines.join("\n");

    // Detect dominant error category to put at the very top.
    let error_lines: Vec<&str> = non_empty_lines
        .iter()
        .copied()
        .filter(|l| {
            let ll = l.to_ascii_lowercase();
            ll.contains("error:")
                || ll.contains("unsupported method")
                || ll.contains("crc failed")
                || ll.contains("data error")
                || ll.contains("no space left")
                || ll.contains("checksum error")
        })
        .collect();

    if lower.contains("unsupported method") {
        let count = error_lines.len().max(1);
        return AppError::Detailed {
            message: format!(
                "{} ({})：压缩算法不受支持（Unsupported Method，涉及约 {} 条记录）。",
                action, tool, count
            ),
            details: full_details,
        };
    }

    if lower.contains("no space left") {
        return AppError::Detailed {
            message: format!("{} ({})：目标磁盘空间不足。", action, tool),
            details: full_details,
        };
    }

    if lower.contains("crc failed") || lower.contains("checksum error") || lower.contains("data error") {
        let count = error_lines.len().max(1);
        return AppError::Detailed {
            message: format!(
                "{} ({})：校验失败或密码错误（涉及约 {} 条记录）。",
                action, tool, count
            ),
            details: full_details,
        };
    }

    let headline = error_lines
        .first()
        .copied()
        .or_else(|| non_empty_lines.first().copied())
        .unwrap_or("未知错误");
    if non_empty_lines.len() <= 2 {
        AppError::Other(format!("{} ({}): {}", action, tool, headline))
    } else {
        AppError::Detailed {
            message: format!(
                "{} ({})：{}（共 {} 行输出）",
                action,
                tool,
                headline,
                non_empty_lines.len()
            ),
            details: full_details,
        }
    }
}

pub fn preview_archive(
    archive_path: &Path,
    encoding_override: Option<&str>,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try_passwords: bool,
) -> AppResult<ArchivePreview> {
    if !archive_path.is_file() {
        return Err(AppError::NotFound(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }
    let fmt = detect_format_by_magic(archive_path)?;
    match fmt {
        "zip" => preview_zip(
            archive_path,
            encoding_override,
            explicit_password,
            candidate_passwords,
            auto_try_passwords,
        ),
        "7z" => {
            let p7 = preview_7z(
                archive_path,
                explicit_password,
                candidate_passwords,
                auto_try_passwords,
            )?;
            let engine_used = if p7.volume_count > 1 {
                format!("内置 7z-zstd（{} 分卷）", p7.volume_count)
            } else {
                "内置 7z-zstd".into()
            };
            Ok(ArchivePreview {
                archive_path: archive_path.to_string_lossy().to_string(),
                archive_format: "7z".into(),
                engine_used,
                detected_encoding: "utf-8".into(),
                detected_encoding_label: "UTF-8（7z 原生）".into(),
                applied_encoding: "utf-8".into(),
                applied_encoding_label: "UTF-8".into(),
                confidence: 1.0,
                total_entries: p7.total_entries,
                total_uncompressed_bytes: p7.total_uncompressed_bytes,
                suggested_folder_name: suggest_folder_name(archive_path),
                entries: p7.entries,
                dangerous_entries: p7.dangerous_entries,
                encoding_options: encoding_options(),
                is_encrypted: p7.is_encrypted,
                password_needed: p7.password_needed,
                matched_password: p7.matched_password,
                archive_comment: None,
            })
        }
        "rar" => preview_rar(
            archive_path,
            encoding_override,
            explicit_password,
            candidate_passwords,
            auto_try_passwords,
        ),
        _ => unreachable!(),
    }
}

fn preview_zip(
    archive_path: &Path,
    encoding_override: Option<&str>,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try_passwords: bool,
) -> AppResult<ArchivePreview> {
    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;
    let len = archive.len();

    let mut raw_names: Vec<(Vec<u8>, bool, u64)> = Vec::with_capacity(len);
    let mut all_utf8_flagged = true;
    let mut total_uncompressed = 0u64;
    let mut first_encrypted_idx: Option<usize> = None;

    for i in 0..len {
        let utf8_flag = is_zip_entry_utf8(&mut archive, i);
        let entry = archive.by_index_raw(i)?;
        if entry.encrypted() && !entry.is_dir() && first_encrypted_idx.is_none() {
            first_encrypted_idx = Some(i);
        }
        let raw = entry.name_raw().to_vec();
        let has_non_ascii = raw.iter().any(|&b| b >= 0x80);
        if has_non_ascii && !utf8_flag {
            all_utf8_flagged = false;
        }
        total_uncompressed = total_uncompressed.saturating_add(entry.size());
        raw_names.push((raw, utf8_flag, entry.size()));
    }

    let is_encrypted = first_encrypted_idx.is_some();
    let mut matched_password: Option<String> = None;
    let mut password_needed = false;

    if let Some(enc_idx) = first_encrypted_idx {
        let mut attempts = Vec::new();
        if let Some(p) = explicit_password {
            if !p.trim().is_empty() {
                attempts.push(p.trim().to_string());
            }
        }
        if auto_try_passwords {
            for c in candidate_passwords {
                let t = c.trim();
                if !t.is_empty() && !attempts.iter().any(|x| x == t) {
                    attempts.push(t.to_string());
                }
            }
        }

        let mut ok = false;
        for pwd in &attempts {
            if let Ok(mut f) = archive.by_index_decrypt(enc_idx, pwd.as_bytes()) {
                let mut probe = [0u8; 32];
                if f.read(&mut probe).is_ok() {
                    matched_password = Some(pwd.clone());
                    ok = true;
                    break;
                }
            }
        }
        if !ok {
            password_needed = true;
        }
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
        engine_used: "内置 ZIP 解压".into(),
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
        is_encrypted,
        password_needed,
        matched_password,
        archive_comment: None,
    })
}

#[derive(Debug, Default)]
struct UnrarListResult {
    entries: Vec<String>,
    total_bytes: u64,
    comment: Option<String>,
    encrypted_headers: bool,
    encrypted_entries: bool,
    wrong_password: bool,
}

fn run_unrar_vt(archive_path: &Path, pwd: Option<&str>) -> AppResult<UnrarListResult> {
    let pwd_arg = match pwd {
        Some(p) if !p.is_empty() => format!("-p{}", p),
        _ => "-p-".into(),
    };
    let mut cmd = Command::new("unrar");
    sanitize_std_command(&mut cmd);
    let out = cmd
        .stdin(Stdio::null())
        .args(["vt", &pwd_arg])
        .arg(archive_path)
        .output()?;

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let lower = combined.to_ascii_lowercase();

    let mut res = UnrarListResult::default();
    res.encrypted_headers = lower.contains("encrypted headers");
    res.wrong_password = lower.contains("incorrect password") || lower.contains("wrong password");

    // Extract Archive comment block (stops at blank line before "Archive:")
    let lines: Vec<&str> = combined.lines().collect();
    let mut i = 0usize;
    let mut in_comment = false;
    let mut comment_lines: Vec<String> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut current_type_file = false;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed == "Archive comment:" {
            in_comment = true;
            i += 1;
            continue;
        }
        if in_comment {
            if trimmed.starts_with("Archive:") || trimmed.starts_with("Details:") {
                in_comment = false;
            } else {
                comment_lines.push(line.to_string());
                i += 1;
                continue;
            }
        }

        if let Some(name) = trimmed.strip_prefix("Name: ") {
            if name != "CMT" {
                current_name = Some(name.to_string());
                current_type_file = false;
                res.entries.push(name.to_string());
            } else {
                current_name = None;
            }
        } else if let Some(tp) = trimmed.strip_prefix("Type: ") {
            current_type_file = tp.eq_ignore_ascii_case("File");
        } else if let Some(sz) = trimmed.strip_prefix("Size: ") {
            if current_name.is_some() && current_type_file {
                if let Ok(n) = sz.trim().parse::<u64>() {
                    res.total_bytes = res.total_bytes.saturating_add(n);
                }
            }
        } else if trimmed.starts_with("Flags: ") && trimmed.to_ascii_lowercase().contains("encrypted") {
            res.encrypted_entries = true;
        }
        i += 1;
    }

    let joined = comment_lines.join("\n").trim().to_string();
    if !joined.is_empty() {
        res.comment = Some(joined);
    }

    Ok(res)
}

fn preview_rar(
    archive_path: &Path,
    _encoding_override: Option<&str>,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try_passwords: bool,
) -> AppResult<ArchivePreview> {
    if !find_command("unrar") {
        if find_command("lsar") {
            return Err(AppError::MissingExternalTool(
                "检测到 RAR 压缩包，建议安装 `unrar` 以完整支持 RAR5 与加密分卷。".into(),
            ));
        }
        return Err(AppError::MissingExternalTool(
            "解压 RAR/RAR5 需要系统安装 `unrar`，当前环境未检测到该工具。".into(),
        ));
    }

    let initial = run_unrar_vt(archive_path, explicit_password)?;
    let is_encrypted = initial.encrypted_headers || initial.encrypted_entries;
    let mut final_res = initial;
    let mut matched_password: Option<String> = None;

    if final_res.wrong_password || (final_res.encrypted_headers && final_res.entries.is_empty()) {
        let mut attempts: Vec<String> = Vec::new();
        if let Some(p) = explicit_password {
            if !p.trim().is_empty() {
                attempts.push(p.trim().to_string());
            }
        }
        if auto_try_passwords {
            for c in candidate_passwords {
                let t = c.trim();
                if !t.is_empty() && !attempts.iter().any(|x| x == t) {
                    attempts.push(t.to_string());
                }
            }
            if let Some(ref cmt) = final_res.comment {
                if !cmt.contains('\n') && cmt.len() <= 32 && !attempts.iter().any(|x| x == cmt) {
                    attempts.push(cmt.clone());
                }
            }
        }

        for pwd in &attempts {
            if let Ok(attempt) = run_unrar_vt(archive_path, Some(pwd)) {
                if !attempt.wrong_password && !attempt.entries.is_empty() {
                    matched_password = Some(pwd.clone());
                    final_res = attempt;
                    break;
                }
            }
        }
    } else if is_encrypted && explicit_password.is_some_and(|p| !p.trim().is_empty()) {
        matched_password = explicit_password.map(|p| p.trim().to_string());
    }

    let password_needed = (final_res.encrypted_headers && final_res.entries.is_empty())
        || final_res.wrong_password
        || (final_res.encrypted_entries && matched_password.is_none());

    let mut dangerous_entries = Vec::new();
    for e in &final_res.entries {
        if let Err(reason) = validate_archive_entry_path(e) {
            dangerous_entries.push(reason);
        }
    }

    Ok(ArchivePreview {
        archive_path: archive_path.to_string_lossy().to_string(),
        archive_format: "rar".into(),
        engine_used: "系统 UNRAR (RAR5)".into(),
        detected_encoding: "utf-8".into(),
        detected_encoding_label: "UTF-8（RAR5 原生）".into(),
        applied_encoding: "utf-8".into(),
        applied_encoding_label: "UTF-8".into(),
        confidence: 1.0,
        total_entries: final_res.entries.len(),
        total_uncompressed_bytes: final_res.total_bytes,
        suggested_folder_name: suggest_folder_name(archive_path),
        entries: final_res
            .entries
            .into_iter()
            .take(MAX_PREVIEW_ENTRIES)
            .collect(),
        dangerous_entries,
        encoding_options: encoding_options(),
        is_encrypted,
        password_needed,
        matched_password,
        archive_comment: final_res.comment,
    })
}

pub fn extract_archive(
    archive_path: &Path,
    dest_parent_dir: &Path,
    encoding_key: &str,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try_passwords: bool,
) -> AppResult<ExtractResult> {
    if !archive_path.is_file() {
        return Err(AppError::NotFound(format!(
            "压缩包不存在: {}",
            archive_path.display()
        )));
    }
    fs::create_dir_all(dest_parent_dir)?;
    let fmt = detect_format_by_magic(archive_path)?;

    match fmt {
        "zip" => extract_zip(
            archive_path,
            dest_parent_dir,
            encoding_key,
            explicit_password,
            candidate_passwords,
            auto_try_passwords,
        ),
        "7z" => {
            let preview = preview_7z(
                archive_path,
                explicit_password,
                candidate_passwords,
                auto_try_passwords,
            )?;
            if !preview.dangerous_entries.is_empty() {
                return Err(AppError::SecurityViolation(format!(
                    "压缩包包含危险路径，已中止解压: {}",
                    preview.dangerous_entries[0]
                )));
            }
            check_free_space(dest_parent_dir, preview.total_uncompressed_bytes)?;
            let staging_dir = dest_parent_dir.join(format!(".butter-extract-{}", Uuid::new_v4()));
            fs::create_dir_all(&staging_dir)?;

            let chosen_pwd = preview
                .matched_password
                .as_deref()
                .or(explicit_password);
            let res = extract_7z(
                archive_path,
                &staging_dir,
                chosen_pwd,
                candidate_passwords,
                auto_try_passwords,
            );
            let (files_extracted, total_bytes, matched) = match res {
                Ok(v) => v,
                Err(e) => {
                    let _ = fs::remove_dir_all(&staging_dir);
                    return Err(e);
                }
            };
            let fallback_name = suggest_folder_name(archive_path);
            let final_dir = match finalize_extracted_dir(&staging_dir, dest_parent_dir, &fallback_name) {
                Ok(d) => d,
                Err(e) => {
                    let _ = fs::remove_dir_all(&staging_dir);
                    return Err(e);
                }
            };
            Ok(ExtractResult {
                extracted_dir: final_dir.to_string_lossy().to_string(),
                files_extracted,
                total_bytes,
                used_encoding: "utf-8".into(),
                matched_password: matched.or(preview.matched_password),
                engine_used: if preview.volume_count > 1 {
                    format!("内置 7z-zstd（{} 分卷）", preview.volume_count)
                } else {
                    "内置 7z-zstd".into()
                },
            })
        }
        "rar" => extract_rar(
            archive_path,
            dest_parent_dir,
            explicit_password,
            candidate_passwords,
            auto_try_passwords,
        ),
        _ => unreachable!(),
    }
}

fn check_free_space(dest_parent_dir: &Path, total_uncompressed_bytes: u64) -> AppResult<()> {
    if total_uncompressed_bytes == 0 {
        return Ok(());
    }
    if let Some(free) = available_disk_bytes(dest_parent_dir) {
        let needed = total_uncompressed_bytes.saturating_add(32 * 1024 * 1024);
        if free < needed {
            return Err(AppError::Other(format!(
                "目标磁盘剩余空间不足：可用约 {:.1} MB，解压需要约 {:.1} MB",
                free as f64 / (1024.0 * 1024.0),
                needed as f64 / (1024.0 * 1024.0)
            )));
        }
    }
    Ok(())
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
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try_passwords: bool,
) -> AppResult<ExtractResult> {
    let preview = preview_zip(
        archive_path,
        Some(encoding_key),
        explicit_password,
        candidate_passwords,
        auto_try_passwords,
    )?;
    if !preview.dangerous_entries.is_empty() {
        return Err(AppError::SecurityViolation(format!(
            "压缩包包含危险路径，已中止解压: {}",
            preview.dangerous_entries[0]
        )));
    }
    if preview.password_needed {
        return Err(AppError::PasswordRequired(
            "该 ZIP 压缩包受密码保护，请输入正确的解压密码或将其加入常用密码本后重试。".into(),
        ));
    }
    check_free_space(dest_parent_dir, preview.total_uncompressed_bytes)?;

    let used_encoding = preview.applied_encoding.clone();
    let use_override = !encoding_key.trim().is_empty() && !encoding_key.eq_ignore_ascii_case(ENC_AUTO);
    let chosen_pwd = preview.matched_password.clone();

    let staging_dir = dest_parent_dir.join(format!(".butter-extract-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir)?;

    let extract_outcome = (|| -> AppResult<(usize, u64)> {
        let file = File::open(archive_path)?;
        let mut archive = ZipArchive::new(file)?;
        let mut files_count = 0usize;
        let mut total_bytes = 0u64;

        for i in 0..archive.len() {
            let is_entry_enc = archive.by_index_raw(i)?.encrypted();
            let mut entry = if is_entry_enc {
                let pwd = chosen_pwd.as_deref().ok_or_else(|| {
                    AppError::PasswordRequired("ZIP 条目已加密，需要提供解压密码。".into())
                })?;
                archive.by_index_decrypt(i, pwd.as_bytes())?
            } else {
                archive.by_index(i)?
            };

            let raw_name = entry.name_raw().to_vec();
            let enc_for_entry = if use_override {
                used_encoding.as_str()
            } else if std::str::from_utf8(&raw_name).is_ok() {
                ENC_UTF8
            } else {
                used_encoding.as_str()
            };
            let decoded = decode_bytes(&raw_name, enc_for_entry);
            let rel_path =
                validate_archive_entry_path(&decoded).map_err(AppError::SecurityViolation)?;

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
        matched_password: preview.matched_password,
        engine_used: "内置 ZIP 解压".into(),
    })
}

fn extract_rar(
    archive_path: &Path,
    dest_parent_dir: &Path,
    explicit_password: Option<&str>,
    candidate_passwords: &[String],
    auto_try_passwords: bool,
) -> AppResult<ExtractResult> {
    if !find_command("unrar") {
        return Err(AppError::MissingExternalTool(
            "解压 RAR/RAR5 需要系统安装 `unrar`，当前环境未检测到该工具。".into(),
        ));
    }

    let preview = preview_rar(
        archive_path,
        None,
        explicit_password,
        candidate_passwords,
        auto_try_passwords,
    )?;
    if !preview.dangerous_entries.is_empty() {
        return Err(AppError::SecurityViolation(format!(
            "压缩包包含危险路径，已中止解压: {}",
            preview.dangerous_entries[0]
        )));
    }
    if preview.password_needed {
        return Err(AppError::PasswordRequired(
            "该 RAR 压缩包受密码保护，请输入正确的解压密码或将其加入常用密码本后重试。".into(),
        ));
    }
    check_free_space(dest_parent_dir, preview.total_uncompressed_bytes)?;

    let staging_dir = dest_parent_dir.join(format!(".butter-extract-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir)?;

    let chosen_pwd = preview
        .matched_password
        .as_deref()
        .or(explicit_password)
        .filter(|p| !p.trim().is_empty());
    let pwd_arg = match chosen_pwd {
        Some(p) => format!("-p{}", p.trim()),
        None => "-p-".into(),
    };
    let dest_arg = format!("{}/", staging_dir.display());

    let mut cmd = Command::new("unrar");
    sanitize_std_command(&mut cmd);
    let out = cmd
        .stdin(Stdio::null())
        .args(["x", "-y", "-o+", &pwd_arg])
        .arg(archive_path)
        .arg(&dest_arg)
        .output()?;

    if !out.status.success() {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(summarize_external_error(
            "解压失败",
            "unrar",
            &String::from_utf8_lossy(&out.stderr),
            &String::from_utf8_lossy(&out.stdout),
        ));
    }

    let fallback_name = suggest_folder_name(archive_path);
    let final_dir = match finalize_extracted_dir(&staging_dir, dest_parent_dir, &fallback_name) {
        Ok(d) => d,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(e);
        }
    };

    Ok(ExtractResult {
        extracted_dir: final_dir.to_string_lossy().to_string(),
        files_extracted: preview.total_entries,
        total_bytes: preview.total_uncompressed_bytes,
        used_encoding: "utf-8".into(),
        matched_password: preview.matched_password,
        engine_used: "系统 UNRAR (RAR5)".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{GBK, SHIFT_JIS};
    use std::io::Write;
    use tempfile::TempDir;

    fn build_raw_zip(entries: &[(&[u8], &[u8], bool)]) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut cd = Vec::new();

        for (name, data, utf8_flag) in entries {
            let offset = buf.len() as u32;
            let flags: u16 = if *utf8_flag { ZIP_FLAG_UTF8 } else { 0 };
            let crc = crc32_simple(data);
            let size = data.len() as u32;

            buf.extend_from_slice(&0x04034b50u32.to_le_bytes());
            buf.extend_from_slice(&20u16.to_le_bytes());
            buf.extend_from_slice(&flags.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(&crc.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&size.to_le_bytes());
            buf.extend_from_slice(&(name.len() as u16).to_le_bytes());
            buf.extend_from_slice(&0u16.to_le_bytes());
            buf.extend_from_slice(name);
            buf.extend_from_slice(data);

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

        let preview = preview_archive(&zip_path, None, None, &[], false).unwrap();
        assert_eq!(preview.detected_encoding, "shift_jis");
        assert!(preview.entries.iter().any(|e| e.contains("ゲーム本体.exe")));

        let out_dir = tmp.path().join("out");
        let res = extract_archive(&zip_path, &out_dir, "auto", None, &[], false).unwrap();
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

        let preview = preview_archive(&zip_path, None, None, &[], false).unwrap();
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

        let preview = preview_archive(&zip_path, None, None, &[], false).unwrap();
        assert_eq!(preview.detected_encoding, "utf-8");
        assert!(preview.entries.iter().any(|e| e.contains("起動.exe")));
    }

    #[test]
    fn blocks_zip_slip_entries() {
        let tmp = TempDir::new().unwrap();
        let zip_bytes = build_raw_zip(&[("../evil.txt".as_bytes(), b"bad", true)]);
        let zip_path = tmp.path().join("slip.zip");
        fs::File::create(&zip_path).unwrap().write_all(&zip_bytes).unwrap();

        let preview = preview_archive(&zip_path, None, None, &[], false).unwrap();
        assert!(!preview.dangerous_entries.is_empty());

        let err =
            extract_archive(&zip_path, &tmp.path().join("out"), "auto", None, &[], false)
                .unwrap_err();
        assert!(matches!(err, AppError::SecurityViolation(_)));
    }

    #[test]
    fn detects_format_by_magic_ignoring_misleading_extension() {
        let tmp = TempDir::new().unwrap();
        let rar_as_part1 = tmp.path().join("game.part1");
        fs::write(&rar_as_part1, b"Rar!\x1a\x07\x01\x00dummy").unwrap();
        assert_eq!(detect_format_by_magic(&rar_as_part1).unwrap(), "rar");

        let sz_as_001 = tmp.path().join("game.7z.001");
        fs::write(&sz_as_001, b"7z\xbc\xaf\x27\x1c\x00\x04dummy").unwrap();
        assert_eq!(detect_format_by_magic(&sz_as_001).unwrap(), "7z");
    }

    #[test]
    fn summarizes_massive_unsupported_method_errors() {
        let mut spam = String::new();
        for i in 0..500 {
            spam.push_str(&format!("ERROR: Unsupported Method : dir/file_{}.dat\n", i));
        }
        let err = summarize_external_error("解压失败", "7z", &spam, "");
        match err {
            AppError::Detailed { message, details } => {
                assert!(message.contains("Unsupported Method"));
                assert!(message.contains("500"));
                assert!(message.len() < 120);
                assert_eq!(details.lines().count(), 500);
            }
            other => panic!("expected Detailed error, got {:?}", other),
        }
    }
}
