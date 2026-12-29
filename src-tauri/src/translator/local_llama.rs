use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;

use crate::db::{Database, TranslatorSettings};
use crate::error::{AppError, AppResult};
use crate::launcher::env_clean::sanitize_tokio_command;

#[derive(Debug, Clone, Serialize)]
pub struct LlamaServerStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub port: u16,
    pub model_path: Option<String>,
    pub force_cpu: bool,
    pub base_url: Option<String>,
    pub last_error: Option<String>,
}

struct RunningLlama {
    child: Child,
    pid: u32,
    port: u16,
    model_path: String,
    force_cpu: bool,
    binary_path: String,
}

#[derive(Default)]
struct InnerState {
    proc: Option<RunningLlama>,
    last_log: Vec<String>,
    last_error: Option<String>,
}

#[derive(Clone, Default)]
pub struct LocalLlamaManager {
    inner: Arc<Mutex<InnerState>>,
}

impl LocalLlamaManager {
    pub async fn status(&self) -> LlamaServerStatus {
        let mut guard = self.inner.lock().await;
        if let Some(ref mut running) = guard.proc {
            if let Ok(Some(_)) = running.child.try_wait() {
                guard.proc = None;
            }
        }
        match guard.proc {
            Some(ref r) => LlamaServerStatus {
                running: true,
                pid: Some(r.pid),
                port: r.port,
                model_path: Some(r.model_path.clone()),
                force_cpu: r.force_cpu,
                base_url: Some(format!("http://127.0.0.1:{}/v1", r.port)),
                last_error: guard.last_error.clone(),
            },
            None => LlamaServerStatus {
                running: false,
                pid: None,
                port: 0,
                model_path: None,
                force_cpu: true,
                base_url: None,
                last_error: guard.last_error.clone(),
            },
        }
    }

    pub fn resolve_binary(db: &Database) -> AppResult<PathBuf> {
        let runtimes = db.list_runtimes()?;
        let found = runtimes
            .iter()
            .filter(|r| r.kind == "llama_server")
            .max_by_key(|r| (r.is_default, r.installed_at));
        let Some(rt) = found else {
            return Err(AppError::InvalidInput(
                "尚未安装 llama-server 引擎。请前往“运行时管家”下载（推荐纯 CPU 版，0 显存占用），或手动导入本地 llama-server。".into(),
            ));
        };
        let p = PathBuf::from(&rt.install_path);
        if !p.is_file() {
            return Err(AppError::NotFound(format!(
                "llama-server 文件不存在: {}，请在运行时管家重新安装。",
                p.display()
            )));
        }
        Ok(p)
    }

    pub fn resolve_model_path(db: &Database, settings: &TranslatorSettings) -> AppResult<PathBuf> {
        let configured = settings.llama_model_path.trim();
        if !configured.is_empty() {
            let p = PathBuf::from(configured);
            if p.is_file() {
                return Ok(p);
            }
            return Err(AppError::NotFound(format!(
                "配置的 GGUF 模型文件不存在: {}",
                p.display()
            )));
        }
        let runtimes = db.list_runtimes()?;
        if let Some(rt) = runtimes
            .iter()
            .filter(|r| r.kind == "llm_model")
            .max_by_key(|r| (r.is_default, r.installed_at))
        {
            let p = PathBuf::from(&rt.install_path);
            if p.is_file() {
                return Ok(p);
            }
        }
        Err(AppError::InvalidInput(
            "尚未选择或下载 GGUF 翻译模型。请在“设置 → AI 翻译引擎”选择本地 .gguf 文件，或前往“运行时管家”下载迷你模型（Qwen2.5-0.5B / 1.5B）。".into(),
        ))
    }

    pub async fn start(
        &self,
        db: &Database,
        settings: &TranslatorSettings,
    ) -> AppResult<LlamaServerStatus> {
        let binary = Self::resolve_binary(db)?;
        let model = Self::resolve_model_path(db, settings)?;
        let model_str = model.to_string_lossy().to_string();
        let binary_str = binary.to_string_lossy().to_string();

        // Reuse existing server if config matches and process is alive.
        {
            let mut guard = self.inner.lock().await;
            if let Some(ref mut running) = guard.proc {
                let alive = matches!(running.child.try_wait(), Ok(None));
                if alive
                    && running.model_path == model_str
                    && running.port == settings.llama_port
                    && running.force_cpu == settings.llama_force_cpu
                    && running.binary_path == binary_str
                {
                    return Ok(LlamaServerStatus {
                        running: true,
                        pid: Some(running.pid),
                        port: running.port,
                        model_path: Some(running.model_path.clone()),
                        force_cpu: running.force_cpu,
                        base_url: Some(format!("http://127.0.0.1:{}/v1", running.port)),
                        last_error: None,
                    });
                }
            }
            if let Some(mut old) = guard.proc.take() {
                let _ = old.child.kill().await;
                let _ = old.child.wait().await;
            }
            guard.last_log.clear();
            guard.last_error = None;
        }

        let mut cmd = Command::new(&binary);
        sanitize_tokio_command(&mut cmd);

        // Allow llama-server to find sibling libllama.so / libggml.so libraries.
        if let Some(bin_dir) = binary.parent() {
            let ld = match std::env::var("LD_LIBRARY_PATH") {
                Ok(existing) if !existing.is_empty() => {
                    format!("{}:{}", bin_dir.display(), existing)
                }
                _ => bin_dir.display().to_string(),
            };
            cmd.env("LD_LIBRARY_PATH", ld);
            cmd.current_dir(bin_dir);
        }

        let ngl = if settings.llama_force_cpu { "0" } else { "99" };
        cmd.args([
            "-m",
            &model_str,
            "--host",
            "127.0.0.1",
            "--port",
            &settings.llama_port.to_string(),
            "--ctx-size",
            &settings.llama_ctx_size.to_string(),
            "-t",
            &settings.llama_threads.to_string(),
            "-ngl",
            ngl,
            "--log-disable",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

        let mut child = cmd.spawn().map_err(|e| {
            AppError::Other(format!("无法启动 llama-server ({}): {}", binary.display(), e))
        })?;
        let pid = child.id().unwrap_or(0);

        // Drain stdout/stderr into ring buffer for diagnostics.
        if let Some(stderr) = child.stderr.take() {
            let inner = self.inner.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut g = inner.lock().await;
                    g.last_log.push(line);
                    if g.last_log.len() > 40 {
                        let drop_n = g.last_log.len() - 40;
                        g.last_log.drain(0..drop_n);
                    }
                }
            });
        }
        if let Some(stdout) = child.stdout.take() {
            tokio::spawn(async move {
                let mut lines = BufReader::new(stdout).lines();
                while let Ok(Some(_)) = lines.next_line().await {}
            });
        }

        {
            let mut guard = self.inner.lock().await;
            guard.proc = Some(RunningLlama {
                child,
                pid,
                port: settings.llama_port,
                model_path: model_str.clone(),
                force_cpu: settings.llama_force_cpu,
                binary_path: binary_str,
            });
        }

        // Wait until /health returns 200 OK.
        let health_url = format!("http://127.0.0.1:{}/health", settings.llama_port);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()?;

        let mut ready = false;
        for _ in 0..90 {
            tokio::time::sleep(Duration::from_millis(250)).await;
            {
                let mut guard = self.inner.lock().await;
                if let Some(ref mut running) = guard.proc {
                    if let Ok(Some(status)) = running.child.try_wait() {
                        let tail = guard.last_log.join("\n");
                        let msg = format!(
                            "llama-server 启动后提前退出 ({})。{}",
                            status,
                            if tail.is_empty() {
                                "请检查模型文件是否损坏或内存是否足够。".into()
                            } else {
                                tail
                            }
                        );
                        guard.proc = None;
                        guard.last_error = Some(msg.clone());
                        return Err(AppError::Other(msg));
                    }
                } else {
                    break;
                }
            }
            if let Ok(resp) = client.get(&health_url).send().await {
                if resp.status().is_success() {
                    ready = true;
                    break;
                }
            }
        }

        if !ready {
            self.stop().await;
            let guard = self.inner.lock().await;
            let tail = guard.last_log.join("\n");
            let msg = format!(
                "等待 llama-server 就绪超时（端口 {}）。{}",
                settings.llama_port,
                if tail.is_empty() {
                    "请检查模型大小与端口是否被占用。".into()
                } else {
                    tail
                }
            );
            drop(guard);
            let mut g = self.inner.lock().await;
            g.last_error = Some(msg.clone());
            return Err(AppError::Other(msg));
        }

        Ok(self.status().await)
    }

    pub async fn stop(&self) {
        let mut guard = self.inner.lock().await;
        if let Some(mut running) = guard.proc.take() {
            let _ = running.child.kill().await;
            let _ = running.child.wait().await;
        }
    }

    pub async fn ensure_running_and_base_url(
        &self,
        db: &Database,
        settings: &TranslatorSettings,
    ) -> AppResult<String> {
        let st = self.start(db, settings).await?;
        st.base_url
            .ok_or_else(|| AppError::Other("llama-server 未返回可用地址".into()))
    }
}

#[allow(dead_code)]
pub fn is_valid_gguf_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("gguf"))
}
