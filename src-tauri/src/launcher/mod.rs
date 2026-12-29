pub mod diagnose;
pub mod env_clean;
pub mod native;
pub mod prefix;
pub mod toml_gen;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::db::{now_unix, Database, GameRecord};
use crate::error::{AppError, AppResult};
use crate::launcher::diagnose::diagnose_exit_log;
use crate::launcher::env_clean::sanitize_tokio_command;
use crate::launcher::native::{
    build_easyrpg_plan, build_mkxp_z_plan, build_nwjs_plan, build_renpy_plan,
    ensure_native_fontconfig, find_bundled_renpy_sh, NativeLaunchPlan,
};
use crate::launcher::prefix::ensure_prefix_and_link_fonts;
use crate::launcher::toml_gen::{build_umu_toml, merge_launch_env};
use crate::mtool::companion::build_companion_launch_plan;
use crate::mtool::linux_to_wine_path;
use crate::paths::AppPaths;
use crate::scanner::pe::inspect_pe_file;
use crate::scanner::recipes::{find_recipe_by_id, load_recipes};

const MAX_LOGS_PER_GAME: usize = 5;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LaunchOptions {
    #[serde(default)]
    pub with_embedded_mtool: bool,
    #[serde(default)]
    pub companion_profile_id: Option<String>,
    #[serde(default)]
    pub force_proton: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchHandle {
    pub game_id: String,
    pub pid: u32,
    pub companion_pid: Option<u32>,
    pub log_path: String,
    pub runner_used: String,
    pub game_wine_path: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameStatusEvent {
    pub game_id: String,
    pub status: String, // "running" | "exited" | "failed"
    pub exit_code: Option<i32>,
    pub pid: Option<u32>,
    pub log_path: Option<String>,
    pub diagnosis: Option<String>,
    pub play_time_added_secs: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GameLogEvent {
    pub game_id: String,
    pub line: String,
    pub is_stderr: bool,
}

#[derive(Debug, Clone)]
struct RunningSession {
    primary_pid: u32,
    companion_pid: Option<u32>,
}

#[derive(Clone, Default)]
pub struct GameLauncher {
    running: Arc<Mutex<HashMap<String, RunningSession>>>,
}

impl GameLauncher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn running_game_ids(&self) -> Vec<String> {
        self.running
            .lock()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn is_running(&self, game_id: &str) -> bool {
        self.running
            .lock()
            .map(|m| m.contains_key(game_id))
            .unwrap_or_default()
    }

    pub async fn launch_game(
        &self,
        app: &AppHandle,
        paths: &AppPaths,
        db: &Database,
        builtin_recipes_dir: Option<&Path>,
        game_id: &str,
        options: LaunchOptions,
    ) -> AppResult<LaunchHandle> {
        if self.is_running(game_id) {
            return Err(AppError::Conflict("该游戏已在运行中".into()));
        }

        let game = db
            .get_game_by_id(game_id)?
            .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;

        let use_companion = options.with_embedded_mtool || options.companion_profile_id.is_some();

        // Dispatch to native Linux runner when selected and no companion/force_proton override is active.
        if !use_companion && !options.force_proton && game.runner_mode != "proton" {
            return self
                .launch_native(app, paths, db, &game)
                .await;
        }

        // Dispatch to Proton (with optional same-prefix companion MTool/LunaTranslator).
        self.launch_proton(app, paths, db, builtin_recipes_dir, &game, &options)
            .await
    }

    async fn launch_native(
        &self,
        app: &AppHandle,
        paths: &AppPaths,
        db: &Database,
        game: &GameRecord,
    ) -> AppResult<LaunchHandle> {
        let game_root = PathBuf::from(&game.root_dir);
        if !game_root.is_dir() {
            return Err(AppError::NotFound(format!(
                "游戏目录不存在: {}",
                game.root_dir
            )));
        }

        let fontconfig_path = ensure_native_fontconfig(paths).ok().flatten();
        let mode = game.runner_mode.as_str();

        // Ren'Py games with bundled Linux .sh do not need downloading Ren'Py SDK.
        let plan: NativeLaunchPlan = match mode {
            "native_nwjs" => {
                let rt = self.require_runtime_bin(db, "nwjs", "NW.js")?;
                build_nwjs_plan(
                    &rt,
                    &game_root,
                    &game.detected_locale,
                    &game.launch_args,
                    &game.env_overrides,
                    fontconfig_path.as_deref(),
                )?
            }
            "native_easyrpg" => {
                let rt = self.require_runtime_bin(db, "easyrpg", "EasyRPG Player")?;
                build_easyrpg_plan(
                    &rt,
                    &game_root,
                    &game.detected_locale,
                    &game.launch_args,
                    &game.env_overrides,
                    fontconfig_path.as_deref(),
                )?
            }
            "native_mkxp_z" => {
                let rt = self.require_runtime_bin(db, "mkxp_z", "mkxp-z")?;
                let cfg_path = paths
                    .launch_configs_dir
                    .join(format!("{}-mkxp.json", game.id));
                build_mkxp_z_plan(
                    &rt,
                    &game_root,
                    &cfg_path,
                    &game.detected_locale,
                    &game.launch_args,
                    &game.env_overrides,
                    fontconfig_path.as_deref(),
                )?
            }
            "native_renpy" => {
                let bundled = find_bundled_renpy_sh(&game_root);
                let sdk_path = if bundled.is_some() {
                    None
                } else {
                    Some(self.require_runtime_bin(db, "renpy", "Ren'Py SDK")?)
                };
                build_renpy_plan(
                    sdk_path.as_deref(),
                    &game_root,
                    &game.detected_locale,
                    &game.launch_args,
                    &game.env_overrides,
                    fontconfig_path.as_deref(),
                )?
            }
            _ => {
                return Err(AppError::InvalidInput(format!("未知的运行模式: {}", mode)));
            }
        };

        rotate_game_logs(&paths.logs_dir, &game.id, MAX_LOGS_PER_GAME - 1);
        let log_path = paths
            .logs_dir
            .join(format!("{}-{}.log", game.id, now_unix()));
        let mut log_file = File::create(&log_path)?;
        writeln!(log_file, "=== ButterRunner 原生启动日志 ===")?;
        writeln!(log_file, "游戏: {} ({})", game.title, game.engine_label)?;
        writeln!(log_file, "运行模式: {}", mode)?;
        writeln!(log_file, "程序: {}", plan.program.display())?;
        writeln!(log_file, "参数: {:?}", plan.args)?;
        writeln!(log_file, "工作目录: {}", plan.cwd.display())?;
        writeln!(log_file, "--- 进程输出 ---")?;
        log_file.flush()?;

        let mut cmd = Command::new(&plan.program);
        sanitize_tokio_command(&mut cmd);
        cmd.args(&plan.args)
            .current_dir(&plan.cwd)
            .envs(&plan.env)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = cmd.spawn().map_err(|e| {
            AppError::Other(format!(
                "启动原生运行时失败 ({}): {}",
                plan.program.display(),
                e
            ))
        })?;
        let pid = child.id().unwrap_or(0);

        if let Ok(mut map) = self.running.lock() {
            map.insert(
                game.id.clone(),
                RunningSession {
                    primary_pid: pid,
                    companion_pid: None,
                },
            );
        }
        let _ = db.record_game_launch(&game.id);

        let log_path_str = log_path.to_string_lossy().to_string();
        let _ = app.emit(
            "game://status",
            GameStatusEvent {
                game_id: game.id.clone(),
                status: "running".into(),
                exit_code: None,
                pid: Some(pid),
                log_path: Some(log_path_str.clone()),
                diagnosis: None,
                play_time_added_secs: 0,
            },
        );

        let warning = if plan.warnings.is_empty() {
            None
        } else {
            Some(plan.warnings.join(" "))
        };

        self.spawn_monitor(
            app.clone(),
            db.clone(),
            game.id.clone(),
            child,
            log_file,
            log_path,
            "",
        );

        Ok(LaunchHandle {
            game_id: game.id.clone(),
            pid,
            companion_pid: None,
            log_path: log_path_str,
            runner_used: mode.to_string(),
            game_wine_path: None,
            warning,
        })
    }

    fn require_runtime_bin(&self, db: &Database, kind: &str, label: &str) -> AppResult<PathBuf> {
        let rt = db.get_default_runtime_by_kind(kind)?.ok_or_else(|| {
            AppError::MissingRuntimes {
                message: format!("尚未安装 {}，请前往“运行时管家”下载或导入本地运行时。", label),
                missing: vec![kind.to_string()],
            }
        })?;
        let p = PathBuf::from(&rt.install_path);
        if !p.exists() {
            return Err(AppError::MissingRuntimes {
                message: format!("{} 文件不存在 ({})，请重新安装。", label, p.display()),
                missing: vec![kind.to_string()],
            });
        }
        Ok(p)
    }

    async fn launch_proton(
        &self,
        app: &AppHandle,
        paths: &AppPaths,
        db: &Database,
        builtin_recipes_dir: Option<&Path>,
        game: &GameRecord,
        options: &LaunchOptions,
    ) -> AppResult<LaunchHandle> {
        let exe_path = PathBuf::from(&game.exe_path);
        if !exe_path.is_file() {
            return Err(AppError::NotFound(format!(
                "游戏主程序不存在: {}（请在高级设置中重新选择）",
                game.exe_path
            )));
        }

        let (umu_bin, proton_dir) = self.require_proton_stack(db, game)?;

        let prefix_id = game.prefix_id.clone().unwrap_or_else(|| {
            if game.detected_locale == "zh_CN.UTF-8" {
                "shared-zh".into()
            } else {
                "shared-ja".into()
            }
        });
        let prefix_path = match db.get_prefix(&prefix_id)? {
            Some(p) => PathBuf::from(p.path),
            None => {
                if prefix_id == "shared-zh" {
                    paths.shared_prefix_zh()
                } else {
                    paths.shared_prefix_ja()
                }
            }
        };

        let linked = ensure_prefix_and_link_fonts(&prefix_path, &paths.fonts_dir)?;
        if linked > 0 {
            let _ = db.mark_prefix_fonts_linked(&prefix_id, true);
        }

        let recipes = load_recipes(builtin_recipes_dir, Some(&paths.user_recipes_dir))?;
        let recipe_env = find_recipe_by_id(&recipes, &game.engine_id)
            .map(|r| r.proton_preset.env.clone())
            .unwrap_or_default();
        let settings = db.get_app_settings()?;
        let merged_env = merge_launch_env(
            &game.detected_locale,
            &recipe_env,
            &game.env_overrides,
            Some(&settings),
        );

        // Determine if launching with an embedded or external companion tool.
        let companion_info: Option<(PathBuf, String, String, Vec<String>)> =
            if options.with_embedded_mtool {
                let tool_str = game
                    .embedded_mtool_exe
                    .as_deref()
                    .ok_or_else(|| AppError::NotFound("未检测到内置 MTool 可执行文件".into()))?;
                let tool_path = PathBuf::from(tool_str);
                if !tool_path.is_file() {
                    return Err(AppError::NotFound(format!(
                        "内置 MTool 文件不存在: {}",
                        tool_path.display()
                    )));
                }
                let arch = inspect_pe_file(&tool_path).arch;
                Some((tool_path, arch, "mtool".into(), Vec::new()))
            } else if let Some(ref pid) = options.companion_profile_id {
                let profile = db
                    .get_mtool_profile(pid)?
                    .ok_or_else(|| AppError::NotFound(format!("外置汉化工具配置不存在: {}", pid)))?;
                let tool_path = PathBuf::from(&profile.exe_path);
                if !tool_path.is_file() {
                    return Err(AppError::NotFound(format!(
                        "外置汉化工具文件不存在: {}",
                        tool_path.display()
                    )));
                }
                Some((
                    tool_path,
                    profile.pe_arch,
                    profile.tool_kind,
                    profile.default_args,
                ))
            } else {
                None
            };

        let game_wine_path = Some(linux_to_wine_path(&exe_path));
        rotate_game_logs(&paths.logs_dir, &game.id, MAX_LOGS_PER_GAME - 1);
        let ts = now_unix();
        let log_path = paths.logs_dir.join(format!("{}-{}.log", game.id, ts));
        let mut log_file = File::create(&log_path)?;
        writeln!(log_file, "=== ButterRunner 启动日志 ===")?;
        writeln!(log_file, "游戏: {} ({})", game.title, game.engine_label)?;
        writeln!(log_file, "主程序: {}", exe_path.display())?;
        writeln!(log_file, "Wine 路径: {}", game_wine_path.as_deref().unwrap_or(""))?;
        writeln!(log_file, "Prefix: {}", prefix_path.display())?;
        writeln!(log_file, "Proton: {}", proton_dir.display())?;
        writeln!(log_file, "umu-run: {}", umu_bin.display())?;

        if let Some((tool_exe, tool_arch, tool_kind, tool_args)) = companion_info {
            let plan = build_companion_launch_plan(
                &prefix_path,
                &proton_dir,
                &exe_path,
                &game.pe_arch,
                &game.launch_args,
                &tool_exe,
                &tool_arch,
                &tool_kind,
                &tool_args,
                &merged_env,
            )?;

            let tool_toml_path = paths
                .launch_configs_dir
                .join(format!("{}-{}-tool.toml", game.id, ts));
            let game_toml_path = paths
                .launch_configs_dir
                .join(format!("{}-{}-game.toml", game.id, ts));
            fs::write(&tool_toml_path, &plan.tool_toml)?;
            fs::write(&game_toml_path, &plan.game_toml)?;

            writeln!(log_file, "伴随工具: {} ({})", plan.tool_exe.display(), tool_kind)?;
            if let Some(ref w) = plan.arch_warning {
                writeln!(log_file, "架构警告: {}", w)?;
            }
            writeln!(log_file, "--- 进程输出 ---")?;
            log_file.flush()?;

            let tool_dir = plan.tool_exe.parent().unwrap_or_else(|| Path::new(&game.root_dir));
            let mut tool_cmd = Command::new(&umu_bin);
            sanitize_tokio_command(&mut tool_cmd);
            tool_cmd
                .arg("--config")
                .arg(&tool_toml_path)
                .current_dir(tool_dir)
                .envs(&plan.env)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let mut tool_child = tool_cmd.spawn().map_err(|e| {
                AppError::Other(format!("启动伴随汉化工具失败: {}", e))
            })?;
            let companion_pid = tool_child.id();

            // Wait briefly so the shared wineserver initializes before launching the main game.
            tokio::time::sleep(Duration::from_millis(1500)).await;

            let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new(&game.root_dir));
            let mut game_cmd = Command::new(&umu_bin);
            sanitize_tokio_command(&mut game_cmd);
            game_cmd
                .arg("--config")
                .arg(&game_toml_path)
                .current_dir(exe_dir)
                .envs(&plan.env)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let game_child = game_cmd.spawn().map_err(|e| {
                if let Some(cpid) = companion_pid {
                    unsafe { libc::kill(cpid as i32, libc::SIGTERM) };
                }
                AppError::Other(format!("启动主游戏失败: {}", e))
            })?;
            let primary_pid = game_child.id().unwrap_or(0);

            if let Ok(mut map) = self.running.lock() {
                map.insert(
                    game.id.clone(),
                    RunningSession {
                        primary_pid,
                        companion_pid,
                    },
                );
            }
            let _ = db.record_game_launch(&game.id);

            let log_path_str = log_path.to_string_lossy().to_string();
            let _ = app.emit(
                "game://status",
                GameStatusEvent {
                    game_id: game.id.clone(),
                    status: "running".into(),
                    exit_code: None,
                    pid: Some(primary_pid),
                    log_path: Some(log_path_str.clone()),
                    diagnosis: None,
                    play_time_added_secs: 0,
                },
            );

            // Stream companion logs independently without ending the game session when MTool closes.
            let app_c = app.clone();
            let gid_c = game.id.clone();
            let t_out = tool_child.stdout.take();
            let t_err = tool_child.stderr.take();
            tokio::spawn(async move {
                if let Some(s) = t_out {
                    let app_i = app_c.clone();
                    let gid_i = gid_c.clone();
                    tokio::spawn(async move {
                        let mut reader = BufReader::new(s).lines();
                        while let Ok(Some(line)) = reader.next_line().await {
                            let _ = app_i.emit(
                                "game://log",
                                GameLogEvent {
                                    game_id: gid_i.clone(),
                                    line: format!("[MTool] {}", line),
                                    is_stderr: false,
                                },
                            );
                        }
                    });
                }
                if let Some(s) = t_err {
                    let app_i = app_c.clone();
                    let gid_i = gid_c.clone();
                    tokio::spawn(async move {
                        let mut reader = BufReader::new(s).lines();
                        while let Ok(Some(line)) = reader.next_line().await {
                            let _ = app_i.emit(
                                "game://log",
                                GameLogEvent {
                                    game_id: gid_i.clone(),
                                    line: format!("[MTool] {}", line),
                                    is_stderr: true,
                                },
                            );
                        }
                    });
                }
                let _ = tool_child.wait().await;
            });

            self.spawn_monitor(
                app.clone(),
                db.clone(),
                game.id.clone(),
                game_child,
                log_file,
                log_path,
                "[Game] ",
            );

            return Ok(LaunchHandle {
                game_id: game.id.clone(),
                pid: primary_pid,
                companion_pid,
                log_path: log_path_str,
                runner_used: "proton_companion".into(),
                game_wine_path,
                warning: plan.arch_warning,
            });
        }

        // Standard single Proton launch
        let toml_content = build_umu_toml(
            &prefix_path,
            &proton_dir,
            &exe_path,
            "0",
            &game.launch_args,
            &merged_env,
        )?;
        let toml_path = paths
            .launch_configs_dir
            .join(format!("{}-{}.toml", game.id, ts));
        fs::write(&toml_path, &toml_content)?;

        writeln!(log_file, "TOML: {}", toml_path.display())?;
        writeln!(log_file, "--- 注入环境变量 ---")?;
        for (k, v) in &merged_env {
            writeln!(log_file, "{}={}", k, v)?;
        }
        writeln!(log_file, "--- 进程输出 ---")?;
        log_file.flush()?;

        let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new(&game.root_dir));
        let mut cmd = Command::new(&umu_bin);
        sanitize_tokio_command(&mut cmd);
        cmd.arg("--config")
            .arg(&toml_path)
            .current_dir(exe_dir)
            .envs(&merged_env)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = cmd.spawn().map_err(|e| {
            AppError::Other(format!("启动 umu-run 失败 ({}): {}", umu_bin.display(), e))
        })?;
        let pid = child.id().unwrap_or(0);

        if let Ok(mut map) = self.running.lock() {
            map.insert(
                game.id.clone(),
                RunningSession {
                    primary_pid: pid,
                    companion_pid: None,
                },
            );
        }
        let _ = db.record_game_launch(&game.id);

        let log_path_str = log_path.to_string_lossy().to_string();
        let _ = app.emit(
            "game://status",
            GameStatusEvent {
                game_id: game.id.clone(),
                status: "running".into(),
                exit_code: None,
                pid: Some(pid),
                log_path: Some(log_path_str.clone()),
                diagnosis: None,
                play_time_added_secs: 0,
            },
        );

        self.spawn_monitor(
            app.clone(),
            db.clone(),
            game.id.clone(),
            child,
            log_file,
            log_path,
            "",
        );

        Ok(LaunchHandle {
            game_id: game.id.clone(),
            pid,
            companion_pid: None,
            log_path: log_path_str,
            runner_used: "proton".into(),
            game_wine_path,
            warning: None,
        })
    }

    fn require_proton_stack(&self, db: &Database, game: &GameRecord) -> AppResult<(PathBuf, PathBuf)> {
        let umu_rt = db.get_default_runtime_by_kind("umu")?;
        let proton_rt = match game.runtime_override {
            Some(ref oid) => db.get_runtime_by_id(oid)?,
            None => db.get_default_runtime_by_kind("proton")?,
        };
        let font_rt = db.get_default_runtime_by_kind("font")?;

        let mut missing = Vec::new();
        if umu_rt.is_none() {
            missing.push("umu".to_string());
        }
        if proton_rt.is_none() {
            missing.push("proton".to_string());
        }
        if font_rt.is_none() {
            missing.push("font".to_string());
        }
        if !missing.is_empty() {
            return Err(AppError::MissingRuntimes {
                message: format!(
                    "首次启动需要下载缺失的运行组件（{}），请一键下载完成后再启动。",
                    missing
                        .iter()
                        .map(|m| match m.as_str() {
                            "umu" => "umu-launcher",
                            "proton" => "GE-Proton",
                            "font" => "开源中日文字体",
                            _ => m.as_str(),
                        })
                        .collect::<Vec<_>>()
                        .join("、")
                ),
                missing,
            });
        }

        let umu_bin = PathBuf::from(umu_rt.unwrap().install_path);
        let proton_dir = PathBuf::from(proton_rt.unwrap().install_path);
        if !umu_bin.is_file() {
            return Err(AppError::MissingRuntimes {
                message: "已记录的 umu-run 文件不存在，请重新下载 umu-launcher。".into(),
                missing: vec!["umu".into()],
            });
        }
        if !proton_dir.is_dir() {
            return Err(AppError::MissingRuntimes {
                message: "已记录的 GE-Proton 目录不存在，请重新下载 GE-Proton。".into(),
                missing: vec!["proton".into()],
            });
        }
        Ok((umu_bin, proton_dir))
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_monitor(
        &self,
        app: AppHandle,
        db: Database,
        gid: String,
        mut child: tokio::process::Child,
        log_file: File,
        log_path: PathBuf,
        line_prefix: &'static str,
    ) {
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let running_clone = self.running.clone();
        let log_writer = Arc::new(Mutex::new(log_file));
        let tail_lines = Arc::new(Mutex::new(Vec::<String>::new()));

        let push_line = {
            let app_c = app.clone();
            let gid_c = gid.clone();
            let writer_c = log_writer.clone();
            let tail_c = tail_lines.clone();
            move |line: String, is_stderr: bool| {
                let display = if line_prefix.is_empty() {
                    line
                } else {
                    format!("{}{}", line_prefix, line)
                };
                if let Ok(mut w) = writer_c.lock() {
                    let prefix = if is_stderr { "[stderr] " } else { "" };
                    let _ = writeln!(w, "{}{}", prefix, display);
                }
                if let Ok(mut t) = tail_c.lock() {
                    t.push(display.clone());
                    if t.len() > 200 {
                        let excess = t.len() - 200;
                        t.drain(0..excess);
                    }
                }
                let _ = app_c.emit(
                    "game://log",
                    GameLogEvent {
                        game_id: gid_c.clone(),
                        line: display,
                        is_stderr,
                    },
                );
            }
        };

        let out_task = stdout.map(|s| {
            let cb = push_line.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(s).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    cb(line, false);
                }
            })
        });

        let err_task = stderr.map(|s| {
            let cb = push_line.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(s).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    cb(line, true);
                }
            })
        });

        let started_at = Instant::now();
        tokio::spawn(async move {
            let status = child.wait().await;
            if let Some(t) = out_task {
                let _ = t.await;
            }
            if let Some(t) = err_task {
                let _ = t.await;
            }

            let elapsed_secs = started_at.elapsed().as_secs() as i64;
            let _ = db.add_play_time(&gid, elapsed_secs);

            if let Ok(mut map) = running_clone.lock() {
                map.remove(&gid);
            }

            let exit_code = status.ok().and_then(|s| s.code());
            let tail_text = tail_lines
                .lock()
                .map(|v| v.join("\n"))
                .unwrap_or_default();
            let diagnosis = diagnose_exit_log(&tail_text, exit_code);

            if let Ok(mut w) = log_writer.lock() {
                let _ = writeln!(
                    w,
                    "\n=== 进程已退出 (code={:?}, 用时={}s) ===",
                    exit_code, elapsed_secs
                );
                if let Some(ref d) = diagnosis {
                    let _ = writeln!(w, "诊断提示: {}", d);
                }
            }

            let state = match exit_code {
                Some(0) => "exited",
                _ => "failed",
            };

            let _ = app.emit(
                "game://status",
                GameStatusEvent {
                    game_id: gid,
                    status: state.into(),
                    exit_code,
                    pid: None,
                    log_path: Some(log_path.to_string_lossy().to_string()),
                    diagnosis,
                    play_time_added_secs: elapsed_secs,
                },
            );
        });
    }

    pub async fn run_winetricks(
        &self,
        app: &AppHandle,
        paths: &AppPaths,
        db: &Database,
        game_id: &str,
        verbs: &[String],
    ) -> AppResult<Vec<String>> {
        let clean_verbs: Vec<String> = verbs
            .iter()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .collect();
        if clean_verbs.is_empty() {
            return Err(AppError::InvalidInput("未指定要安装的 winetricks 组件".into()));
        }
        for v in &clean_verbs {
            if !v
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(AppError::InvalidInput(format!("非法的 winetricks 组件名: {}", v)));
            }
        }

        let game = db
            .get_game_by_id(game_id)?
            .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
        let (umu_bin, proton_dir) = self.require_proton_stack(db, &game)?;

        let prefix_id = game.prefix_id.clone().unwrap_or_else(|| "shared-ja".into());
        let prefix_path = match db.get_prefix(&prefix_id)? {
            Some(p) => PathBuf::from(p.path),
            None => paths.shared_prefix_ja(),
        };
        fs::create_dir_all(&prefix_path)?;

        let settings = db.get_app_settings()?;
        let mut env = merge_launch_env(&game.detected_locale, &Default::default(), &game.env_overrides, Some(&settings));
        env.insert("WINEPREFIX".into(), prefix_path.to_string_lossy().to_string());
        env.insert("PROTONPATH".into(), proton_dir.to_string_lossy().to_string());
        env.insert("GAMEID".into(), "0".into());

        let mut cmd = Command::new(&umu_bin);
        sanitize_tokio_command(&mut cmd);
        cmd.arg("winetricks")
            .args(&clean_verbs)
            .envs(&env)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            AppError::Other(format!("执行 umu-run winetricks 失败: {}", e))
        })?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let app_o = app.clone();
        let gid_o = game.id.clone();
        let t_out = stdout.map(|s| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(s).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let _ = app_o.emit(
                        "game://log",
                        GameLogEvent {
                            game_id: gid_o.clone(),
                            line: format!("[winetricks] {}", line),
                            is_stderr: false,
                        },
                    );
                }
            })
        });
        let app_e = app.clone();
        let gid_e = game.id.clone();
        let t_err = stderr.map(|s| {
            tokio::spawn(async move {
                let mut reader = BufReader::new(s).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let _ = app_e.emit(
                        "game://log",
                        GameLogEvent {
                            game_id: gid_e.clone(),
                            line: format!("[winetricks] {}", line),
                            is_stderr: true,
                        },
                    );
                }
            })
        });

        let status = child.wait().await?;
        if let Some(t) = t_out {
            let _ = t.await;
        }
        if let Some(t) = t_err {
            let _ = t.await;
        }
        if !status.success() {
            return Err(AppError::Other(format!(
                "winetricks 执行未成功（退出码 {:?}），请查看日志输出。",
                status.code()
            )));
        }

        db.record_prefix_winetricks(&prefix_id, &clean_verbs)?;
        Ok(clean_verbs)
    }

    /// Terminate only tracked PIDs (primary + optional companion). Never uses pkill.
    pub async fn stop_game(&self, game_id: &str) -> AppResult<()> {
        let session = self
            .running
            .lock()
            .ok()
            .and_then(|m| m.get(game_id).cloned())
            .ok_or_else(|| AppError::NotFound("该游戏当前未在运行中".into()))?;

        let mut pids = vec![session.primary_pid];
        if let Some(cpid) = session.companion_pid {
            pids.push(cpid);
        }

        for &pid in &pids {
            if pid > 0 {
                unsafe {
                    libc::kill(pid as i32, libc::SIGTERM);
                }
            }
        }

        let running_clone = self.running.clone();
        let gid = game_id.to_string();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(4)).await;
            let still_running = running_clone
                .lock()
                .ok()
                .and_then(|m| m.get(&gid).cloned());
            if let Some(sess) = still_running {
                if sess.primary_pid > 0 {
                    unsafe { libc::kill(sess.primary_pid as i32, libc::SIGKILL) };
                }
                if let Some(cpid) = sess.companion_pid {
                    if cpid > 0 {
                        unsafe { libc::kill(cpid as i32, libc::SIGKILL) };
                    }
                }
            }
        });

        Ok(())
    }
}

pub fn list_logs_for_game(logs_dir: &Path, game_id: &str) -> Vec<String> {
    let prefix = format!("{}-", game_id);
    let Ok(entries) = fs::read_dir(logs_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".log"))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    files
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect()
}

fn rotate_game_logs(logs_dir: &Path, game_id: &str, keep: usize) {
    let existing = list_logs_for_game(logs_dir, game_id);
    if existing.len() <= keep {
        return;
    }
    for old in existing.into_iter().skip(keep) {
        let _ = fs::remove_file(old);
    }
}
