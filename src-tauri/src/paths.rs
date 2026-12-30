use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use serde::Serialize;

use crate::error::{AppError, AppResult};

pub const APP_DIR_NAME: &str = "ButterRunner";

#[derive(Debug, Clone, Serialize)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub state_dir: PathBuf,
    pub webview_dir: PathBuf,
    pub db_path: PathBuf,
    pub user_recipes_dir: PathBuf,
    pub runtimes_dir: PathBuf,
    pub fonts_dir: PathBuf,
    pub ocr_models_dir: PathBuf,
    pub mt_models_dir: PathBuf,
    pub llm_models_dir: PathBuf,
    pub prefixes_dir: PathBuf,
    pub covers_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub extract_tmp_dir: PathBuf,
    pub launch_configs_dir: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ResolveInputs {
    pub xdg_config_home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub xdg_cache_home: Option<PathBuf>,
    pub xdg_state_home: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

impl AppPaths {
    /// Resolve storage paths strictly following the Linux XDG Base Directory specification.
    /// External managers (such as AppImageDesk) may redirect storage via `XDG_*_HOME`.
    pub fn resolve_runtime() -> AppResult<Self> {
        let inputs = ResolveInputs {
            xdg_config_home: non_empty_env_path("XDG_CONFIG_HOME"),
            xdg_data_home: non_empty_env_path("XDG_DATA_HOME"),
            xdg_cache_home: non_empty_env_path("XDG_CACHE_HOME"),
            xdg_state_home: non_empty_env_path("XDG_STATE_HOME"),
            home: std::env::var_os("HOME").map(PathBuf::from),
        };
        Self::resolve_with_inputs(inputs)
    }

    /// Pure XDG resolution helper for runtime startup and unit tests.
    pub fn resolve_with_inputs(inputs: ResolveInputs) -> AppResult<Self> {
        let resolve_dir = |xdg: Option<PathBuf>, fallback_rel: &str| -> AppResult<PathBuf> {
            match xdg {
                Some(dir) => Ok(dir),
                None => {
                    let home = inputs
                        .home
                        .as_deref()
                        .ok_or_else(|| AppError::Other("无法获取 HOME 环境变量".into()))?;
                    Ok(home.join(fallback_rel))
                }
            }
        };

        let xdg_config = resolve_dir(inputs.xdg_config_home, ".config")?;
        let xdg_data = resolve_dir(inputs.xdg_data_home, ".local/share")?;
        let xdg_cache = resolve_dir(inputs.xdg_cache_home, ".cache")?;
        let xdg_state = resolve_dir(inputs.xdg_state_home, ".local/state")?;

        Ok(Self::build(
            xdg_config.join(APP_DIR_NAME),
            xdg_data.join(APP_DIR_NAME),
            xdg_cache.join(APP_DIR_NAME),
            xdg_state.join(APP_DIR_NAME),
        ))
    }

    #[cfg(test)]
    pub fn from_base(base: impl AsRef<std::path::Path>) -> Self {
        let root = base.as_ref();
        Self::build(
            root.join("config"),
            root.join("data"),
            root.join("cache"),
            root.join("state"),
        )
    }

    fn build(
        config_dir: PathBuf,
        data_dir: PathBuf,
        cache_dir: PathBuf,
        state_dir: PathBuf,
    ) -> Self {
        Self {
            config_file: config_dir.join("config.toml"),
            webview_dir: data_dir.join("webview"),
            db_path: data_dir.join("butter.db"),
            user_recipes_dir: data_dir.join("recipes"),
            runtimes_dir: data_dir.join("runtimes"),
            fonts_dir: data_dir.join("fonts"),
            ocr_models_dir: data_dir.join("models").join("ocr"),
            mt_models_dir: data_dir.join("models").join("mt"),
            llm_models_dir: data_dir.join("models").join("llm"),
            prefixes_dir: data_dir.join("prefixes"),
            covers_dir: data_dir.join("covers"),
            backups_dir: data_dir.join("backups"),
            logs_dir: data_dir.join("logs"),
            downloads_dir: cache_dir.join("downloads"),
            extract_tmp_dir: cache_dir.join("extract-tmp"),
            launch_configs_dir: cache_dir.join("launch-configs"),
            config_dir,
            data_dir,
            cache_dir,
            state_dir,
        }
    }

    pub fn ensure_dirs(&self) -> AppResult<()> {
        let all_dirs = [
            &self.config_dir,
            &self.data_dir,
            &self.state_dir,
            &self.webview_dir,
            &self.user_recipes_dir,
            &self.runtimes_dir,
            &self.fonts_dir,
            &self.ocr_models_dir,
            &self.mt_models_dir,
            &self.llm_models_dir,
            &self.prefixes_dir,
            &self.covers_dir,
            &self.backups_dir,
            &self.logs_dir,
            &self.cache_dir,
            &self.downloads_dir,
            &self.extract_tmp_dir,
            &self.launch_configs_dir,
        ];
        for dir in all_dirs {
            fs::create_dir_all(dir).map_err(|e| {
                AppError::Other(format!(
                    "无法创建数据目录 ({}): {}。请检查磁盘空间或目录写权限。",
                    dir.display(),
                    e
                ))
            })?;
        }

        // Probe actual write permission in logs_dir without leaving junk behind.
        let probe_path = self.logs_dir.join(format!(".writable-probe-{}", std::process::id()));
        let write_result = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&probe_path)
            .and_then(|mut f| {
                f.write_all(b"ok")?;
                f.sync_all()
            });
        if let Err(e) = write_result {
            return Err(AppError::Other(format!(
                "无法写入日志目录 ({}): {}。请检查目录写权限或 XDG_*_HOME 环境变量。",
                self.logs_dir.display(),
                e
            )));
        }
        let _ = fs::remove_file(&probe_path);

        // Restrict config dir permission to owner only (0700)
        if let Err(err) = fs::set_permissions(&self.config_dir, fs::Permissions::from_mode(0o700)) {
            eprintln!("警告: 无法设置配置目录权限 {:?}: {}", self.config_dir, err);
        }
        Ok(())
    }

    pub fn shared_prefix_ja(&self) -> PathBuf {
        self.prefixes_dir.join("shared-ja")
    }

    pub fn shared_prefix_zh(&self) -> PathBuf {
        self.prefixes_dir.join("shared-zh")
    }
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).and_then(|v| {
        if v.is_empty() {
            None
        } else {
            let p = PathBuf::from(v);
            if p.is_absolute() {
                Some(p)
            } else {
                None
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn standard_xdg_defaults_to_home_subdirs() {
        let inputs = ResolveInputs {
            xdg_config_home: None,
            xdg_data_home: None,
            xdg_cache_home: None,
            xdg_state_home: None,
            home: Some(PathBuf::from("/home/tester")),
        };
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/home/tester/.config/ButterRunner"));
        assert_eq!(paths.data_dir, PathBuf::from("/home/tester/.local/share/ButterRunner"));
        assert_eq!(
            paths.webview_dir,
            PathBuf::from("/home/tester/.local/share/ButterRunner/webview")
        );
        assert_eq!(paths.cache_dir, PathBuf::from("/home/tester/.cache/ButterRunner"));
        assert_eq!(
            paths.state_dir,
            PathBuf::from("/home/tester/.local/state/ButterRunner")
        );
    }

    #[test]
    fn custom_xdg_env_vars_override_home() {
        let inputs = ResolveInputs {
            xdg_config_home: Some(PathBuf::from("/managed/config")),
            xdg_data_home: Some(PathBuf::from("/managed/data")),
            xdg_cache_home: Some(PathBuf::from("/managed/cache")),
            xdg_state_home: Some(PathBuf::from("/managed/state")),
            home: None,
        };
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.config_dir, PathBuf::from("/managed/config/ButterRunner"));
        assert_eq!(paths.data_dir, PathBuf::from("/managed/data/ButterRunner"));
        assert_eq!(
            paths.webview_dir,
            PathBuf::from("/managed/data/ButterRunner/webview")
        );
        assert_eq!(paths.cache_dir, PathBuf::from("/managed/cache/ButterRunner"));
        assert_eq!(paths.state_dir, PathBuf::from("/managed/state/ButterRunner"));
    }

    #[test]
    fn ensure_dirs_creates_layout_and_fails_when_unwritable() {
        let tmp = TempDir::new().unwrap();
        let paths = AppPaths::from_base(tmp.path());
        paths.ensure_dirs().unwrap();
        assert!(paths.config_dir.is_dir());
        assert!(paths.data_dir.is_dir());
        assert!(paths.webview_dir.is_dir());
        assert!(paths.logs_dir.is_dir());
        assert!(fs::read_dir(&paths.logs_dir).unwrap().next().is_none());

        let blocker = tmp.path().join("not-a-dir");
        fs::write(&blocker, b"file").unwrap();
        let blocked_paths = AppPaths::from_base(&blocker);
        assert!(blocked_paths.ensure_dirs().is_err());
    }
}
