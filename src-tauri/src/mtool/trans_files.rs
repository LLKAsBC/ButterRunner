use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::now_unix;
use crate::error::{AppError, AppResult};

const META_KEY_PREFIX: &str = "MTool_Meta";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslationFileMeta {
    pub path: String,
    pub rel_path: String,
    pub size_bytes: u64,
    pub modified_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualTransStats {
    pub total_entries: usize,
    pub translated_entries: usize,
    pub untranslated_entries: usize,
    pub has_meta_key: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TranslationFilesStatus {
    pub trs_data_bin: Option<TranslationFileMeta>,
    pub manual_trans: Option<TranslationFileMeta>,
    pub manual_trans_stats: Option<ManualTransStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslationBackupEntry {
    pub backup_id: String,
    pub created_at: i64,
    pub files: Vec<String>,
    pub total_bytes: u64,
}

fn find_candidate_file(game_root: &Path, filename_lower: &str) -> Option<PathBuf> {
    let subdirs = ["", "www", "data", "www/data", "game"];
    for sub in subdirs {
        let dir = if sub.is_empty() {
            game_root.to_path_buf()
        } else {
            game_root.join(sub)
        };
        if !dir.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if p.is_file()
                    && e.file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(filename_lower)
                {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn build_meta(game_root: &Path, path: &Path) -> TranslationFileMeta {
    let meta = fs::metadata(path).ok();
    let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified_at = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
    let rel_path = path
        .strip_prefix(game_root)
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().to_string());

    TranslationFileMeta {
        path: path.to_string_lossy().to_string(),
        rel_path,
        size_bytes,
        modified_at,
    }
}

/// Read-only parse of `ManualTransFile.json`, ignoring and preserving `MTool_Meta_DO_NOT_REMOVE`.
pub fn parse_manual_trans_stats(path: &Path) -> AppResult<ManualTransStats> {
    let raw = fs::read_to_string(path)?;
    let value: Value = serde_json::from_str(&raw)
        .map_err(|e| AppError::InvalidInput(format!("ManualTransFile.json 解析失败: {}", e)))?;
    let obj = value
        .as_object()
        .ok_or_else(|| AppError::InvalidInput("ManualTransFile.json 顶层不是 JSON 对象".into()))?;

    let mut total = 0usize;
    let mut translated = 0usize;
    let mut has_meta_key = false;

    for (k, v) in obj {
        if k == "MTool_Meta_DO_NOT_REMOVE" || k.starts_with(META_KEY_PREFIX) {
            has_meta_key = true;
            continue;
        }
        total += 1;
        if let Some(s) = v.as_str() {
            let trimmed = s.trim();
            if !trimmed.is_empty() && trimmed != k.trim() {
                translated += 1;
            }
        }
    }

    Ok(ManualTransStats {
        total_entries: total,
        translated_entries: translated,
        untranslated_entries: total.saturating_sub(translated),
        has_meta_key,
    })
}

pub fn inspect_translation_files(game_root: &Path) -> TranslationFilesStatus {
    let trs_path = find_candidate_file(game_root, "trsdata.bin");
    let mt_path = find_candidate_file(game_root, "manualtransfile.json");

    let manual_trans_stats = mt_path
        .as_deref()
        .and_then(|p| parse_manual_trans_stats(p).ok());

    TranslationFilesStatus {
        trs_data_bin: trs_path.as_deref().map(|p| build_meta(game_root, p)),
        manual_trans: mt_path.as_deref().map(|p| build_meta(game_root, p)),
        manual_trans_stats,
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct BackupManifest {
    backup_id: String,
    created_at: i64,
    files: Vec<String>, // relative paths inside game_root
}

pub fn backup_translation_files(
    backups_root: &Path,
    game_id: &str,
    game_root: &Path,
    label_prefix: Option<&str>,
) -> AppResult<TranslationBackupEntry> {
    let status = inspect_translation_files(game_root);
    let mut targets = Vec::new();
    if let Some(ref f) = status.trs_data_bin {
        targets.push(f.clone());
    }
    if let Some(ref f) = status.manual_trans {
        targets.push(f.clone());
    }
    if targets.is_empty() {
        return Err(AppError::NotFound("当前游戏未检测到 TrsData.bin 或 ManualTransFile.json".into()));
    }

    let now = now_unix();
    let backup_id = match label_prefix {
        Some(p) if !p.is_empty() => format!("{}-{}", p, now),
        _ => format!("backup-{}", now),
    };
    let backup_dir = backups_root.join(game_id).join(&backup_id);
    fs::create_dir_all(&backup_dir)?;

    let mut rel_files = Vec::new();
    let mut total_bytes = 0u64;

    for meta in &targets {
        let src = PathBuf::from(&meta.path);
        let dst = backup_dir.join(&meta.rel_path);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        let copied = fs::copy(&src, &dst)?;
        total_bytes = total_bytes.saturating_add(copied);
        rel_files.push(meta.rel_path.clone());
    }

    let manifest = BackupManifest {
        backup_id: backup_id.clone(),
        created_at: now,
        files: rel_files.clone(),
    };
    fs::write(
        backup_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest)?,
    )?;

    Ok(TranslationBackupEntry {
        backup_id,
        created_at: now,
        files: rel_files,
        total_bytes,
    })
}

pub fn list_translation_backups(
    backups_root: &Path,
    game_id: &str,
) -> Vec<TranslationBackupEntry> {
    let dir = backups_root.join(game_id);
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            let bdir = e.path();
            if !bdir.is_dir() {
                continue;
            }
            let manifest_path = bdir.join("manifest.json");
            let Ok(raw) = fs::read_to_string(&manifest_path) else {
                continue;
            };
            let Ok(manifest) = serde_json::from_str::<BackupManifest>(&raw) else {
                continue;
            };
            let mut total_bytes = 0u64;
            for rel in &manifest.files {
                if let Ok(m) = fs::metadata(bdir.join(rel)) {
                    total_bytes = total_bytes.saturating_add(m.len());
                }
            }
            out.push(TranslationBackupEntry {
                backup_id: manifest.backup_id,
                created_at: manifest.created_at,
                files: manifest.files,
                total_bytes,
            });
        }
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    out
}

pub fn restore_translation_backup(
    backups_root: &Path,
    game_id: &str,
    game_root: &Path,
    backup_id: &str,
) -> AppResult<Vec<String>> {
    // Reject path traversal in backup_id.
    if backup_id.contains('/') || backup_id.contains('\\') || backup_id.contains("..") {
        return Err(AppError::SecurityViolation("非法的备份标识".into()));
    }
    let backup_dir = backups_root.join(game_id).join(backup_id);
    let manifest_path = backup_dir.join("manifest.json");
    if !manifest_path.is_file() {
        return Err(AppError::NotFound(format!("未找到备份记录: {}", backup_id)));
    }
    let manifest: BackupManifest = serde_json::from_str(&fs::read_to_string(&manifest_path)?)?;

    // Save a safety snapshot before overwriting current translation files.
    let _ = backup_translation_files(backups_root, game_id, game_root, Some("pre-restore"));

    let mut restored = Vec::new();
    for rel in &manifest.files {
        if rel.contains("..") || rel.starts_with('/') {
            return Err(AppError::SecurityViolation("备份清单包含越界路径".into()));
        }
        let src = backup_dir.join(rel);
        let dst = game_root.join(rel);
        if src.is_file() {
            if let Some(parent) = dst.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&src, &dst)?;
            restored.push(rel.clone());
        }
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn parses_manual_trans_preserving_meta_and_supports_backup_restore() {
        let tmp = TempDir::new().unwrap();
        let game_root = tmp.path().join("game");
        let backups_root = tmp.path().join("backups");
        fs::create_dir_all(&game_root).unwrap();

        let mt_path = game_root.join("ManualTransFile.json");
        let original = r#"{
  "MTool_Meta_DO_NOT_REMOVE": {"ver": 1},
  "おはよう": "早上好",
  "こんにちは": "こんにちは",
  "さようなら": ""
}"#;
        fs::write(&mt_path, original).unwrap();
        fs::write(game_root.join("TrsData.bin"), b"TRS123").unwrap();

        let status = inspect_translation_files(&game_root);
        let stats = status.manual_trans_stats.unwrap();
        assert!(stats.has_meta_key);
        assert_eq!(stats.total_entries, 3);
        assert_eq!(stats.translated_entries, 1);
        assert_eq!(stats.untranslated_entries, 2);

        // Backup
        let bk = backup_translation_files(&backups_root, "g1", &game_root, None).unwrap();
        assert_eq!(bk.files.len(), 2);

        // Modify file & restore
        fs::write(&mt_path, r#"{"modified": "yes"}"#).unwrap();
        let restored = restore_translation_backup(&backups_root, "g1", &game_root, &bk.backup_id).unwrap();
        assert_eq!(restored.len(), 2);
        let restored_text = fs::read_to_string(&mt_path).unwrap();
        assert!(restored_text.contains("MTool_Meta_DO_NOT_REMOVE"));
        assert!(restored_text.contains("早上好"));
    }
}
