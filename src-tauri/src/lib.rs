mod backup;
mod db;
mod error;
mod extractor;
mod launcher;
mod mtool;
mod paths;
mod runtime;
mod scanner;
mod translator;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::backup::{
    discover_game_save_dirs as do_discover_save_dirs,
    export_game_backup as do_export_game_backup, preview_game_backup as do_preview_game_backup,
    restore_game_backup as do_restore_game_backup, BackupExportResult, BackupManifest,
    BackupRestoreResult,
};
use crate::db::{
    AppSettings, AppSettingsPatch, ArchivePasswordEntry, CreateMtoolProfileInput, Database,
    GameConfigPatch, GameFilter, GameRecord, GameSummary, GlossaryEntry, InstalledRuntime,
    MtoolProfile, PrefixRecord, TranslationHistoryEntry, TranslatorSettings, UpsertGlossaryInput,
};
use crate::error::{AppError, AppResult};
use crate::extractor::{
    extract_archive as do_extract, preview_archive as do_preview, ArchivePreview, ExtractResult,
};
use crate::launcher::native::{check_runner_mode_change, find_bundled_renpy_sh, RunnerSwitchCheck};
use crate::launcher::prefix::ensure_prefix_and_link_fonts;
use crate::launcher::{list_logs_for_game, GameLauncher, LaunchHandle, LaunchOptions};
use crate::mtool::trans_files::{
    backup_translation_files as do_backup_trans, inspect_translation_files,
    list_translation_backups as do_list_backups, restore_translation_backup as do_restore_trans,
    TranslationBackupEntry, TranslationFilesStatus,
};
use crate::mtool::{inspect_unity_bepinex, linux_to_wine_path, UnityPluginStatus};
use crate::paths::AppPaths;
use crate::runtime::{RemoteRuntimeInfo, RuntimeManager};
use crate::scanner::cover::{
    extract_game_cover as do_extract_cover, read_cover_data_url, set_custom_cover,
};
use crate::scanner::mtool::detect_mtool_and_translation_files;
use crate::scanner::pe::inspect_pe_file;
use crate::scanner::recipes::{find_builtin_recipes_dir, find_recipe_by_id, load_recipes};
use crate::scanner::{list_exe_candidates, scan_and_persist, ExeCandidate, ScanSummary};
use crate::translator::brain::{
    batch_translate_manual_trans as do_batch_translate_mt, translate_turn as do_translate_turn,
    TranslateOutput, TranslateRequest,
};
use crate::translator::capture::{
    capture_and_translate_dialogue as do_capture_translate_dialogue,
    capture_and_translate_quick_area as do_capture_translate_quick_area, CaptureStatus,
    PreviewFrameResponse,
};
use crate::translator::clipboard::ClipboardWatchStatus;
use crate::translator::diff::{GameTranslatorConfig, NormalizedRoi};
use crate::translator::local_llama::LlamaServerStatus;
use crate::translator::overlay::{
    close_subtitle_overlay as do_close_overlay, open_subtitle_overlay as do_open_overlay,
    update_overlay_window_options as do_update_overlay_opts,
};
use crate::translator::secrets::{
    delete_api_key as do_delete_api_key, get_api_key_status as do_get_api_key_status,
    save_api_key as do_save_api_key, ApiKeyStatus,
};
use crate::translator::TranslatorState;

struct AppState {
    paths: AppPaths,
    db: Database,
    runtime_mgr: RuntimeManager,
    launcher: GameLauncher,
    translator: TranslatorState,
    builtin_recipes_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
struct GameDetail {
    game: GameRecord,
    exe_candidates: Vec<ExeCandidate>,
    recipe_tips: String,
    recipe_env: BTreeMap<String, String>,
    optional_winetricks: Vec<String>,
    available_native_runner: Option<String>,
    mtool_incompatible_native: bool,
    has_bundled_renpy_sh: bool,
    prefixes: Vec<PrefixRecord>,
    mtool_profiles: Vec<MtoolProfile>,
    embedded_mtool_arch: Option<String>,
    game_wine_path: String,
    unity_bepinex: UnityPluginStatus,
    translation_files: TranslationFilesStatus,
    translation_backups: Vec<TranslationBackupEntry>,
    is_running: bool,
    log_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct RunnerModeChangeResult {
    applied: bool,
    check: RunnerSwitchCheck,
    detail: Option<GameDetail>,
}

#[tauri::command]
async fn preview_archive(
    state: State<'_, AppState>,
    archive_path: String,
    encoding_override: Option<String>,
    password: Option<String>,
    auto_try_passwords: Option<bool>,
) -> AppResult<ArchivePreview> {
    let auto_try = auto_try_passwords.unwrap_or(true);
    let candidates: Vec<String> = if auto_try {
        state
            .db
            .list_archive_passwords()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.password)
            .collect()
    } else {
        Vec::new()
    };
    tokio::task::spawn_blocking(move || {
        do_preview(
            Path::new(&archive_path),
            encoding_override.as_deref(),
            password.as_deref(),
            &candidates,
            auto_try,
        )
    })
    .await
    .map_err(|e| AppError::Other(format!("预览线程异常: {}", e)))?
}

#[tauri::command]
async fn extract_archive(
    state: State<'_, AppState>,
    archive_path: String,
    dest_dir: String,
    encoding: String,
    password: Option<String>,
    auto_try_passwords: Option<bool>,
    save_password_on_success: Option<bool>,
) -> AppResult<ExtractResult> {
    let auto_try = auto_try_passwords.unwrap_or(true);
    let save_on_ok = save_password_on_success.unwrap_or(true);
    let candidates: Vec<String> = if auto_try {
        state
            .db
            .list_archive_passwords()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.password)
            .collect()
    } else {
        Vec::new()
    };
    let explicit_pwd = password.clone();
    let res = tokio::task::spawn_blocking(move || {
        do_extract(
            Path::new(&archive_path),
            Path::new(&dest_dir),
            &encoding,
            explicit_pwd.as_deref(),
            &candidates,
            auto_try,
        )
    })
    .await
    .map_err(|e| AppError::Other(format!("解压线程异常: {}", e)))??;

    // Record password hit or save newly provided password (never logged).
    if let Some(ref matched) = res.matched_password {
        if save_on_ok {
            let _ = state.db.add_archive_password(matched, "");
        }
        let _ = state.db.record_password_hit(matched);
    }

    Ok(res)
}

#[tauri::command]
fn list_archive_passwords(state: State<'_, AppState>) -> AppResult<Vec<ArchivePasswordEntry>> {
    state.db.list_archive_passwords()
}

#[tauri::command]
fn add_archive_password(
    state: State<'_, AppState>,
    password: String,
    note: String,
) -> AppResult<ArchivePasswordEntry> {
    state.db.add_archive_password(&password, &note)
}

#[tauri::command]
fn batch_add_archive_passwords(state: State<'_, AppState>, raw_text: String) -> AppResult<usize> {
    state.db.batch_add_archive_passwords(&raw_text)
}

#[tauri::command]
fn delete_archive_password(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.delete_archive_password(id)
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
    let covers_dir = state.paths.covers_dir.clone();
    tokio::task::spawn_blocking(move || {
        scan_and_persist(
            &db,
            Path::new(&root_path),
            recursive,
            builtin.as_deref(),
            Some(&user_dir),
            Some(&covers_dir),
        )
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

    let root = Path::new(&game.root_dir);
    let (
        exe_candidates,
        recipe_tips,
        recipe_env,
        optional_winetricks,
        available_native_runner,
        mtool_incompatible_native,
    ) = if let Some(r) = recipe_opt {
        let cands = if root.is_dir() {
            let mtool = detect_mtool_and_translation_files(root);
            list_exe_candidates(root, r, &mtool.excluded_exes)
        } else {
            Vec::new()
        };
        (
            cands,
            r.proton_preset.tips.clone(),
            r.proton_preset.env.clone(),
            r.proton_preset.optional_winetricks.clone(),
            r.native_runner.clone(),
            r.mtool_incompatible_native,
        )
    } else {
        (Vec::new(), String::new(), BTreeMap::new(), Vec::new(), None, false)
    };

    let embedded_mtool_arch = game
        .embedded_mtool_exe
        .as_deref()
        .map(Path::new)
        .filter(|p| p.is_file())
        .map(|p| inspect_pe_file(p).arch);

    let unity_bepinex = if game.engine_id == "unity" && root.is_dir() {
        inspect_unity_bepinex(root)
    } else {
        UnityPluginStatus::default()
    };

    let translation_files = if root.is_dir() {
        inspect_translation_files(root)
    } else {
        TranslationFilesStatus::default()
    };
    let translation_backups = do_list_backups(&state.paths.backups_dir, game_id);
    let has_bundled_renpy_sh = game.engine_id == "renpy" && find_bundled_renpy_sh(root).is_some();

    let prefixes = state.db.list_prefixes()?;
    let mtool_profiles = state.db.list_mtool_profiles()?;
    let game_wine_path = linux_to_wine_path(Path::new(&game.exe_path));
    let is_running = state.launcher.is_running(game_id);
    let log_files = list_logs_for_game(&state.paths.logs_dir, game_id);

    Ok(GameDetail {
        game,
        exe_candidates,
        recipe_tips,
        recipe_env,
        optional_winetricks,
        available_native_runner,
        mtool_incompatible_native,
        has_bundled_renpy_sh,
        prefixes,
        mtool_profiles,
        embedded_mtool_arch,
        game_wine_path,
        unity_bepinex,
        translation_files,
        translation_backups,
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
fn set_game_runner_mode(
    state: State<'_, AppState>,
    game_id: String,
    runner_mode: String,
    confirmed: bool,
) -> AppResult<RunnerModeChangeResult> {
    let valid = ["proton", "native_nwjs", "native_easyrpg", "native_mkxp_z", "native_renpy"];
    if !valid.contains(&runner_mode.as_str()) {
        return Err(AppError::InvalidInput(format!("不支持的运行模式: {}", runner_mode)));
    }
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let recipes = load_recipes(
        state.builtin_recipes_dir.as_deref(),
        Some(&state.paths.user_recipes_dir),
    )?;
    let recipe_opt = find_recipe_by_id(&recipes, &game.engine_id);
    let check = check_runner_mode_change(&game, recipe_opt, &runner_mode);

    if check.requires_confirmation && !confirmed {
        return Ok(RunnerModeChangeResult {
            applied: false,
            check,
            detail: None,
        });
    }

    state.db.set_game_runner_mode(&game_id, &runner_mode)?;
    let detail = build_game_detail(&state, &game_id)?;
    Ok(RunnerModeChangeResult {
        applied: true,
        check,
        detail: Some(detail),
    })
}

#[tauri::command]
fn switch_to_dedicated_prefix(state: State<'_, AppState>, game_id: String) -> AppResult<GameDetail> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let pfx_dir = state.paths.prefixes_dir.join(format!("game-{}", game.id));
    let _ = ensure_prefix_and_link_fonts(&pfx_dir, &state.paths.fonts_dir)?;
    let pfx = state.db.create_dedicated_prefix(
        &game.id,
        &game.title,
        &game.detected_locale,
        &pfx_dir.to_string_lossy(),
    )?;
    let _ = state.db.mark_prefix_fonts_linked(&pfx.id, true);
    state.db.update_game_config(
        &game.id,
        &GameConfigPatch {
            prefix_id: Some(pfx.id),
            ..Default::default()
        },
    )?;
    build_game_detail(&state, &game_id)
}

#[tauri::command]
async fn run_winetricks(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    verbs: Vec<String>,
) -> AppResult<Vec<String>> {
    state
        .launcher
        .run_winetricks(&app, &state.paths, &state.db, &game_id, &verbs)
        .await
}

#[tauri::command]
fn set_game_cover(
    state: State<'_, AppState>,
    game_id: String,
    image_path: String,
) -> AppResult<GameDetail> {
    let saved = set_custom_cover(&state.paths.covers_dir, &game_id, Path::new(&image_path))?;
    state.db.set_game_cover(&game_id, Some(&saved))?;
    build_game_detail(&state, &game_id)
}

#[tauri::command]
fn extract_game_cover(state: State<'_, AppState>, game_id: String) -> AppResult<GameDetail> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let extracted = do_extract_cover(
        &state.paths.covers_dir,
        &game.id,
        Path::new(&game.root_dir),
        Path::new(&game.exe_path),
    );
    if extracted.is_none() {
        return Err(AppError::NotFound("未能在游戏目录或主程序中找到可用封面/图标".into()));
    }
    state.db.set_game_cover(&game_id, extracted.as_deref())?;
    build_game_detail(&state, &game_id)
}

#[tauri::command]
fn get_cover_data_url(state: State<'_, AppState>, cover_path: String) -> AppResult<String> {
    read_cover_data_url(&state.paths.covers_dir, Path::new(&cover_path))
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
    let canon_logs =
        fs::canonicalize(&state.paths.logs_dir).unwrap_or_else(|_| state.paths.logs_dir.clone());
    let canon_target = fs::canonicalize(&target)?;
    if !canon_target.starts_with(&canon_logs) {
        return Err(AppError::SecurityViolation("只允许读取 ButterRunner 日志目录内的文件".into()));
    }
    let content = fs::read_to_string(&canon_target)?;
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
fn register_local_runtime(
    state: State<'_, AppState>,
    kind: String,
    name: String,
    version: String,
    path: String,
) -> AppResult<InstalledRuntime> {
    state
        .runtime_mgr
        .register_local_runtime(&state.db, &kind, &name, &version, &path)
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

// --- MTool / External Profiles & Translation Files ---

#[tauri::command]
fn list_mtool_profiles(state: State<'_, AppState>) -> AppResult<Vec<MtoolProfile>> {
    state.db.list_mtool_profiles()
}

#[tauri::command]
fn create_mtool_profile(
    state: State<'_, AppState>,
    name: String,
    tool_kind: String,
    exe_path: String,
    default_args: Vec<String>,
    is_default: bool,
) -> AppResult<MtoolProfile> {
    let p = Path::new(exe_path.trim());
    if !p.is_file() {
        return Err(AppError::NotFound(format!("工具文件不存在: {}", exe_path)));
    }
    let pe_arch = inspect_pe_file(p).arch;
    state.db.create_mtool_profile(&CreateMtoolProfileInput {
        name,
        tool_kind,
        exe_path,
        pe_arch,
        default_args,
        is_default,
    })
}

#[tauri::command]
fn delete_mtool_profile(state: State<'_, AppState>, profile_id: String) -> AppResult<()> {
    state.db.delete_mtool_profile(&profile_id)
}

#[tauri::command]
fn set_default_mtool_profile(state: State<'_, AppState>, profile_id: String) -> AppResult<()> {
    state.db.set_default_mtool_profile(&profile_id)
}

#[tauri::command]
fn get_translation_files_status(
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<TranslationFilesStatus> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    Ok(inspect_translation_files(Path::new(&game.root_dir)))
}

#[tauri::command]
fn backup_translation_files(
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<TranslationBackupEntry> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    do_backup_trans(
        &state.paths.backups_dir,
        &game.id,
        Path::new(&game.root_dir),
        None,
    )
}

#[tauri::command]
fn list_translation_backups(
    state: State<'_, AppState>,
    game_id: String,
) -> Vec<TranslationBackupEntry> {
    do_list_backups(&state.paths.backups_dir, &game_id)
}

#[tauri::command]
fn restore_translation_backup(
    state: State<'_, AppState>,
    game_id: String,
    backup_id: String,
) -> AppResult<Vec<String>> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    do_restore_trans(
        &state.paths.backups_dir,
        &game.id,
        Path::new(&game.root_dir),
        &backup_id,
    )
}

#[tauri::command]
fn get_wine_path(linux_path: String) -> String {
    linux_to_wine_path(Path::new(&linux_path))
}

#[tauri::command]
async fn launch_game(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    options: Option<LaunchOptions>,
) -> AppResult<LaunchHandle> {
    state
        .launcher
        .launch_game(
            &app,
            &state.paths,
            &state.db,
            state.builtin_recipes_dir.as_deref(),
            &game_id,
            options.unwrap_or_default(),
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

// --- Phase 3A: AI Translator, Local Llama, Offline ONNX MT, Glossary & Overlay ---

#[tauri::command]
fn get_translator_settings(state: State<'_, AppState>) -> AppResult<TranslatorSettings> {
    state.db.get_translator_settings()
}

#[tauri::command]
fn save_translator_settings(
    state: State<'_, AppState>,
    settings: TranslatorSettings,
) -> AppResult<TranslatorSettings> {
    state.db.save_translator_settings(&settings)
}

#[tauri::command]
fn get_api_key_status(state: State<'_, AppState>) -> ApiKeyStatus {
    do_get_api_key_status(&state.paths)
}

#[tauri::command]
fn save_api_key(state: State<'_, AppState>, api_key: String) -> AppResult<ApiKeyStatus> {
    do_save_api_key(&state.paths, &api_key)
}

#[tauri::command]
fn delete_api_key(state: State<'_, AppState>) -> AppResult<()> {
    do_delete_api_key(&state.paths)
}

#[tauri::command]
async fn translate_text(
    app: AppHandle,
    state: State<'_, AppState>,
    req: TranslateRequest,
) -> AppResult<TranslateOutput> {
    let out = do_translate_turn(
        &state.paths,
        &state.db,
        &state.translator.llama_mgr,
        &state.translator.onnx_engine,
        &req,
    )
    .await?;
    let _ = tauri::Emitter::emit(&app, "translator://subtitle", &out);
    Ok(out)
}

#[tauri::command]
fn list_glossary(state: State<'_, AppState>, game_id: String) -> AppResult<Vec<GlossaryEntry>> {
    state.db.list_glossary(&game_id)
}

#[tauri::command]
fn upsert_glossary_term(
    state: State<'_, AppState>,
    input: UpsertGlossaryInput,
) -> AppResult<GlossaryEntry> {
    state.db.upsert_glossary_term(&input)
}

#[tauri::command]
fn set_glossary_lock(state: State<'_, AppState>, id: i64, locked: bool) -> AppResult<()> {
    state.db.set_glossary_lock(id, locked)
}

#[tauri::command]
fn delete_glossary_term(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.db.delete_glossary_term(id)
}

#[tauri::command]
fn list_translation_history(
    state: State<'_, AppState>,
    game_id: String,
    limit: Option<usize>,
) -> AppResult<Vec<TranslationHistoryEntry>> {
    state.db.list_translation_history(&game_id, limit.unwrap_or(50))
}

#[tauri::command]
fn bump_chapter_epoch(state: State<'_, AppState>, game_id: String) -> AppResult<i64> {
    state.db.bump_chapter_epoch(&game_id)
}

#[tauri::command]
fn clear_translation_history(state: State<'_, AppState>, game_id: String) -> AppResult<()> {
    state.db.clear_translation_history(&game_id)
}

#[tauri::command]
async fn get_llama_server_status(state: State<'_, AppState>) -> AppResult<LlamaServerStatus> {
    Ok(state.translator.llama_mgr.status().await)
}

#[tauri::command]
async fn start_llama_server(state: State<'_, AppState>) -> AppResult<LlamaServerStatus> {
    let tcfg = state.db.get_translator_settings()?;
    state.translator.llama_mgr.start(&state.db, &tcfg).await
}

#[tauri::command]
async fn stop_llama_server(state: State<'_, AppState>) -> AppResult<LlamaServerStatus> {
    state.translator.llama_mgr.stop().await;
    Ok(state.translator.llama_mgr.status().await)
}

#[tauri::command]
async fn get_clipboard_watch_status(
    state: State<'_, AppState>,
) -> AppResult<ClipboardWatchStatus> {
    Ok(state.translator.clipboard.status().await)
}

#[tauri::command]
async fn set_clipboard_watch(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: Option<String>,
    enabled: bool,
) -> AppResult<ClipboardWatchStatus> {
    if enabled {
        let gid = game_id.ok_or_else(|| AppError::InvalidInput("启用剪贴板监听需要指定游戏".into()))?;
        state
            .translator
            .clipboard
            .start(
                app,
                state.paths.clone(),
                state.db.clone(),
                state.translator.llama_mgr.clone(),
                state.translator.onnx_engine.clone(),
                gid,
            )
            .await;
    } else {
        state.translator.clipboard.stop().await;
    }
    Ok(state.translator.clipboard.status().await)
}

#[tauri::command]
fn open_subtitle_overlay(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<Option<String>> {
    do_open_overlay(&app, &state.paths, &state.db, &game_id)
}

#[tauri::command]
fn close_subtitle_overlay(app: AppHandle) {
    do_close_overlay(&app);
}

#[tauri::command]
fn update_overlay_window_options(
    app: AppHandle,
    always_on_top: bool,
    click_through: bool,
) -> AppResult<Option<String>> {
    do_update_overlay_opts(&app, always_on_top, click_through)
}

#[tauri::command]
async fn batch_translate_manual_trans(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<usize> {
    use std::sync::atomic::Ordering;
    if state.translator.batch_running.swap(true, Ordering::SeqCst) {
        return Err(AppError::Conflict("已有批量翻译任务正在运行中".into()));
    }
    let res = do_batch_translate_mt(
        &app,
        &state.paths,
        &state.db,
        &state.translator.llama_mgr,
        &state.translator.onnx_engine,
        &state.translator.batch_cancel,
        &game_id,
    )
    .await;
    state.translator.batch_running.store(false, Ordering::SeqCst);
    res
}

#[tauri::command]
fn cancel_batch_translate_manual_trans(state: State<'_, AppState>) {
    use std::sync::atomic::Ordering;
    state.translator.batch_cancel.store(true, Ordering::SeqCst);
}

// --- Phase 4: Save & Translation Memory Backup/Restore ---

#[tauri::command]
fn discover_save_dirs(state: State<'_, AppState>, game_id: String) -> AppResult<Vec<String>> {
    let game = state
        .db
        .get_game_by_id(&game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let recipes = load_recipes(
        state.builtin_recipes_dir.as_deref(),
        Some(&state.paths.user_recipes_dir),
    )?;
    let recipe = find_recipe_by_id(&recipes, &game.engine_id);
    let prefix_path = game
        .prefix_id
        .as_deref()
        .and_then(|pid| state.db.get_prefix(pid).ok().flatten())
        .map(|p| PathBuf::from(p.path));
    Ok(do_discover_save_dirs(&game, recipe, prefix_path.as_deref()))
}

#[tauri::command]
fn export_game_backup(
    state: State<'_, AppState>,
    game_id: String,
    include_history: bool,
    save_dirs: Vec<String>,
) -> AppResult<BackupExportResult> {
    do_export_game_backup(
        &state.paths,
        &state.db,
        &game_id,
        include_history,
        &save_dirs,
        None,
    )
}

#[tauri::command]
fn preview_game_backup(zip_path: String) -> AppResult<BackupManifest> {
    do_preview_game_backup(Path::new(&zip_path))
}

#[tauri::command]
fn restore_game_backup(
    state: State<'_, AppState>,
    game_id: String,
    zip_path: String,
) -> AppResult<BackupRestoreResult> {
    do_restore_game_backup(&state.paths, &state.db, &game_id, Path::new(&zip_path))
}

// --- Phase 3B: Wayland Portal Capture, Dual ROI, Hotkeys, OCR & Quick Area ---

#[tauri::command]
fn get_game_translator_cfg(
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<GameTranslatorConfig> {
    let raw = state.db.get_game_translator_cfg_json(&game_id)?;
    Ok(GameTranslatorConfig::from_json_str(&raw))
}

#[tauri::command]
fn save_game_translator_cfg(
    state: State<'_, AppState>,
    game_id: String,
    cfg: GameTranslatorConfig,
) -> AppResult<GameTranslatorConfig> {
    let clean = cfg.sanitized();
    let json = serde_json::to_string(&clean)?;
    state.db.save_game_translator_cfg_json(&game_id, &json)?;
    Ok(clean)
}

#[tauri::command]
async fn start_window_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<CaptureStatus> {
    state
        .translator
        .capture_mgr
        .start(
            app,
            state.paths.clone(),
            state.db.clone(),
            state.translator.llama_mgr.clone(),
            state.translator.onnx_engine.clone(),
            state.translator.ocr_engine.clone(),
            game_id,
        )
        .await
}

#[tauri::command]
async fn stop_window_capture(state: State<'_, AppState>) -> AppResult<CaptureStatus> {
    state.translator.capture_mgr.stop().await;
    Ok(state.translator.capture_mgr.status().await)
}

#[tauri::command]
async fn get_capture_status(state: State<'_, AppState>) -> AppResult<CaptureStatus> {
    Ok(state.translator.capture_mgr.status().await)
}

#[tauri::command]
fn get_capture_preview_frame(state: State<'_, AppState>) -> AppResult<PreviewFrameResponse> {
    state.translator.capture_mgr.latest_frame_preview()
}

#[tauri::command]
async fn trigger_capture_translate_dialogue(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
) -> AppResult<TranslateOutput> {
    let out = do_capture_translate_dialogue(
        &state.translator.capture_mgr,
        &state.paths,
        &state.db,
        &state.translator.llama_mgr,
        &state.translator.onnx_engine,
        &state.translator.ocr_engine,
        &game_id,
        None,
    )
    .await?;
    let _ = tauri::Emitter::emit(&app, "translator://subtitle", &out);
    Ok(out)
}

#[tauri::command]
async fn trigger_quick_area_translate(
    app: AppHandle,
    state: State<'_, AppState>,
    game_id: String,
    roi: NormalizedRoi,
    use_vision: bool,
) -> AppResult<TranslateOutput> {
    let out = do_capture_translate_quick_area(
        &state.translator.capture_mgr,
        &state.paths,
        &state.db,
        &state.translator.llama_mgr,
        &state.translator.onnx_engine,
        &state.translator.ocr_engine,
        &game_id,
        roi,
        use_vision,
    )
    .await?;
    let _ = tauri::Emitter::emit(&app, "translator://subtitle", &out);
    Ok(out)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = match AppPaths::resolve_runtime().and_then(|p| {
        p.ensure_dirs()?;
        Ok(p)
    }) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("ButterRunner 初始化存储目录失败: {}", err);
            return;
        }
    };
    let webview_dir = paths.webview_dir.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            let db = Database::open(&paths).map_err(|e| e.to_string())?;
            let resource_dir = app.path().resource_dir().ok();
            let builtin_recipes_dir = find_builtin_recipes_dir(resource_dir.as_deref());

            app.manage(AppState {
                paths,
                db,
                runtime_mgr: RuntimeManager::new(),
                launcher: GameLauncher::new(),
                translator: TranslatorState::default(),
                builtin_recipes_dir,
            });

            tauri::WebviewWindowBuilder::new(
                app,
                "main",
                tauri::WebviewUrl::App("index.html".into()),
            )
            .title("ButterRunner")
            .inner_size(1200.0, 780.0)
            .min_inner_size(960.0, 640.0)
            .background_color(tauri::window::Color(2, 6, 23, 255))
            .data_directory(webview_dir)
            .build()?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            preview_archive,
            extract_archive,
            list_archive_passwords,
            add_archive_password,
            batch_add_archive_passwords,
            delete_archive_password,
            scan_directory,
            list_games,
            get_game_detail,
            update_game_config,
            set_game_runner_mode,
            switch_to_dedicated_prefix,
            run_winetricks,
            set_game_cover,
            extract_game_cover,
            get_cover_data_url,
            delete_game,
            list_game_logs,
            read_log_file,
            list_available_runtimes,
            list_installed_runtimes,
            install_runtime,
            register_local_runtime,
            set_default_runtime,
            uninstall_runtime,
            list_mtool_profiles,
            create_mtool_profile,
            delete_mtool_profile,
            set_default_mtool_profile,
            get_translation_files_status,
            backup_translation_files,
            list_translation_backups,
            restore_translation_backup,
            get_wine_path,
            launch_game,
            stop_game,
            get_running_games,
            get_settings,
            update_settings,
            get_storage_paths,
            get_translator_settings,
            save_translator_settings,
            get_api_key_status,
            save_api_key,
            delete_api_key,
            translate_text,
            list_glossary,
            upsert_glossary_term,
            set_glossary_lock,
            delete_glossary_term,
            list_translation_history,
            bump_chapter_epoch,
            clear_translation_history,
            get_llama_server_status,
            start_llama_server,
            stop_llama_server,
            get_clipboard_watch_status,
            set_clipboard_watch,
            open_subtitle_overlay,
            close_subtitle_overlay,
            update_overlay_window_options,
            batch_translate_manual_trans,
            cancel_batch_translate_manual_trans,
            get_game_translator_cfg,
            save_game_translator_cfg,
            start_window_capture,
            stop_window_capture,
            get_capture_status,
            get_capture_preview_frame,
            trigger_capture_translate_dialogue,
            trigger_quick_area_translate,
            discover_save_dirs,
            export_game_backup,
            preview_game_backup,
            restore_game_backup,
        ])
        .run(tauri::generate_context!())
        .expect("error while running ButterRunner");
}
