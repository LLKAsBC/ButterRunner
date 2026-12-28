mod db;
mod error;
mod extractor;
mod launcher;
mod paths;
mod runtime;
mod scanner;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::db::{
    AppSettings, AppSettingsPatch, Database, GameConfigPatch, GameFilter, GameRecord, GameSummary,
    InstalledRuntime, PrefixRecord,
};
use crate::error::{AppError, AppResult};
use crate::extractor::{extract_archive as do_extract, preview_archive as do_preview, ArchivePreview, ExtractResult};
use crate::launcher::{list_logs_for_game, GameLauncher, LaunchHandle};
use crate::paths::AppPaths;
use crate::runtime::{RemoteRuntimeInfo, RuntimeManager};
use crate::scanner::mtool::detect_mtool_and_translation_files;
use crate::scanner::recipes::{find_builtin_recipes_dir, find_recipe_by_id, load_recipes};
use crate::scanner::{list_exe_candidates, scan_and_persist, ExeCandidate, ScanSummary};

struct AppState {
    paths: AppPaths,
    db: Database,
    runtime_mgr: RuntimeManager,
    launcher: GameLauncher,
    builtin_recipes_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
struct GameDetail {
    game: GameRecord,
    exe_candidates: Vec<ExeCandidate>,
    recipe_tips: String,
    recipe_env: BTreeMap<String, String>,
    prefixes: Vec<PrefixRecord>,
    is_running: bool,
    log_files: Vec<String>,
}

#[tauri::command]
async fn preview_archive(
    archive_path: String,
    encoding_override: Option<String>,
) -> AppResult<ArchivePreview> {
    tokio::task::spawn_blocking(move || {
        do_preview(Path::new(&archive_path), encoding_override.as_deref())
    })
    .await
    .map_err(|e| AppError::Other(format!("预览线程异常: {}", e)))?
}

#[tauri::command]
async fn extract_archive(
    archive_path: String,
    dest_dir: String,
    encoding: String,
) -> AppResult<ExtractResult> {
    tokio::task::spawn_blocking(move || {
        do_extract(Path::new(&archive_path), Path::new(&dest_dir), &encoding)
    })
    .await
    .map_err(|e| AppError::Other(format!("解压线程异常: {}", e)))?
}

#[tauri::command]
async fn scan_directory(
    state: State<'_, AppState>,
    root_path: String,
    recursive: bool,
) -> AppResult<ScanSummary> {
    let db = state.db.clone();
    let builtin = state.builtin_recipes_dir.clone();
    let user_dir = state.paths.user_recipes_dir.clone();
    tokio::task::spawn_blocking(move || {
        scan_and_persist(&db, Path::new(&root_path), recursive, builtin.as_deref(), Some(&user_dir))
    })
    .await
    .map_err(|e| AppError::Other(format!("扫描线程异常: {}", e)))?
}

#[tauri::command]
fn list_games(state: State<'_, AppState>, filter: Option<GameFilter>) -> AppResult<Vec<GameSummary>> {
    state.db.list_games(filter.as_ref())
}

#[tauri::command]
fn get_game_detail(state: State<'_, AppState>, game_id: String) -> AppResult<GameDetail> {
    build_game_detail(&state, &game_id)
}

fn build_game_detail(state: &AppState, game_id: &str) -> AppResult<GameDetail> {
    let game = state
        .db
        .get_game_by_id(game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let recipes = load_recipes(
        state.builtin_recipes_dir.as_deref(),
        Some(&state.paths.user_recipes_dir),
    )?;
    let recipe_opt = find_recipe_by_id(&recipes, &game.engine_id)
        .or_else(|| find_recipe_by_id(&recipes, "generic_win"));

    let (exe_candidates, recipe_tips, recipe_env) = if let Some(r) = recipe_opt {
        let root = Path::new(&game.root_dir);
        let cands = if root.is_dir() {
            let mtool = detect_mtool_and_translation_files(root);
            list_exe_candidates(root, r, &mtool.excluded_exes)
        } else {
            Vec::new()
        };
        (cands, r.proton_preset.tips.clone(), r.proton_preset.env.clone())
    } else {
        (Vec::new(), String::new(), BTreeMap::new())
    };

    let prefixes = state.db.list_prefixes()?;
    let is_running = state.launcher.is_running(game_id);
    let log_files = list_logs_for_game(&state.paths.logs_dir, game_id);

    Ok(GameDetail {
        game,
        exe_candidates,
        recipe_tips,
        recipe_env,
        prefixes,
        is_running,
        log_files,
    })
}

#[tauri::command]
fn update_game_config(
    state: State<'_, AppState>,
    game_id: String,
    patch: GameConfigPatch,
) -> AppResult<GameDetail> {
    state.db.update_game_config(&game_id, &patch)?;
    build_game_detail(&state, &game_id)
}

#[tauri::command]
fn delete_game(state: State<'_, AppState>, game_id: String) -> AppResult<()> {
    if state.launcher.is_running(&game_id) {
        return Err(AppError::Conflict("游戏正在运行中，请先停止运行后再移除".into()));
    }
    state.db.delete_game(&game_id)
}

#[tauri::command]
fn list_game_logs(state: State<'_, AppState>, game_id: String) -> Vec<String> {
    list_logs_for_game(&state.paths.logs_dir, &game_id)
}

#[tauri::command]
fn read_log_file(state: State<'_, AppState>, log_path: String) -> AppResult<String> {
    let target = PathBuf::from(&log_path);
    let canon_logs = fs::canonicalize(&state.paths.logs_dir).unwrap_or_else(|_| state.paths.logs_dir.clone());
    let canon_target = fs::canonicalize(&target)?;
    if !canon_target.starts_with(&canon_logs) {
        return Err(AppError::SecurityViolation("只允许读取 ButterRunner 日志目录内的文件".into()));
    }
    let content = fs::read_to_string(&canon_target)?;
    // Cap returned size for responsive UI
    if content.len() > 256 * 1024 {
        Ok(content[content.len() - 256 * 1024..].to_string())
    } else {
        Ok(content)
    }
}

#[tauri::command]
async fn list_available_runtimes(state: State<'_, AppState>) -> AppResult<Vec<RemoteRuntimeInfo>> {
    state.runtime_mgr.list_available_runtimes(&state.db).await
}

#[tauri::command]
fn list_installed_runtimes(state: State<'_, AppState>) -> AppResult<Vec<InstalledRuntime>> {
    state.db.list_runtimes()
}

#[tauri::command]
async fn install_runtime(
    app: AppHandle,
    state: State<'_, AppState>,
    runtime_id: String,
) -> AppResult<InstalledRuntime> {
    state
        .runtime_mgr
        .install_runtime(&app, &state.paths, &state.db, &runtime_id)
        .await
}

#[tauri::command]
fn set_default_runtime(state: State<'_, AppState>, runtime_id: String) -> AppResult<()> {
    state.db.set_default_runtime(&runtime_id)
}

#[tauri::command]
fn uninstall_runtime(state: State<'_, AppState>, runtime_id: String) -> AppResult<()> {
    state
        .runtime_mgr
        .uninstall_runtime(&state.paths, &state.db, &runtime_id)
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<LaunchHandle> {
    state
        .launcher
        .launch_game(
            &app,
            &state.paths,
            &state.db,
            state.builtin_recipes_dir.as_deref(),
            &game_id,
        )
        .await
}

#[tauri::command]
async fn stop_game(state: State<'_, AppState>, game_id: String) -> AppResult<()> {
    state.launcher.stop_game(&game_id).await
}

#[tauri::command]
fn get_running_games(state: State<'_, AppState>) -> Vec<String> {
    state.launcher.running_game_ids()
}

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> AppResult<AppSettings> {
    state.db.get_app_settings()
}

#[tauri::command]
fn update_settings(state: State<'_, AppState>, patch: AppSettingsPatch) -> AppResult<AppSettings> {
    state.db.update_app_settings(&patch)
}

#[tauri::command]
fn get_storage_paths(state: State<'_, AppState>) -> AppPaths {
    state.paths.clone()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let paths = AppPaths::from_xdg().map_err(|e| e.to_string())?;
            paths.ensure_dirs().map_err(|e| e.to_string())?;
            let db = Database::open(&paths).map_err(|e| e.to_string())?;
            let resource_dir = app.path().resource_dir().ok();
            let builtin_recipes_dir = find_builtin_recipes_dir(resource_dir.as_deref());

            app.manage(AppState {
                paths,
                db,
                runtime_mgr: RuntimeManager::new(),
                launcher: GameLauncher::new(),
                builtin_recipes_dir,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            preview_archive,
            extract_archive,
            scan_directory,
            list_games,
            get_game_detail,
            update_game_config,
            delete_game,
            list_game_logs,
            read_log_file,
            list_available_runtimes,
            list_installed_runtimes,
            install_runtime,
            set_default_runtime,
            uninstall_runtime,
            launch_game,
            stop_game,
            get_running_games,
            get_settings,
            update_settings,
            get_storage_paths,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ButterRunner");
}
