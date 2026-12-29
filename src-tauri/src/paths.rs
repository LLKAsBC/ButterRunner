use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{AppError, AppResult};

const APP_DIR_NAME: &str = "butter-runner";

#[derive(Debug, Clone, Serialize)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub user_recipes_dir: PathBuf,
    pub runtimes_dir: PathBuf,
    pub fonts_dir: PathBuf,
    pub ocr_models_dir: PathBuf,
    pub prefixes_dir: PathBuf,
    pub covers_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub downloads_dir: PathBuf,
    pub extract_tmp_dir: PathBuf,
    pub launch_configs_dir: PathBuf,
}

impl AppPaths {
    pub fn from_xdg() -> AppResult<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| AppError::Other("无法获取 HOME 环境变量".into()))?;

        let xdg_config = non_empty_env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let xdg_data = non_empty_env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let xdg_cache = non_empty_env_path("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"));

        Ok(Self::build(
            xdg_config.join(APP_DIR_NAME),
            xdg_data.join(APP_DIR_NAME),
            xdg_cache.join(APP_DIR_NAME),
        ))
    }

    #[allow(dead_code)]
    pub fn from_base(base: impl AsRef<Path>) -> Self {
        let b = base.as_ref();
        Self::build(b.join("config"), b.join("data"), b.join("cache"))
    }

    fn build(config_dir: PathBuf, data_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            config_file: config_dir.join("config.toml"),
            db_path: data_dir.join("butter.db"),
            user_recipes_dir: data_dir.join("recipes"),
            runtimes_dir: data_dir.join("runtimes"),
            fonts_dir: data_dir.join("fonts"),
            ocr_models_dir: data_dir.join("models").join("ocr"),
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
        }
    }

    pub fn ensure_dirs(&self) -> AppResult<()> {
        let all_dirs = [
            &self.config_dir,
            &self.data_dir,
            &self.user_recipes_dir,
            &self.runtimes_dir,
            &self.fonts_dir,
            &self.ocr_models_dir,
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
            fs::create_dir_all(dir)?;
        }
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
