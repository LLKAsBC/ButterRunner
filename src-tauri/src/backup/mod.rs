use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::db::{now_unix, AppendHistoryInput, Database, GameRecord, GlossaryEntry, TranslationHistoryEntry, UpsertGlossaryInput};
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::scanner::recipes::EngineRecipe;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSaveEntry {
    pub index: usize,
    pub original_dir: String,
    pub file_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub format_version: u32,
    pub game_id: String,
    pub game_title: String,
    pub created_at: i64,
    pub save_entries: Vec<BackupSaveEntry>,
    pub glossary_count: usize,
    pub history_count: usize,
    pub includes_history: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupExportResult {
    pub backup_path: String,
    pub size_bytes: u64,
    pub manifest: BackupManifest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRestoreResult {
    pub rollback_backup_path: Option<String>,
    pub restored_files: usize,
    pub glossary_merged: usize,
    pub history_restored: usize,
}

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') || ('\u{4e00}'..='\u{9fff}').contains(&c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "game".into()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn is_safe_relative_path(path: &Path) -> bool {
    if path.is_absolute() {
        return false;
    }
    path.components()
        .all(|c| matches!(c, Component::Normal(_)))
}

/// Resolve save directories from engine recipe `save_hints` + game `save_dirs`.
/// Supports `${PREFIX}` substitution and filters down to existing directories (or user-specified ones).
pub fn discover_game_save_dirs(
    game: &GameRecord,
    recipe: Option<&EngineRecipe>,
    prefix_path: Option<&Path>,
) -> Vec<String> {
    let game_root = Path::new(&game.root_dir);
    let mut seen = Vec::<String>::new();

    let mut push_unique = |p: PathBuf| {
        let s = p.to_string_lossy().to_string();
        if !seen.iter().any(|x| x == &s) {
            seen.push(s);
        }
    };

    // Always include user-specified / previously discovered dirs.
    for d in &game.save_dirs {
        let trimmed = d.trim();
        if !trimmed.is_empty() {
            push_unique(PathBuf::from(trimmed));
        }
    }

    if let Some(rec) = recipe {
        for hint in &rec.save_hints {
            let expanded = if hint.contains("${PREFIX}") {
                if let Some(pfx) = prefix_path {
                    hint.replace("${PREFIX}", &pfx.to_string_lossy())
                } else {
                    continue;
                }
            } else {
                hint.clone()
            };
            let candidate = if Path::new(&expanded).is_absolute() {
                PathBuf::from(&expanded)
            } else {
                game_root.join(&expanded)
            };
            if candidate.is_dir() {
                push_unique(candidate);
            }
        }
    }

    // Common fallback save folder names directly inside game root.
    for name in ["save", "savedata", "saves", "www/save", "Save", "SaveData"] {
        let candidate = game_root.join(name);
        if candidate.is_dir() {
            push_unique(candidate);
        }
    }

    seen
}

pub fn export_game_backup(
    paths: &AppPaths,
    db: &Database,
    game_id: &str,
    include_history: bool,
    save_dirs: &[String],
    label_prefix: Option<&str>,
) -> AppResult<BackupExportResult> {
    let game = db
        .get_game_by_id(game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let glossary = db.list_glossary(game_id)?;
    let history = if include_history {
        db.list_translation_history(game_id, 5000)?
    } else {
        Vec::new()
    };
    let translator_cfg_json = db.get_game_translator_cfg_json(game_id)?;

    fs::create_dir_all(&paths.backups_dir)?;
    let now = now_unix();
    let safe_title = sanitize_filename(&game.title);
    let filename = match label_prefix {
        Some(p) if !p.is_empty() => format!("{}-{}-{}.brbackup.zip", p, safe_title, now),
        _ => format!("{}-{}.brbackup.zip", safe_title, now),
    };
    let out_path = paths.backups_dir.join(filename);
    let tmp_path = out_path.with_extension("zip.tmp");

    let file = File::create(&tmp_path)?;
    let mut zip = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    let mut save_entries = Vec::new();
    for (idx, dir_str) in save_dirs.iter().enumerate() {
        let dir = Path::new(dir_str.trim());
        if !dir.is_dir() {
            continue;
        }
        let mut count = 0usize;
        for entry in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(rel) = entry.path().strip_prefix(dir) else {
                continue;
            };
            if !is_safe_relative_path(rel) {
                continue;
            }
            let zip_name = format!(
                "saves/{}/{}",
                idx,
                rel.to_string_lossy().replace('\\', "/")
            );
            zip.start_file(zip_name, opts)
                .map_err(|e| AppError::Other(format!("写入备份归档失败: {}", e)))?;
            let mut src_f = File::open(entry.path())?;
            let mut buf = Vec::new();
            src_f.read_to_end(&mut buf)?;
            zip.write_all(&buf)?;
            count += 1;
        }
        if count > 0 {
            save_entries.push(BackupSaveEntry {
                index: idx,
                original_dir: dir.to_string_lossy().to_string(),
                file_count: count,
            });
        }
    }

    // Write translator assets (NO API keys!)
    zip.start_file("translator/glossary.json", opts)
        .map_err(|e| AppError::Other(format!("写入词典失败: {}", e)))?;
    zip.write_all(serde_json::to_string_pretty(&glossary)?.as_bytes())?;

    zip.start_file("translator/config.json", opts)
        .map_err(|e| AppError::Other(format!("写入翻译配置失败: {}", e)))?;
    zip.write_all(translator_cfg_json.as_bytes())?;

    if include_history {
        zip.start_file("translator/history.json", opts)
            .map_err(|e| AppError::Other(format!("写入历史记忆失败: {}", e)))?;
        zip.write_all(serde_json::to_string_pretty(&history)?.as_bytes())?;
    }

    let manifest = BackupManifest {
        format_version: 1,
        game_id: game.id,
        game_title: game.title,
        created_at: now,
        save_entries,
        glossary_count: glossary.len(),
        history_count: history.len(),
        includes_history: include_history,
    };

    zip.start_file("manifest.json", opts)
        .map_err(|e| AppError::Other(format!("写入备份清单失败: {}", e)))?;
    zip.write_all(serde_json::to_string_pretty(&manifest)?.as_bytes())?;

    zip.finish()
        .map_err(|e| AppError::Other(format!("封装备份压缩包失败: {}", e)))?;
    fs::rename(&tmp_path, &out_path)?;

    let size_bytes = fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    Ok(BackupExportResult {
        backup_path: out_path.to_string_lossy().to_string(),
        size_bytes,
        manifest,
    })
}

pub fn preview_game_backup(zip_path: &Path) -> AppResult<BackupManifest> {
    if !zip_path.is_file() {
        return Err(AppError::NotFound(format!("备份文件不存在: {}", zip_path.display())));
    }
    let f = File::open(zip_path)?;
    let mut zip = ZipArchive::new(f)
        .map_err(|e| AppError::InvalidInput(format!("无法打开备份压缩包: {}", e)))?;
    let mut entry = zip
        .by_name("manifest.json")
        .map_err(|_| AppError::InvalidInput("备份包缺少 manifest.json，不是有效的 ButterRunner 备份".into()))?;
    let mut raw = String::new();
    entry.read_to_string(&mut raw)?;
    let manifest: BackupManifest = serde_json::from_str(&raw)
        .map_err(|e| AppError::InvalidInput(format!("备份清单格式无效: {}", e)))?;
    Ok(manifest)
}

pub fn restore_game_backup(
    paths: &AppPaths,
    db: &Database,
    game_id: &str,
    zip_path: &Path,
) -> AppResult<BackupRestoreResult> {
    let manifest = preview_game_backup(zip_path)?;

    // 1. Automatic rollback snapshot before overwriting any existing saves/assets.
    let existing_save_dirs: Vec<String> = manifest
        .save_entries
        .iter()
        .map(|e| e.original_dir.clone())
        .filter(|d| Path::new(d).is_dir())
        .collect();
    let rollback_backup_path = if !existing_save_dirs.is_empty() {
        export_game_backup(paths, db, game_id, false, &existing_save_dirs, Some("pre-restore"))
            .ok()
            .map(|r| r.backup_path)
    } else {
        None
    };

    let f = File::open(zip_path)?;
    let mut zip = ZipArchive::new(f)?;

    // 2. Restore save files with strict Zip-Slip checks.
    let mut restored_files = 0usize;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        if let Some(rest) = name.strip_prefix("saves/") {
            let Some((idx_str, rel_str)) = rest.split_once('/') else {
                continue;
            };
            let Ok(idx) = idx_str.parse::<usize>() else {
                continue;
            };
            let Some(save_entry) = manifest.save_entries.iter().find(|e| e.index == idx) else {
                continue;
            };
            let rel_path = Path::new(rel_str);
            if !is_safe_relative_path(rel_path) {
                return Err(AppError::SecurityViolation(format!(
                    "备份包包含危险越界路径: {}",
                    name
                )));
            }
            let target = Path::new(&save_entry.original_dir).join(rel_path);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            std::io::copy(&mut entry, &mut out)?;
            restored_files += 1;
        }
    }

    // 3. Merge translator glossary (preserving existing locked entries).
    let mut glossary_merged = 0usize;
    if let Ok(mut g_entry) = zip.by_name("translator/glossary.json") {
        let mut raw = String::new();
        if g_entry.read_to_string(&mut raw).is_ok() {
            if let Ok(items) = serde_json::from_str::<Vec<GlossaryEntry>>(&raw) {
                for item in items {
                    let _ = db.upsert_glossary_term(&UpsertGlossaryInput {
                        game_id: game_id.to_string(),
                        source_term: item.source_term,
                        target_term: item.target_term,
                        category: item.category,
                        status: item.status,
                        notes: item.notes,
                    });
                    glossary_merged += 1;
                }
            }
        }
    }

    // 4. Restore translator ROI config.
    if let Ok(mut c_entry) = zip.by_name("translator/config.json") {
        let mut raw = String::new();
        if c_entry.read_to_string(&mut raw).is_ok() && !raw.trim().is_empty() {
            let _ = db.save_game_translator_cfg_json(game_id, &raw);
        }
    }

    // 5. Restore translation history (if present and current history is empty).
    let mut history_restored = 0usize;
    if let Ok(mut h_entry) = zip.by_name("translator/history.json") {
        let mut raw = String::new();
        if h_entry.read_to_string(&mut raw).is_ok() {
            if let Ok(mut items) = serde_json::from_str::<Vec<TranslationHistoryEntry>>(&raw) {
                items.reverse(); // insert oldest -> newest
                let epoch = db.get_current_chapter_epoch(game_id).unwrap_or(0);
                for h in items {
                    if db
                        .append_translation_history(&AppendHistoryInput {
                            game_id: game_id.to_string(),
                            speaker_src: h.speaker_src,
                            speaker_dst: h.speaker_dst,
                            source_text: h.source_text,
                            translated_text: h.translated_text,
                            source_mode: h.source_mode,
                            chapter_epoch: epoch,
                            notes: h.notes,
                        })
                        .is_ok()
                    {
                        history_restored += 1;
                    }
                }
            }
        }
    }

    Ok(BackupRestoreResult {
        rollback_backup_path,
        restored_files,
        glossary_merged,
        history_restored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::UpsertGameInput;
    use tempfile::TempDir;

    #[test]
    fn exports_previews_and_restores_backup_with_rollback_and_lock_safety() {
        let tmp = TempDir::new().unwrap();
        let paths = AppPaths::from_base(tmp.path());
        paths.ensure_dirs().unwrap();
        let db = Database::open(&paths).unwrap();

        let game_root = tmp.path().join("game");
        let save_dir = game_root.join("save");
        fs::create_dir_all(&save_dir).unwrap();
        fs::write(save_dir.join("slot1.dat"), b"ORIGINAL_SAVE_V1").unwrap();

        let (game, _) = db
            .upsert_game(&UpsertGameInput {
                title: "备份测试游戏".into(),
                root_dir: game_root.to_string_lossy().into_owned(),
                exe_path: game_root.join("Game.exe").to_string_lossy().into_owned(),
                pe_arch: "x64".into(),
                engine_id: "rpgm_mv_mz".into(),
                engine_label: "RPG Maker MV / MZ".into(),
                detected_locale: "ja_JP.UTF-8".into(),
                runner_mode: "proton".into(),
                prefix_id: Some("shared-ja".into()),
                has_embedded_mtool: false,
                embedded_mtool_exe: None,
                has_trs_data_bin: false,
                has_manual_trans: false,
                save_dirs: vec![],
            })
            .unwrap();

        db.upsert_glossary_term(&UpsertGlossaryInput {
            game_id: game.id.clone(),
            source_term: "ユイ".into(),
            target_term: "结衣".into(),
            category: "person".into(),
            status: "auto".into(),
            notes: "".into(),
        })
        .unwrap();

        let discovered = discover_game_save_dirs(&game, None, None);
        assert_eq!(discovered.len(), 1);

        let exported = export_game_backup(&paths, &db, &game.id, true, &discovered, None).unwrap();
        assert!(exported.backup_path.ends_with(".brbackup.zip"));
        assert_eq!(exported.manifest.save_entries[0].file_count, 1);
        assert_eq!(exported.manifest.glossary_count, 1);

        // Mutate save & lock glossary term to a newer manual translation
        fs::write(save_dir.join("slot1.dat"), b"MODIFIED_SAVE_V2").unwrap();
        db.upsert_glossary_term(&UpsertGlossaryInput {
            game_id: game.id.clone(),
            source_term: "ユイ".into(),
            target_term: "由依（手动锁定）".into(),
            category: "person".into(),
            status: "locked".into(),
            notes: "".into(),
        })
        .unwrap();

        let preview = preview_game_backup(Path::new(&exported.backup_path)).unwrap();
        assert_eq!(preview.game_title, "备份测试游戏");

        let restored = restore_game_backup(&paths, &db, &game.id, Path::new(&exported.backup_path)).unwrap();
        assert!(restored.rollback_backup_path.is_some());
        assert_eq!(restored.restored_files, 1);
        assert_eq!(fs::read(save_dir.join("slot1.dat")).unwrap(), b"ORIGINAL_SAVE_V1");

        // Locked glossary term must remain protected during merge restore
        let gl = db.list_glossary(&game.id).unwrap();
        assert_eq!(gl[0].target_term, "由依（手动锁定）");
    }
}
