use std::collections::BTreeMap;
use std::path::Path;

use crate::db::{AppSettings, ProxyMode};
use crate::error::{AppError, AppResult};

/// Merge environment variables with strict precedence:
/// `user_overrides` > `recipe_env` > `default_locale` (LC_ALL/LANG).
pub fn merge_launch_env(
    locale: &str,
    recipe_env: &BTreeMap<String, String>,
    user_overrides: &BTreeMap<String, String>,
    settings: Option<&AppSettings>,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();

    // 1. Default locale
    let effective_locale = if locale.trim().is_empty() {
        "ja_JP.UTF-8"
    } else {
        locale.trim()
    };
    env.insert("LC_ALL".into(), effective_locale.to_string());
    env.insert("LANG".into(), effective_locale.to_string());

    // Pass custom proxy so umu-run can fetch Steam Linux Runtime on first boot.
    if let Some(s) = settings {
        if matches!(s.proxy_mode, ProxyMode::Custom) && !s.proxy_url.trim().is_empty() {
            let p = s.proxy_url.trim().to_string();
            env.insert("HTTPS_PROXY".into(), p.clone());
            env.insert("HTTP_PROXY".into(), p);
        }
    }

    // 2. Engine recipe preset env
    for (k, v) in recipe_env {
        let key = k.trim();
        if !key.is_empty() {
            env.insert(key.to_string(), v.clone());
        }
    }

    // 3. User advanced overrides (highest priority)
    for (k, v) in user_overrides {
        let key = k.trim();
        if !key.is_empty() {
            env.insert(key.to_string(), v.clone());
        }
    }

    env
}

/// Build a valid `umu-run --config` TOML string.
/// Important: `umu-launcher` rejects any empty string inside `[umu]`.
/// We also emit `[env]` for clarity/audit, while injecting those env vars directly into the child process.
pub fn build_umu_toml(
    prefix_path: &Path,
    proton_path: &Path,
    exe_path: &Path,
    game_id: &str,
    launch_args: &[String],
    merged_env: &BTreeMap<String, String>,
) -> AppResult<String> {
    let prefix_str = prefix_path.to_string_lossy().to_string();
    let proton_str = proton_path.to_string_lossy().to_string();
    let exe_str = exe_path.to_string_lossy().to_string();

    if prefix_str.is_empty() || proton_str.is_empty() || exe_str.is_empty() {
        return Err(AppError::InvalidInput(
            "prefix、proton 或 exe 路径不能为空".into(),
        ));
    }

    let mut umu_table = toml::map::Map::new();
    umu_table.insert("prefix".into(), toml::Value::String(prefix_str));
    umu_table.insert("proton".into(), toml::Value::String(proton_str));
    umu_table.insert("exe".into(), toml::Value::String(exe_str));

    let gid = game_id.trim();
    if !gid.is_empty() {
        umu_table.insert("game_id".into(), toml::Value::String(gid.to_string()));
    }

    let clean_args: Vec<toml::Value> = launch_args
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| toml::Value::String(s.to_string()))
        .collect();
    if !clean_args.is_empty() {
        umu_table.insert("launch_args".into(), toml::Value::Array(clean_args));
    }

    let mut env_table = toml::map::Map::new();
    for (k, v) in merged_env {
        env_table.insert(k.clone(), toml::Value::String(v.clone()));
    }

    let mut root = toml::map::Map::new();
    root.insert("umu".into(), toml::Value::Table(umu_table));
    root.insert("env".into(), toml::Value::Table(env_table));

    toml::to_string_pretty(&toml::Value::Table(root))
        .map_err(|e| AppError::Other(format!("生成 umu TOML 配置失败: {}", e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_env_with_expected_precedence() {
        let mut recipe = BTreeMap::new();
        recipe.insert("PROTON_AUDIO_CONVERT".into(), "0".into());
        recipe.insert("PROTON_AUDIO_CONVERT_BIN".into(), "0".into());
        recipe.insert("PROTON_VIDEO_CONVERT".into(), "0".into());
        recipe.insert("PROTON_DEMUX".into(), "0".into());
        recipe.insert("LC_ALL".into(), "ja_JP.UTF-8".into());

        let mut user = BTreeMap::new();
        user.insert("PROTON_VIDEO_CONVERT".into(), "1".into());
        user.insert("LC_ALL".into(), "zh_CN.UTF-8".into());
        user.insert("WINEDLLOVERRIDES".into(), "winhttp=n,b".into());

        let merged = merge_launch_env("ja_JP.UTF-8", &recipe, &user, None);
        assert_eq!(merged.get("PROTON_AUDIO_CONVERT").map(String::as_str), Some("0"));
        assert_eq!(merged.get("PROTON_AUDIO_CONVERT_BIN").map(String::as_str), Some("0"));
        assert_eq!(merged.get("PROTON_DEMUX").map(String::as_str), Some("0"));
        assert_eq!(merged.get("PROTON_VIDEO_CONVERT").map(String::as_str), Some("1"));
        assert_eq!(merged.get("LC_ALL").map(String::as_str), Some("zh_CN.UTF-8"));
        assert_eq!(merged.get("LANG").map(String::as_str), Some("ja_JP.UTF-8"));
        assert_eq!(merged.get("WINEDLLOVERRIDES").map(String::as_str), Some("winhttp=n,b"));
    }

    #[test]
    fn generates_valid_umu_toml_without_empty_strings() {
        let mut env = BTreeMap::new();
        env.insert("LC_ALL".into(), "ja_JP.UTF-8".into());
        env.insert("PROTON_AUDIO_CONVERT".into(), "0".into());

        let toml_str = build_umu_toml(
            Path::new("/home/user/.local/share/butter-runner/prefixes/shared-ja"),
            Path::new("/home/user/.local/share/butter-runner/runtimes/ge-proton11-20"),
            Path::new("/home/user/Games/MyGame/Game.exe"),
            "",
            &["-windowed".into(), "".into()],
            &env,
        )
        .unwrap();

        let parsed: toml::Value = toml::from_str(&toml_str).unwrap();
        let umu = parsed.get("umu").unwrap().as_table().unwrap();
        for (k, v) in umu {
            if let Some(s) = v.as_str() {
                assert!(!s.is_empty(), "umu.{} must not be empty string", k);
            }
        }
        assert!(!umu.contains_key("game_id"));
        assert_eq!(umu.get("launch_args").unwrap().as_array().unwrap().len(), 1);
        assert_eq!(
            parsed
                .get("env")
                .unwrap()
                .get("PROTON_AUDIO_CONVERT")
                .unwrap()
                .as_str(),
            Some("0")
        );
    }
}
