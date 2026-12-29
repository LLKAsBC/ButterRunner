pub mod cover;
pub mod mtool;
pub mod pe;
pub mod recipes;

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use crate::db::{Database, UpsertGameInput};
use crate::error::{AppError, AppResult};
use crate::scanner::mtool::detect_mtool_and_translation_files;
use crate::scanner::pe::inspect_pe_file;
use crate::scanner::recipes::{load_recipes, EngineRecipe};

const SKIP_SUBDIR_NAMES: &[&str] = &[
    "mtool",
    "mtool.app",
    "www",
    "data",
    "game",
    "renpy",
    "engine",
    "plugin",
    "plugins",
    "savedata",
    "save",
    "locales",
    "resources",
    "node_modules",
    ".git",
    "__macosx",
    "redist",
    "_commonredist",
    "directx",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExeCandidate {
    pub path: String,
    pub rel_path: String,
    pub arch: String,
    pub size_bytes: u64,
    pub score: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedGamePreview {
    pub game_id: String,
    pub title: String,
    pub root_dir: String,
    pub exe_path: String,
    pub engine_id: String,
    pub engine_label: String,
    pub detected_locale: String,
    pub has_embedded_mtool: bool,
    pub has_trs_data_bin: bool,
    pub has_manual_trans: bool,
    pub is_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSummary {
    pub root_path: String,
    pub total_found: usize,
    pub newly_added: usize,
    pub updated: usize,
    pub skipped_dirs: usize,
    pub games: Vec<ScannedGamePreview>,
}

fn build_globset(patterns: &[String]) -> GlobSet {
    let mut builder = GlobSetBuilder::new();
    for pat in patterns {
        let mut gb = GlobBuilder::new(pat);
        gb.case_insensitive(true);
        if let Ok(g) = gb.build() {
            builder.add(g);
        }
    }
    builder.build().unwrap_or_else(|_| GlobSet::empty())
}

fn collect_relative_entries(root: &Path, max_depth: usize) -> (Vec<String>, HashSet<String>) {
    let mut rel_files = Vec::new();
    let mut top_dirs = HashSet::new();

    for entry in WalkDir::new(root)
        .max_depth(max_depth)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        let path = entry.path();
        if path == root {
            continue;
        }
        let rel = match path.strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if entry.file_type().is_dir() {
            if rel.components().count() == 1 {
                top_dirs.insert(entry.file_name().to_string_lossy().to_ascii_lowercase());
            }
        } else if entry.file_type().is_file() {
            rel_files.push(rel_str);
        }
    }
    (rel_files, top_dirs)
}

fn file_exists_case_insensitive(rel_files: &[String], target: &str) -> bool {
    let t = target.replace('\\', "/").to_ascii_lowercase();
    rel_files.iter().any(|f| f.to_ascii_lowercase() == t)
}

fn recipe_matches(
    recipe: &EngineRecipe,
    rel_files: &[String],
    top_dirs: &HashSet<String>,
    exe_names_lower: &[String],
    pe_imports_lower: &[String],
) -> bool {
    let d = &recipe.detect;

    if !d.all_files.is_empty()
        && d.all_files
            .iter()
            .all(|f| file_exists_case_insensitive(rel_files, f))
    {
        return true;
    }

    if !d.any_files.is_empty()
        && d.any_files
            .iter()
            .any(|f| file_exists_case_insensitive(rel_files, f))
    {
        return true;
    }

    if !d.dir_names.is_empty()
        && d.dir_names
            .iter()
            .any(|dn| top_dirs.contains(&dn.to_ascii_lowercase()))
    {
        return true;
    }

    if !d.any_globs.is_empty() {
        let gs = build_globset(&d.any_globs);
        // Match full relative path against all patterns, and match basename ONLY for patterns without '/'.
        let file_only_globs: Vec<String> = d
            .any_globs
            .iter()
            .filter(|p| !p.contains('/'))
            .cloned()
            .collect();
        let file_only_gs = if file_only_globs.is_empty() {
            None
        } else {
            Some(build_globset(&file_only_globs))
        };

        if rel_files.iter().any(|rf| {
            if gs.is_match(rf) {
                return true;
            }
            if let Some(ref fgs) = file_only_gs {
                if !rf.contains('/') && fgs.is_match(rf) {
                    return true;
                }
            }
            false
        }) {
            return true;
        }
    }

    if !d.exe_contains.is_empty()
        && d.exe_contains.iter().any(|kw| {
            let k = kw.to_ascii_lowercase();
            exe_names_lower.iter().any(|e| e.contains(&k))
        })
    {
        return true;
    }

    if !d.pe_imports.is_empty()
        && d.pe_imports.iter().any(|imp| {
            let i = imp.to_ascii_lowercase();
            pe_imports_lower.iter().any(|p| p == &i)
        })
    {
        return true;
    }

    false
}

/// Rank executable candidates inside a game root directory.
pub fn list_exe_candidates(
    game_root: &Path,
    recipe: &EngineRecipe,
    excluded_mtool: &HashSet<PathBuf>,
) -> Vec<ExeCandidate> {
    let ignore_gs = build_globset(&recipe.exe_hints.ignore_globs);
    let prefer_gs = build_globset(&recipe.exe_hints.prefer_globs);
    let root_name_lower = game_root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut candidates = Vec::new();

    for entry in WalkDir::new(game_root)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !ext.eq_ignore_ascii_case("exe") {
            continue;
        }
        if excluded_mtool.contains(path) {
            continue;
        }
        let rel = match path.strip_prefix(game_root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let file_name = entry.file_name().to_string_lossy().to_string();
        let file_lower = file_name.to_ascii_lowercase();

        // Always exclude known MTool / installer / redist / crash handler names.
        if file_lower == "tool.exe"
            || file_lower == "mtool.exe"
            || file_lower.starts_with("mtool")
            || file_lower.starts_with("unins")
            || file_lower.starts_with("unitycrashhandler")
            || file_lower.starts_with("vc_redist")
            || file_lower.starts_with("dxwebsetup")
            || rel_str.to_ascii_lowercase().starts_with("mtool/")
            || rel_str.to_ascii_lowercase().contains("/mtool/")
            || rel_str.to_ascii_lowercase().contains("/_commonredist/")
        {
            continue;
        }

        if ignore_gs.is_match(&file_name) || ignore_gs.is_match(&rel_str) {
            continue;
        }

        let depth = rel.components().count();
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let pe = inspect_pe_file(path);

        let mut score = 0i32;
        if recipe
            .exe_hints
            .prefer_exact
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&file_name))
        {
            score += 120;
        }
        if prefer_gs.is_match(&file_name) || prefer_gs.is_match(&rel_str) {
            score += 20;
        }
        // Prefer root-level executables.
        score += match depth {
            1 => 60,
            2 => 25,
            3 => 10,
            _ => 0,
        };
        // Reward Unreal shipping binary explicitly.
        if file_lower.ends_with("-win64-shipping.exe") {
            score += 80;
        }
        // Reward exe name matching folder name.
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !root_name_lower.is_empty() && !stem.is_empty() {
            if stem == root_name_lower {
                score += 50;
            } else if root_name_lower.contains(&stem) || stem.contains(&root_name_lower) {
                score += 25;
            }
        }
        // Prefer reasonably large main executables over tiny stub launchers.
        if size_bytes >= 5 * 1024 * 1024 {
            score += 25;
        } else if size_bytes >= 1024 * 1024 {
            score += 15;
        } else if size_bytes >= 256 * 1024 {
            score += 5;
        }
        // Penalize helper keywords from recipe.
        for kw in &recipe.exe_hints.penalize_keywords {
            if file_lower.contains(&kw.to_ascii_lowercase()) {
                score -= 55;
            }
        }

        candidates.push(ExeCandidate {
            path: path.to_string_lossy().to_string(),
            rel_path: rel_str,
            arch: pe.arch,
            size_bytes,
            score,
        });
    }

    candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| b.size_bytes.cmp(&a.size_bytes)));
    candidates
}

fn contains_hiragana_or_katakana(text: &str) -> bool {
    text.chars()
        .any(|c| ('\u{3040}'..='\u{30FF}').contains(&c))
}

fn contains_cjk_ideograph(text: &str) -> bool {
    text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

fn infer_locale(
    game_root: &Path,
    rel_files: &[String],
    recipe: &EngineRecipe,
    has_localization: bool,
) -> &'static str {
    if has_localization {
        return "zh_CN.UTF-8";
    }
    let dir_name = game_root.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if contains_hiragana_or_katakana(dir_name) {
        return "ja_JP.UTF-8";
    }
    let lower_name = dir_name.to_ascii_lowercase();
    if lower_name.contains("汉化")
        || lower_name.contains("中文")
        || lower_name.contains("简中")
        || lower_name.contains("chs")
        || lower_name.contains("sc ")
        || lower_name.ends_with("sc")
        || lower_name.contains("_cn")
    {
        return "zh_CN.UTF-8";
    }
    if rel_files.iter().any(|f| {
        let l = f.to_ascii_lowercase();
        l.contains("汉化") || l.contains("中文说明") || l.contains("简体")
    }) {
        return "zh_CN.UTF-8";
    }
    if rel_files.iter().any(|f| contains_hiragana_or_katakana(f)) {
        return "ja_JP.UTF-8";
    }
    if contains_cjk_ideograph(dir_name) {
        // Without kana or explicit zh markers, respect recipe default (mostly ja_JP for VN/RPGM).
        if recipe.proton_preset.recommended_locale == "zh_CN.UTF-8" {
            return "zh_CN.UTF-8";
        }
        return "ja_JP.UTF-8";
    }

    match recipe.proton_preset.recommended_locale.as_str() {
        "zh_CN.UTF-8" => "zh_CN.UTF-8",
        "en_US.UTF-8" => "en_US.UTF-8",
        _ => "ja_JP.UTF-8",
    }
}

fn prefix_id_for_locale(locale: &str) -> &'static str {
    if locale == "zh_CN.UTF-8" {
        "shared-zh"
    } else {
        "shared-ja"
    }
}

fn inspect_game_dir(dir: &Path, recipes: &[EngineRecipe]) -> Option<UpsertGameInput> {
    // Only inspect immediate files + direct marker files (depth 3 max) so a parent library folder
    // does not accidentally absorb all child games via `any_globs` matching nested `*.xp3`/`*.exe`.
    let (rel_files, top_dirs) = collect_relative_entries(dir, 3);
    let has_direct_exe = rel_files
        .iter()
        .any(|f| !f.contains('/') && f.to_ascii_lowercase().ends_with(".exe"));
    if !has_direct_exe && !top_dirs.contains("renpy") {
        // Still allow Unreal Engine layout `<Project>/Binaries/Win64/*-Win64-Shipping.exe`
        let has_unreal_layout = rel_files
            .iter()
            .any(|f| f.to_ascii_lowercase().ends_with("-win64-shipping.exe"));
        if !has_unreal_layout {
            return None;
        }
    }

    let mtool = detect_mtool_and_translation_files(dir);
    let exe_names_lower: Vec<String> = rel_files
        .iter()
        .filter(|f| !f.contains('/') && f.to_ascii_lowercase().ends_with(".exe"))
        .map(|f| f.to_ascii_lowercase())
        .collect();

    // Try matching specific (priority > 0) recipes first without heavy PE parsing unless needed.
    let mut matched: Option<&EngineRecipe> = recipes
        .iter()
        .filter(|r| r.priority > 0)
        .find(|r| recipe_matches(r, &rel_files, &top_dirs, &exe_names_lower, &[]));

    // Fallback to generic_win only when the directory directly contains at least one non-MTool exe.
    if matched.is_none() {
        let has_direct_non_mtool_exe = rel_files.iter().any(|f| {
            if f.contains('/') {
                return false;
            }
            let lower = f.to_ascii_lowercase();
            lower.ends_with(".exe")
                && lower != "tool.exe"
                && !lower.starts_with("mtool")
                && !lower.starts_with("unins")
                && !lower.starts_with("vc_redist")
                && !lower.starts_with("dxwebsetup")
        });
        if has_direct_non_mtool_exe {
            matched = recipes.iter().find(|r| r.priority == 0);
        }
    }

    let recipe = matched?;
    let candidates = list_exe_candidates(dir, recipe, &mtool.excluded_exes);
    let best_exe = candidates.first()?;

    let title = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("未命名游戏")
        .to_string();

    let locale = infer_locale(dir, &rel_files, recipe, mtool.has_any_localization());
    let prefix_id = prefix_id_for_locale(locale).to_string();

    Some(UpsertGameInput {
        title,
        root_dir: dir.to_string_lossy().to_string(),
        exe_path: best_exe.path.clone(),
        pe_arch: best_exe.arch.clone(),
        engine_id: recipe.id.clone(),
        engine_label: recipe.name.clone(),
        detected_locale: locale.to_string(),
        runner_mode: "proton".into(),
        prefix_id: Some(prefix_id),
        has_embedded_mtool: mtool.has_embedded_mtool,
        embedded_mtool_exe: mtool.embedded_mtool_exe,
        has_trs_data_bin: mtool.has_trs_data_bin,
        has_manual_trans: mtool.has_manual_trans,
        save_dirs: recipe.save_hints.clone(),
    })
}

/// Recursively discover games under `root_dir`.
/// Once a folder is identified as a game root, scanning stops descending into it.
pub fn discover_games_in_dir(
    root_dir: &Path,
    recursive: bool,
    recipes: &[EngineRecipe],
) -> Vec<UpsertGameInput> {
    let mut found = Vec::new();
    let mut stack = vec![(root_dir.to_path_buf(), 0usize)];
    let max_dir_depth = if recursive { 5 } else { 1 };

    while let Some((dir, depth)) = stack.pop() {
        if let Some(game) = inspect_game_dir(&dir, recipes) {
            // If it matched a concrete engine (or we hit max depth / direct folder check),
            // treat this directory as a game boundary and DO NOT descend into its children.
            found.push(game);
            continue;
        }

        if depth >= max_dir_depth {
            continue;
        }

        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                if !e.file_type().ok()?.is_dir() {
                    return None;
                }
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with('.') || SKIP_SUBDIR_NAMES.contains(&name.as_str()) {
                    return None;
                }
                Some(p)
            })
            .collect();
        subdirs.sort();
        for sub in subdirs.into_iter().rev() {
            stack.push((sub, depth + 1));
        }
    }

    found
}

pub fn scan_and_persist(
    db: &Database,
    root_path: &Path,
    recursive: bool,
    builtin_recipes_dir: Option<&Path>,
    user_recipes_dir: Option<&Path>,
    covers_dir: Option<&Path>,
) -> AppResult<ScanSummary> {
    if !root_path.is_dir() {
        return Err(AppError::NotFound(format!(
            "扫描目录不存在: {}",
            root_path.display()
        )));
    }
    let recipes = load_recipes(builtin_recipes_dir, user_recipes_dir)?;
    let discovered = discover_games_in_dir(root_path, recursive, &recipes);
    db.upsert_scan_root(&root_path.to_string_lossy(), recursive)?;

    let mut newly_added = 0usize;
    let mut updated = 0usize;
    let mut previews = Vec::with_capacity(discovered.len());

    for input in discovered {
        let (record, is_new) = db.upsert_game(&input)?;
        if record.cover_path.is_none() {
            if let Some(cdir) = covers_dir {
                if let Some(extracted) = crate::scanner::cover::extract_game_cover(
                    cdir,
                    &record.id,
                    Path::new(&record.root_dir),
                    Path::new(&record.exe_path),
                ) {
                    let _ = db.set_game_cover(&record.id, Some(&extracted));
                }
            }
        }
        if is_new {
            newly_added += 1;
        } else {
            updated += 1;
        }
        previews.push(ScannedGamePreview {
            game_id: record.id,
            title: record.title,
            root_dir: record.root_dir,
            exe_path: record.exe_path,
            engine_id: record.engine_id,
            engine_label: record.engine_label,
            detected_locale: record.detected_locale,
            has_embedded_mtool: record.has_embedded_mtool,
            has_trs_data_bin: record.has_trs_data_bin,
            has_manual_trans: record.has_manual_trans,
            is_new,
        });
    }

    Ok(ScanSummary {
        root_path: root_path.to_string_lossy().to_string(),
        total_found: previews.len(),
        newly_added,
        updated,
        skipped_dirs: 0,
        games: previews,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::recipes::find_builtin_recipes_dir;
    use tempfile::TempDir;

    fn touch(base: &Path, rel: &str, content: &[u8]) {
        let p = base.join(rel);
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(p, content).unwrap();
    }

    #[test]
    fn scans_all_engines_filters_junk_and_stops_descending() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path();

        // 1. Kirikiri game
        touch(root, "KirikiriGame/data.xp3", b"xp3");
        touch(root, "KirikiriGame/MyNovel.exe", &vec![0u8; 4096]);
        touch(root, "KirikiriGame/unins000.exe", &vec![0u8; 2048]);
        // Fake nested exe inside plugin/ should never become a separate game
        touch(root, "KirikiriGame/plugin/helper.exe", &vec![0u8; 1024]);

        // 2. RPGM MV with embedded MTool + TrsData.bin + ManualTransFile.json
        touch(root, "MVMToolGame/www/js/rpg_core.js", b"js");
        touch(root, "MVMToolGame/Game.exe", &vec![0u8; 8192]);
        touch(root, "MVMToolGame/Tool.exe", &vec![0u8; 16384]);
        touch(root, "MVMToolGame/TrsData.bin", b"trs");
        touch(root, "MVMToolGame/ManualTransFile.json", b"{}");

        // 3. RPGM MZ clean
        touch(root, "MZClean/js/rmmz_core.js", b"js");
        touch(root, "MZClean/Game.exe", &vec![0u8; 8192]);

        // 4. Ren'Py
        touch(root, "RenpyNovel/renpy/common.py", b"py");
        touch(root, "RenpyNovel/game/archive.rpa", b"rpa");
        touch(root, "RenpyNovel/RenpyNovel.exe", &vec![0u8; 4096]);

        // 5. Unity with UnityCrashHandler64.exe
        touch(root, "UnityDemo/UnityPlayer.dll", b"dll");
        touch(root, "UnityDemo/UnityCrashHandler64.exe", &vec![0u8; 20000]);
        touch(root, "UnityDemo/UnityDemo.exe", &vec![0u8; 4096]);

        // 6. Wolf RPG (include Game.ini to ensure it isn't misclassified as rpgm_rgss)
        touch(root, "WolfRPG/Data/BasicData.wolf", b"wolf");
        touch(root, "WolfRPG/Game.ini", b"[Game]");
        touch(root, "WolfRPG/Game.exe", &vec![0u8; 4096]);

        // 7. Generic Win with MTool/ subdirectory
        touch(root, "GenericWithMTool/PlayApp.exe", &vec![0u8; 4096]);
        touch(root, "GenericWithMTool/MTool/MTool.exe", &vec![0u8; 20000]);
        touch(root, "GenericWithMTool/unins000.exe", &vec![0u8; 2048]);

        let builtin = find_builtin_recipes_dir(None).expect("recipes dir exists");
        let recipes = load_recipes(Some(&builtin), None).unwrap();
        let found = discover_games_in_dir(root, true, &recipes);

        assert_eq!(found.len(), 7, "found games: {:?}", found.iter().map(|g| &g.title).collect::<Vec<_>>());

        let by_title = |name: &str| found.iter().find(|g| g.title == name).unwrap();

        let kr = by_title("KirikiriGame");
        assert_eq!(kr.engine_id, "kirikiri");
        assert!(kr.exe_path.ends_with("MyNovel.exe"));
        assert!(!kr.has_embedded_mtool);

        let mv = by_title("MVMToolGame");
        assert_eq!(mv.engine_id, "rpgm_mv_mz");
        assert!(mv.exe_path.ends_with("Game.exe"));
        assert!(mv.has_embedded_mtool);
        assert!(mv.embedded_mtool_exe.as_deref().unwrap().ends_with("Tool.exe"));
        assert!(mv.has_trs_data_bin);
        assert!(mv.has_manual_trans);
        assert_eq!(mv.detected_locale, "zh_CN.UTF-8");

        assert_eq!(by_title("MZClean").engine_id, "rpgm_mv_mz");
        assert_eq!(by_title("RenpyNovel").engine_id, "renpy");

        let unity = by_title("UnityDemo");
        assert_eq!(unity.engine_id, "unity");
        assert!(unity.exe_path.ends_with("UnityDemo.exe"));

        assert_eq!(by_title("WolfRPG").engine_id, "wolf_rpg");

        let gen = by_title("GenericWithMTool");
        assert_eq!(gen.engine_id, "generic_win");
        assert!(gen.exe_path.ends_with("PlayApp.exe"));
        assert!(gen.has_embedded_mtool);
        assert!(gen.embedded_mtool_exe.as_deref().unwrap().ends_with("MTool.exe"));
    }
}
