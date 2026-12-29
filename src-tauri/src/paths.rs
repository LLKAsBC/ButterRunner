use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{AppError, AppResult};

pub const APP_DIR_NAME: &str = "ButterRunner";
const LEGACY_APP_DIR_NAME: &str = "butter-runner";
const PORTABLE_DIR_ENV: &str = "BUTTER_RUNNER_PORTABLE_DIR";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageMode {
    AppImageDesk,
    PortableSibling,
    PortableExplicit,
    DevLocal,
    StandardXdg,
}

impl StorageMode {
    pub fn label(&self) -> &'static str {
        match self {
            StorageMode::AppImageDesk => "便携模式（AppImageDesk 托管）",
            StorageMode::PortableSibling => "便携模式（同级 ButterRunner 目录）",
            StorageMode::PortableExplicit => "便携模式（自定义根目录）",
            StorageMode::DevLocal => "开发隔离模式（.devdata）",
            StorageMode::StandardXdg => "标准 XDG 模式",
        }
    }

    pub fn is_portable(&self) -> bool {
        !matches!(self, StorageMode::StandardXdg)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppPaths {
    pub mode: StorageMode,
    pub mode_label: String,
    pub portable_root: Option<PathBuf>,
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
    pub legacy_xdg_db_detected: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct ResolveInputs {
    pub args: Vec<String>,
    pub portable_env: Option<PathBuf>,
    pub appimage: Option<PathBuf>,
    pub xdg_config_home: Option<PathBuf>,
    pub xdg_data_home: Option<PathBuf>,
    pub xdg_cache_home: Option<PathBuf>,
    pub xdg_state_home: Option<PathBuf>,
    pub home: Option<PathBuf>,
    pub dev_root: Option<PathBuf>,
}

impl AppPaths {
    /// Resolve storage paths from the current process environment and CLI args.
    pub fn resolve_runtime() -> AppResult<Self> {
        let dev_root = if cfg!(debug_assertions) {
            Some(
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("../.devdata")
                    .join(APP_DIR_NAME),
            )
        } else {
            None
        };

        let inputs = ResolveInputs {
            args: std::env::args().skip(1).collect(),
            portable_env: non_empty_env_path(PORTABLE_DIR_ENV),
            appimage: non_empty_env_path("APPIMAGE"),
            xdg_config_home: non_empty_env_path("XDG_CONFIG_HOME"),
            xdg_data_home: non_empty_env_path("XDG_DATA_HOME"),
            xdg_cache_home: non_empty_env_path("XDG_CACHE_HOME"),
            xdg_state_home: non_empty_env_path("XDG_STATE_HOME"),
            home: std::env::var_os("HOME").map(PathBuf::from),
            dev_root,
        };
        Self::resolve_with_inputs(inputs)
    }

    /// Pure resolution helper for runtime startup and unit tests.
    ///
    /// Priority:
    /// 1. `--root <dir>`
    /// 2. `BUTTER_RUNNER_PORTABLE_DIR` (absolute path)
    /// 3. `APPIMAGE` auto-portable:
    ///    - AppImageDesk managed (`appimagedesk.app.json` exists or `XDG_DATA_HOME == <parent>/data`)
    ///    - Already inside `<...>/ButterRunner/` with `config/` or `data/` (avoid nesting)
    ///    - Default sibling folder `<parent>/ButterRunner/`
    /// 4. Dev local fallback (`.devdata/ButterRunner/`)
    /// 5. Standard XDG (`~/.config/ButterRunner`, etc.)
    pub fn resolve_with_inputs(inputs: ResolveInputs) -> AppResult<Self> {
        let cli_root = parse_root_arg(&inputs.args)?;
        let legacy_candidate = inputs
            .home
            .as_ref()
            .map(|h| h.join(".local/share").join(LEGACY_APP_DIR_NAME).join("butter.db"));

        let mut paths = if let Some(root) = cli_root {
            Self::build_portable(StorageMode::PortableExplicit, root)
        } else if let Some(env_root) = inputs.portable_env {
            Self::build_portable(StorageMode::PortableExplicit, env_root)
        } else if let Some(appimage) = inputs.appimage {
            let parent = appimage
                .parent()
                .ok_or_else(|| AppError::InvalidInput("无法确定 AppImage 所在目录".into()))?;
            let is_appimagedesk_marker = parent.join("appimagedesk.app.json").is_file();
            let is_appimagedesk_xdg = inputs
                .xdg_data_home
                .as_deref()
                .is_some_and(|xdg_data| paths_match(xdg_data, &parent.join("data")));

            if is_appimagedesk_marker || is_appimagedesk_xdg {
                Self::build_portable(StorageMode::AppImageDesk, parent.to_path_buf())
            } else {
                let already_named_dir = parent
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n == APP_DIR_NAME)
                    && (parent.join("config").is_dir() || parent.join("data").is_dir());
                let portable_root = if already_named_dir {
                    parent.to_path_buf()
                } else {
                    parent.join(APP_DIR_NAME)
                };
                Self::build_portable(StorageMode::PortableSibling, portable_root)
            }
        } else if let Some(dev_root) = inputs.dev_root {
            Self::build_portable(StorageMode::DevLocal, dev_root)
        } else {
            let home = inputs
                .home
                .ok_or_else(|| AppError::Other("无法获取 HOME 环境变量".into()))?;
            let xdg_config = inputs
                .xdg_config_home
                .unwrap_or_else(|| home.join(".config"));
            let xdg_data = inputs
                .xdg_data_home
                .unwrap_or_else(|| home.join(".local/share"));
            let xdg_cache = inputs
                .xdg_cache_home
                .unwrap_or_else(|| home.join(".cache"));
            let xdg_state = inputs
                .xdg_state_home
                .unwrap_or_else(|| home.join(".local/state"));
            Self::build(
                StorageMode::StandardXdg,
                None,
                xdg_config.join(APP_DIR_NAME),
                xdg_data.join(APP_DIR_NAME),
                xdg_cache.join(APP_DIR_NAME),
                xdg_state.join(APP_DIR_NAME),
            )
        };

        // Read-only detection of legacy ~/.local/share/butter-runner/butter.db when portable DB is not yet created/populated.
        if paths.mode.is_portable() {
            let current_db_missing_or_empty = match fs::metadata(&paths.db_path) {
                Ok(m) => m.len() == 0,
                Err(_) => true,
            };
            if current_db_missing_or_empty {
                if let Some(legacy_db) = legacy_candidate {
                    if legacy_db.is_file() {
                        paths.legacy_xdg_db_detected = Some(legacy_db);
                    }
                }
            }
        }

        Ok(paths)
    }

    #[allow(dead_code)]
    pub fn from_xdg() -> AppResult<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| AppError::Other("无法获取 HOME 环境变量".into()))?;

        let xdg_config = non_empty_env_path("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let xdg_data = non_empty_env_path("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let xdg_cache = non_empty_env_path("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"));
        let xdg_state = non_empty_env_path("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state"));

        Ok(Self::build(
            StorageMode::StandardXdg,
            None,
            xdg_config.join(APP_DIR_NAME),
            xdg_data.join(APP_DIR_NAME),
            xdg_cache.join(APP_DIR_NAME),
            xdg_state.join(APP_DIR_NAME),
        ))
    }

    #[allow(dead_code)]
    pub fn from_base(base: impl AsRef<Path>) -> Self {
        Self::build_portable(StorageMode::PortableExplicit, base.as_ref().to_path_buf())
    }

    fn build_portable(mode: StorageMode, root: PathBuf) -> Self {
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        let cache_dir = root.join("cache");
        let state_dir = root.join("state");
        Self::build(mode, Some(root), config_dir, data_dir, cache_dir, state_dir)
    }

    fn build(
        mode: StorageMode,
        portable_root: Option<PathBuf>,
        config_dir: PathBuf,
        data_dir: PathBuf,
        cache_dir: PathBuf,
        state_dir: PathBuf,
    ) -> Self {
        let mode_label = mode.label().to_string();
        Self {
            mode,
            mode_label,
            portable_root,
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
            legacy_xdg_db_detected: None,
        }
    }

    pub fn ensure_dirs(&self) -> AppResult<()> {
        if self.mode.is_portable() {
            if let Some(ref root) = self.portable_root {
                ensure_not_symlink(root, "便携根目录")?;
            }
            ensure_not_symlink(&self.config_dir, "配置目录")?;
            ensure_not_symlink(&self.data_dir, "数据目录")?;
            ensure_not_symlink(&self.webview_dir, "WebView 缓存目录")?;
        }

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
                    "无法创建{} ({}): {}。请检查磁盘空间或目录写权限（便携模式不会静默回落到主目录）。",
                    if self.mode.is_portable() { "便携目录" } else { "数据目录" },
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
                "无法写入{} ({}): {}。请检查目录权限，或使用 --root <可写目录> 启动（便携模式不会静默回落到主目录）。",
                self.mode_label,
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

fn ensure_not_symlink(path: &Path, label: &str) -> AppResult<()> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(AppError::SecurityViolation(format!(
            "{}不能是符号链接: {}",
            label,
            path.display()
        )));
    }
    Ok(())
}

fn parse_root_arg(args: &[String]) -> AppResult<Option<PathBuf>> {
    let mut root: Option<PathBuf> = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--root" {
            if root.is_some() {
                return Err(AppError::InvalidInput("--root 参数不能重复指定".into()));
            }
            let next = iter
                .next()
                .ok_or_else(|| AppError::InvalidInput("--root 参数后缺少目录路径".into()))?;
            if next.trim().is_empty() || next.starts_with("--") {
                return Err(AppError::InvalidInput("--root 参数后必须是有效的目录路径".into()));
            }
            root = Some(PathBuf::from(next));
        } else if let Some(val) = arg.strip_prefix("--root=") {
            if root.is_some() {
                return Err(AppError::InvalidInput("--root 参数不能重复指定".into()));
            }
            if val.trim().is_empty() || val.starts_with("--") {
                return Err(AppError::InvalidInput("--root= 后必须是有效的目录路径".into()));
            }
            root = Some(PathBuf::from(val));
        }
    }
    Ok(root)
}

fn paths_match(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => normalize_lexically(a) == normalize_lexically(b),
    }
}

fn normalize_lexically(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in p.components() {
        out.push(comp.as_os_str());
    }
    out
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

    fn empty_inputs() -> ResolveInputs {
        ResolveInputs {
            args: vec![],
            portable_env: None,
            appimage: None,
            xdg_config_home: None,
            xdg_data_home: None,
            xdg_cache_home: None,
            xdg_state_home: None,
            home: None,
            dev_root: None,
        }
    }

    #[test]
    fn cli_root_takes_highest_precedence_and_validates() {
        let mut inputs = empty_inputs();
        inputs.args = vec!["--root".into(), "/custom/dir".into()];
        inputs.portable_env = Some(PathBuf::from("/env/dir"));
        inputs.appimage = Some(PathBuf::from("/apps/ButterRunner.AppImage"));
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.mode, StorageMode::PortableExplicit);
        assert_eq!(paths.portable_root, Some(PathBuf::from("/custom/dir")));
        assert_eq!(paths.webview_dir, PathBuf::from("/custom/dir/data/webview"));
        assert_eq!(paths.state_dir, PathBuf::from("/custom/dir/state"));

        // Duplicate --root rejected
        let mut dup = empty_inputs();
        dup.args = vec!["--root".into(), "/a".into(), "--root".into(), "/b".into()];
        assert!(AppPaths::resolve_with_inputs(dup).is_err());

        // Missing value rejected
        let mut missing = empty_inputs();
        missing.args = vec!["--root".into()];
        assert!(AppPaths::resolve_with_inputs(missing).is_err());

        // Flag-like value rejected
        let mut bad = empty_inputs();
        bad.args = vec!["--root".into(), "--other".into()];
        assert!(AppPaths::resolve_with_inputs(bad).is_err());
    }

    #[test]
    fn portable_env_var_works_when_no_cli_root() {
        let mut inputs = empty_inputs();
        inputs.portable_env = Some(PathBuf::from("/mnt/portable/ButterRunner"));
        inputs.appimage = Some(PathBuf::from("/apps/ButterRunner.AppImage"));
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.mode, StorageMode::PortableExplicit);
        assert_eq!(paths.data_dir, PathBuf::from("/mnt/portable/ButterRunner/data"));
    }

    #[test]
    fn appimagedesk_marker_and_xdg_reuse_parent_without_nesting() {
        let tmp = TempDir::new().unwrap();
        let app_dir = tmp.path().join("ButterRunner");
        fs::create_dir_all(&app_dir).unwrap();
        fs::write(app_dir.join("appimagedesk.app.json"), b"{}").unwrap();

        let mut by_marker = empty_inputs();
        by_marker.appimage = Some(app_dir.join("ButterRunner.AppImage"));
        let paths = AppPaths::resolve_with_inputs(by_marker).unwrap();
        assert_eq!(paths.mode, StorageMode::AppImageDesk);
        assert_eq!(paths.portable_root, Some(app_dir.clone()));
        assert_eq!(paths.config_dir, app_dir.join("config"));
        assert_eq!(paths.data_dir, app_dir.join("data"));
        assert_eq!(paths.cache_dir, app_dir.join("cache"));
        assert_eq!(paths.state_dir, app_dir.join("state"));
        assert_eq!(paths.webview_dir, app_dir.join("data/webview"));

        // Detection via XDG_DATA_HOME == <parent>/data even without marker file
        let xdg_dir = tmp.path().join("Managed");
        fs::create_dir_all(xdg_dir.join("data")).unwrap();
        let mut by_xdg = empty_inputs();
        by_xdg.appimage = Some(xdg_dir.join("ButterRunner.AppImage"));
        by_xdg.xdg_data_home = Some(xdg_dir.join("data"));
        let paths2 = AppPaths::resolve_with_inputs(by_xdg).unwrap();
        assert_eq!(paths2.mode, StorageMode::AppImageDesk);
        assert_eq!(paths2.portable_root, Some(xdg_dir));
    }

    #[test]
    fn standalone_appimage_creates_sibling_butter_runner_and_avoids_double_nesting() {
        let tmp = TempDir::new().unwrap();
        let mut inputs = empty_inputs();
        inputs.appimage = Some(tmp.path().join("ButterRunner_0.1.0_amd64.AppImage"));
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.mode, StorageMode::PortableSibling);
        let expected = tmp.path().join("ButterRunner");
        assert_eq!(paths.portable_root, Some(expected.clone()));
        assert_eq!(paths.data_dir, expected.join("data"));
        assert_eq!(paths.webview_dir, expected.join("data/webview"));

        // Already inside ButterRunner/ with data/ dir: do not create ButterRunner/ButterRunner/
        fs::create_dir_all(expected.join("data")).unwrap();
        let mut nested = empty_inputs();
        nested.appimage = Some(expected.join("ButterRunner.AppImage"));
        let paths2 = AppPaths::resolve_with_inputs(nested).unwrap();
        assert_eq!(paths2.mode, StorageMode::PortableSibling);
        assert_eq!(paths2.portable_root, Some(expected));
    }

    #[test]
    fn standard_xdg_uses_butter_runner_dir_name() {
        let mut inputs = empty_inputs();
        inputs.home = Some(PathBuf::from("/home/tester"));
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.mode, StorageMode::StandardXdg);
        assert_eq!(paths.config_dir, PathBuf::from("/home/tester/.config/ButterRunner"));
        assert_eq!(paths.data_dir, PathBuf::from("/home/tester/.local/share/ButterRunner"));
        assert_eq!(paths.cache_dir, PathBuf::from("/home/tester/.cache/ButterRunner"));
        assert_eq!(paths.state_dir, PathBuf::from("/home/tester/.local/state/ButterRunner"));
    }

    #[test]
    fn detects_legacy_xdg_db_only_when_portable_db_is_missing() {
        let tmp = TempDir::new().unwrap();
        let home = tmp.path().join("home");
        let legacy_db = home.join(".local/share/butter-runner/butter.db");
        fs::create_dir_all(legacy_db.parent().unwrap()).unwrap();
        fs::write(&legacy_db, b"sqlite-legacy").unwrap();

        let portable = tmp.path().join("portable");
        let mut inputs = empty_inputs();
        inputs.args = vec!["--root".into(), portable.to_string_lossy().into_owned()];
        inputs.home = Some(home.clone());
        let paths = AppPaths::resolve_with_inputs(inputs).unwrap();
        assert_eq!(paths.legacy_xdg_db_detected, Some(legacy_db));

        // Once portable DB is populated, no legacy notice is emitted.
        fs::create_dir_all(&paths.data_dir).unwrap();
        fs::write(&paths.db_path, b"new-db").unwrap();
        let mut inputs2 = empty_inputs();
        inputs2.args = vec!["--root".into(), portable.to_string_lossy().into_owned()];
        inputs2.home = Some(home);
        let paths2 = AppPaths::resolve_with_inputs(inputs2).unwrap();
        assert_eq!(paths2.legacy_xdg_db_detected, None);
    }

    #[test]
    fn ensure_dirs_fails_instead_of_falling_back_when_unwritable() {
        let tmp = TempDir::new().unwrap();
        let blocker = tmp.path().join("not-a-dir");
        fs::write(&blocker, b"file").unwrap();
        let paths = AppPaths::from_base(&blocker);
        let err = paths.ensure_dirs().unwrap_err().to_string();
        assert!(err.contains("不会静默回落到主目录"), "unexpected err: {}", err);

        // Symlink as portable root is rejected
        let real_dir = tmp.path().join("real");
        fs::create_dir_all(&real_dir).unwrap();
        let link_dir = tmp.path().join("link");
        std::os::unix::fs::symlink(&real_dir, &link_dir).unwrap();
        let link_paths = AppPaths::from_base(&link_dir);
        assert!(link_paths.ensure_dirs().is_err());
    }
}
