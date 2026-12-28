pub mod diagnose;
pub mod prefix;
pub mod toml_gen;

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::db::{now_unix, Database};
use crate::error::{AppError, AppResult};
use crate::launcher::diagnose::diagnose_exit_log;
use crate::launcher::prefix::ensure_prefix_and_link_fonts;
use crate::launcher::toml_gen::{build_umu_toml, merge_launch_env};
use crate::paths::AppPaths;
use crate::scanner::recipes::{find_recipe_by_id, load_recipes};

const MAX_LOGS_PER_GAME: usize = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchHandle {
    pub game_id: String,
    pub pid: u32,
    pub log_path: String,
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

#[derive(Clone, Default)]
pub struct GameLauncher {
    running: Arc<Mutex<HashMap<String, u32>>>,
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
            .unwrap_or(false)
    }

    pub async fn launch_game(
        &self,
        app: &AppHandle,
        paths: &AppPaths,
        db: &Database,
        builtin_recipes_dir: Option<&Path>,
        game_id: &str,
    ) -> AppResult<LaunchHandle> {
        if self.is_running(game_id) {
            return Err(AppError::Conflict("该游戏已在运行中".into()));
        }

        let game = db
            .get_game_by_id(game_id)?
            .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;

        let exe_path = PathBuf::from(&game.exe_path);
        if !exe_path.is_file() {
            return Err(AppError::NotFound(format!(
                "游戏主程序不存在: {}（请在高级设置中重新选择）",
                game.exe_path
            )));
        }

        // Check required runtimes (umu, proton, font).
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

        // Resolve and prepare shared/dedicated prefix + fonts.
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

        // Load recipe env presets and merge with strict precedence.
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
            .join(format!("{}-{}.toml", game.id, now_unix()));
        fs::write(&toml_path, &toml_content)?;

        // Prepare rotating log file.
        rotate_game_logs(&paths.logs_dir, &game.id, MAX_LOGS_PER_GAME - 1);
        let log_path = paths
            .logs_dir
            .join(format!("{}-{}.log", game.id, now_unix()));
        let mut log_file = File::create(&log_path)?;
        writeln!(log_file, "=== ButterRunner 启动日志 ===")?;
        writeln!(log_file, "游戏: {} ({})", game.title, game.engine_label)?;
        writeln!(log_file, "主程序: {}", exe_path.display())?;
        writeln!(log_file, "Prefix: {}", prefix_path.display())?;
        writeln!(log_file, "Proton: {}", proton_dir.display())?;
        writeln!(log_file, "umu-run: {}", umu_bin.display())?;
        writeln!(log_file, "TOML: {}", toml_path.display())?;
        writeln!(log_file, "--- 注入环境变量 ---")?;
        for (k, v) in &merged_env {
            writeln!(log_file, "{}={}", k, v)?;
        }
        writeln!(log_file, "--- 进程输出 ---")?;
        log_file.flush()?;

        let exe_dir = exe_path.parent().unwrap_or_else(|| Path::new(&game.root_dir));
        let mut cmd = Command::new(&umu_bin);
        cmd.arg("--config")
            .arg(&toml_path)
            .current_dir(exe_dir)
            .envs(&merged_env)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            AppError::Other(format!("启动 umu-run 失败 ({}): {}", umu_bin.display(), e))
        })?;
        let pid = child.id().unwrap_or(0);

        if let Ok(mut map) = self.running.lock() {
            map.insert(game.id.clone(), pid);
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

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let app_clone = app.clone();
        let db_clone = db.clone();
        let running_clone = self.running.clone();
        let gid = game.id.clone();
        let log_path_clone = log_path.clone();
        let log_writer = Arc::new(Mutex::new(log_file));
        let tail_lines = Arc::new(Mutex::new(Vec::<String>::new()));

        let push_line = {
            let app_c = app_clone.clone();
            let gid_c = gid.clone();
            let writer_c = log_writer.clone();
            let tail_c = tail_lines.clone();
            move |line: String, is_stderr: bool| {
                if let Ok(mut w) = writer_c.lock() {
                    let prefix = if is_stderr { "[stderr] " } else { "" };
                    let _ = writeln!(w, "{}{}", prefix, line);
                }
                if let Ok(mut t) = tail_c.lock() {
                    t.push(line.clone());
                    if t.len() > 200 {
                        let excess = t.len() - 200;
                        t.drain(0..excess);
                    }
                }
                let _ = app_c.emit(
                    "game://log",
                    GameLogEvent {
                        game_id: gid_c.clone(),
                        line,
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
            let _ = db_clone.add_play_time(&gid, elapsed_secs);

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
                let _ = writeln!(w, "\n=== 进程已退出 (code={:?}, 用时={}s) ===", exit_code, elapsed_secs);
                if let Some(ref d) = diagnosis {
                    let _ = writeln!(w, "诊断提示: {}", d);
                }
            }

            let state = match exit_code {
                Some(0) => "exited",
                _ => "failed",
            };

            let _ = app_clone.emit(
                "game://status",
                GameStatusEvent {
                    game_id: gid,
                    status: state.into(),
                    exit_code,
                    pid: None,
                    log_path: Some(log_path_clone.to_string_lossy().to_string()),
                    diagnosis,
                    play_time_added_secs: elapsed_secs,
                },
            );
        });

        Ok(LaunchHandle {
            game_id: game.id,
            pid,
            log_path: log_path_str,
        })
    }

    /// Terminate only the specific tracked PID (SIGTERM, then SIGKILL fallback). Never uses pkill.
    pub async fn stop_game(&self, game_id: &str) -> AppResult<()> {
        let pid = self
            .running
            .lock()
            .ok()
            .and_then(|m| m.get(game_id).copied())
            .ok_or_else(|| AppError::NotFound("该游戏当前未在运行中".into()))?;

        if pid == 0 {
            return Err(AppError::Other("无效的游戏进程 PID".into()));
        }

        unsafe {
            libc::kill(pid as i32, libc::SIGTERM);
        }

        let running_clone = self.running.clone();
        let gid = game_id.to_string();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(4)).await;
            let still_running = running_clone
                .lock()
                .ok()
                .and_then(|m| m.get(&gid).copied())
                == Some(pid);
            if still_running {
                unsafe {
                    libc::kill(pid as i32, libc::SIGKILL);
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
