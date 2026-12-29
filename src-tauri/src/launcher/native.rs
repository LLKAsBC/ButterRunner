use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::db::GameRecord;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::scanner::recipes::EngineRecipe;

#[derive(Debug, Clone)]
pub struct NativeLaunchPlan {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
    pub generated_config_path: Option<PathBuf>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerSwitchCheck {
    pub allowed_directly: bool,
    pub requires_confirmation: bool,
    pub warning: Option<String>,
}

/// Protection check before switching a game between Proton and a native Linux runner.
/// Prevents users from silently losing MTool / TrsData.bin / ManualTransFile.json translations.
pub fn check_runner_mode_change(
    game: &GameRecord,
    recipe: Option<&EngineRecipe>,
    target_mode: &str,
) -> RunnerSwitchCheck {
    if target_mode == "proton" {
        return RunnerSwitchCheck {
            allowed_directly: true,
            requires_confirmation: false,
            warning: None,
        };
    }

    let has_loc = game.has_embedded_mtool || game.has_trs_data_bin || game.has_manual_trans;
    let incompatible = recipe.map(|r| r.mtool_incompatible_native).unwrap_or(false);

    if has_loc && incompatible {
        RunnerSwitchCheck {
            allowed_directly: false,
            requires_confirmation: true,
            warning: Some(
                "检测到该游戏包含 MTool 汉化组件或离线翻译文件，切换为 Linux 原生直跑后将无法加载 MTool 翻译，确认仍要切换吗？".into(),
            ),
        }
    } else {
        RunnerSwitchCheck {
            allowed_directly: true,
            requires_confirmation: false,
            warning: None,
        }
    }
}

/// Map runner mode string to the required `runtimes.kind` value.
pub fn runtime_kind_for_native_mode(runner_mode: &str) -> Option<&'static str> {
    match runner_mode {
        "native_nwjs" => Some("nwjs"),
        "native_easyrpg" => Some("easyrpg"),
        "native_mkxp_z" => Some("mkxp_z"),
        "native_renpy" => Some("renpy"),
        _ => None,
    }
}

/// Generate a lightweight fontconfig file that registers ButterRunner's open-source CJK fonts
/// alongside the system default fontconfig rules.
pub fn ensure_native_fontconfig(paths: &AppPaths) -> AppResult<Option<PathBuf>> {
    if !paths.fonts_dir.is_dir() {
        return Ok(None);
    }
    let has_fonts = walkdir::WalkDir::new(&paths.fonts_dir)
        .max_depth(3)
        .into_iter()
        .flatten()
        .any(|e| {
            e.file_type().is_file()
                && e.path()
                    .extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "ttc" | "otf" | "ttf"))
        });
    if !has_fonts {
        return Ok(None);
    }

    let conf_path = paths.launch_configs_dir.join("native-fonts.conf");
    let dir_escaped = paths
        .fonts_dir
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    let xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <include ignore_missing="yes">/etc/fonts/fonts.conf</include>
  <dir>{}</dir>
</fontconfig>
"#,
        dir_escaped
    );
    fs::write(&conf_path, xml)?;
    Ok(Some(conf_path))
}

fn build_native_base_env(
    locale: &str,
    user_overrides: &BTreeMap<String, String>,
    fontconfig_path: Option<&Path>,
) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    let effective_locale = if locale.trim().is_empty() {
        "ja_JP.UTF-8"
    } else {
        locale.trim()
    };
    env.insert("LANG".into(), effective_locale.to_string());
    if let Some(fc) = fontconfig_path {
        env.insert("FONTCONFIG_FILE".into(), fc.to_string_lossy().to_string());
    }
    for (k, v) in user_overrides {
        let key = k.trim();
        if !key.is_empty() {
            env.insert(key.to_string(), v.clone());
        }
    }
    env
}

/// Build launch plan for RPG Maker MV / MZ using native Linux NW.js.
pub fn build_nwjs_plan(
    nw_bin: &Path,
    game_root: &Path,
    locale: &str,
    launch_args: &[String],
    user_overrides: &BTreeMap<String, String>,
    fontconfig_path: Option<&Path>,
) -> AppResult<NativeLaunchPlan> {
    let www_pkg = game_root.join("www").join("package.json");
    let root_pkg = game_root.join("package.json");

    let app_dir = if www_pkg.is_file() {
        game_root.join("www")
    } else if root_pkg.is_file() {
        game_root.to_path_buf()
    } else {
        return Err(AppError::NotFound(
            "未在游戏目录或 www/ 下找到 package.json，无法使用 NW.js 原生启动".into(),
        ));
    };

    let mut args = vec![app_dir.to_string_lossy().to_string()];
    for a in launch_args {
        if !a.trim().is_empty() {
            args.push(a.trim().to_string());
        }
    }

    Ok(NativeLaunchPlan {
        program: nw_bin.to_path_buf(),
        args,
        cwd: app_dir,
        env: build_native_base_env(locale, user_overrides, fontconfig_path),
        generated_config_path: None,
        warnings: vec![
            "提示：Linux 文件系统区分大小写，若个别老游戏黑屏或素材丢失，请在日志中排查 404/ERR_FILE_NOT_FOUND 或切回 GE-Proton。".into(),
        ],
    })
}

/// Build launch plan for RPG Maker 2000 / 2003 using EasyRPG Player.
pub fn build_easyrpg_plan(
    easyrpg_bin: &Path,
    game_root: &Path,
    locale: &str,
    launch_args: &[String],
    user_overrides: &BTreeMap<String, String>,
    fontconfig_path: Option<&Path>,
) -> AppResult<NativeLaunchPlan> {
    let encoding = if locale.starts_with("ja") {
        "932"
    } else if locale.starts_with("zh") {
        "936"
    } else {
        "1252"
    };

    let mut args = vec![
        "--project-path".into(),
        game_root.to_string_lossy().to_string(),
        "--encoding".into(),
        encoding.into(),
    ];
    for a in launch_args {
        if !a.trim().is_empty() {
            args.push(a.trim().to_string());
        }
    }

    Ok(NativeLaunchPlan {
        program: easyrpg_bin.to_path_buf(),
        args,
        cwd: game_root.to_path_buf(),
        env: build_native_base_env(locale, user_overrides, fontconfig_path),
        generated_config_path: None,
        warnings: Vec::new(),
    })
}

/// Infer RGSS version (1=XP, 2=VX, 3=VXAce) from game directory markers.
pub fn detect_rgss_version(game_root: &Path) -> u8 {
    let entries: Vec<String> = fs::read_dir(game_root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .collect();

    if entries.iter().any(|n| n.ends_with(".rgss3a"))
        || game_root.join("Data").join("Scripts.rvdata2").is_file()
    {
        3
    } else if entries.iter().any(|n| n.ends_with(".rgss2a"))
        || game_root.join("Data").join("Scripts.rvdata").is_file()
    {
        2
    } else if entries.iter().any(|n| n.ends_with(".rgssad"))
        || game_root.join("Data").join("Scripts.rxdata").is_file()
    {
        1
    } else {
        3
    }
}

/// Build launch plan for RPG Maker XP / VX / VXAce using mkxp-z, generating a minimal `mkxp.json`.
pub fn build_mkxp_z_plan(
    mkxp_bin: &Path,
    game_root: &Path,
    config_out_path: &Path,
    locale: &str,
    launch_args: &[String],
    user_overrides: &BTreeMap<String, String>,
    fontconfig_path: Option<&Path>,
) -> AppResult<NativeLaunchPlan> {
    let rgss_ver = detect_rgss_version(game_root);
    let default_font = if locale.starts_with("zh") {
        "Noto Sans CJK SC"
    } else {
        "Noto Sans CJK JP"
    };

    let cfg = serde_json::json!({
        "rgssVersion": rgss_ver,
        "gameFolder": game_root.to_string_lossy(),
        "fixedAspectRatio": true,
        "smoothScaling": 1,
        "fontSub": [
            format!("MS Gothic>{}", default_font),
            format!("MS PGothic>{}", default_font),
            format!("MS UI Gothic>{}", default_font),
            format!("VL Gothic>{}", default_font),
            format!("SimSun>{}", "Noto Sans CJK SC"),
            format!("Microsoft YaHei>{}", "Noto Sans CJK SC")
        ]
    });

    if let Some(parent) = config_out_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(config_out_path, serde_json::to_string_pretty(&cfg)?)?;

    let mut args = vec![
        "--config".into(),
        config_out_path.to_string_lossy().to_string(),
    ];
    for a in launch_args {
        if !a.trim().is_empty() {
            args.push(a.trim().to_string());
        }
    }

    Ok(NativeLaunchPlan {
        program: mkxp_bin.to_path_buf(),
        args,
        cwd: game_root.to_path_buf(),
        env: build_native_base_env(locale, user_overrides, fontconfig_path),
        generated_config_path: Some(config_out_path.to_path_buf()),
        warnings: Vec::new(),
    })
}

/// Detect whether a Ren'Py game already ships its own Linux launcher `.sh` script.
pub fn find_bundled_renpy_sh(game_root: &Path) -> Option<PathBuf> {
    let lib_dir = game_root.join("lib");
    let has_linux_lib = lib_dir.is_dir()
        && fs::read_dir(&lib_dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| {
                let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                n.contains("linux-x86_64") || n.contains("linux_x86_64")
            });
    if !has_linux_lib {
        return None;
    }

    fs::read_dir(game_root)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("sh"))
        })
}

/// Build launch plan for Ren'Py: prefers bundled Linux `.sh`, otherwise falls back to installed Ren'Py SDK.
pub fn build_renpy_plan(
    renpy_sdk_sh: Option<&Path>,
    game_root: &Path,
    locale: &str,
    launch_args: &[String],
    user_overrides: &BTreeMap<String, String>,
    fontconfig_path: Option<&Path>,
) -> AppResult<NativeLaunchPlan> {
    if let Some(bundled_sh) = find_bundled_renpy_sh(game_root) {
        if let Ok(meta) = fs::metadata(&bundled_sh) {
            let mut perms = meta.permissions();
            if (perms.mode() & 0o111) == 0 {
                perms.set_mode(perms.mode() | 0o755);
                let _ = fs::set_permissions(&bundled_sh, perms);
            }
        }
        let mut args = Vec::new();
        for a in launch_args {
            if !a.trim().is_empty() {
                args.push(a.trim().to_string());
            }
        }
        return Ok(NativeLaunchPlan {
            program: bundled_sh,
            args,
            cwd: game_root.to_path_buf(),
            env: build_native_base_env(locale, user_overrides, fontconfig_path),
            generated_config_path: None,
            warnings: Vec::new(),
        });
    }

    let sdk_sh = renpy_sdk_sh.ok_or_else(|| AppError::MissingRuntimes {
        message: "该 Ren'Py 游戏未自带 Linux 启动脚本，需要下载 Ren'Py SDK 后再使用原生直跑。".into(),
        missing: vec!["renpy".into()],
    })?;

    let mut args = vec![game_root.to_string_lossy().to_string()];
    for a in launch_args {
        if !a.trim().is_empty() {
            args.push(a.trim().to_string());
        }
    }

    Ok(NativeLaunchPlan {
        program: sdk_sh.to_path_buf(),
        args,
        cwd: game_root.to_path_buf(),
        env: build_native_base_env(locale, user_overrides, fontconfig_path),
        generated_config_path: None,
        warnings: vec![
            "提示：部分旧版 Ren'Py 游戏与新版 SDK 可能存在兼容性差异，若异常可切回 GE-Proton。".into(),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scanner::recipes::{find_builtin_recipes_dir, find_recipe_by_id, load_recipes};
    use tempfile::TempDir;

    fn sample_game(has_mtool: bool, has_trs: bool) -> GameRecord {
        GameRecord {
            id: "g1".into(),
            title: "测试RPG".into(),
            sort_title: None,
            root_dir: "/tmp/game".into(),
            exe_path: "/tmp/game/Game.exe".into(),
            pe_arch: "x64".into(),
            engine_id: "rpgm_mv_mz".into(),
            engine_label: "RPG Maker MV / MZ".into(),
            detected_locale: "zh_CN.UTF-8".into(),
            runner_mode: "proton".into(),
            prefix_id: Some("shared-zh".into()),
            runtime_override: None,
            cover_path: None,
            has_embedded_mtool: has_mtool,
            embedded_mtool_exe: None,
            has_trs_data_bin: has_trs,
            has_manual_trans: false,
            prefer_mtool_launch: has_mtool,
            env_overrides: BTreeMap::new(),
            launch_args: Vec::new(),
            save_dirs: Vec::new(),
            tags: Vec::new(),
            play_time_seconds: 0,
            last_played_at: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn builds_native_plans_with_unicode_and_spaces() {
        let tmp = TempDir::new().unwrap();
        let game_root = tmp.path().join("日本語 ゲーム");
        fs::create_dir_all(game_root.join("www")).unwrap();
        fs::write(game_root.join("www/package.json"), "{}").unwrap();
        fs::create_dir_all(game_root.join("Data")).unwrap();
        fs::write(game_root.join("Data/Scripts.rvdata2"), "rgss").unwrap();

        let empty_env = BTreeMap::new();
        let fc = tmp.path().join("native-fonts.conf");

        // NW.js prefers www/ when www/package.json exists
        let nw = build_nwjs_plan(
            Path::new("/opt/nwjs/nw"),
            &game_root,
            "ja_JP.UTF-8",
            &["--disable-gpu".into()],
            &empty_env,
            Some(&fc),
        )
        .unwrap();
        assert_eq!(nw.args[0], game_root.join("www").to_string_lossy());
        assert_eq!(nw.args[1], "--disable-gpu");
        assert_eq!(
            nw.env.get("FONTCONFIG_FILE").map(String::as_str),
            Some(fc.to_string_lossy().as_ref())
        );

        // EasyRPG injects Shift-JIS encoding 932 for ja_JP and 936 for zh_CN
        let er_ja = build_easyrpg_plan(
            Path::new("/opt/easyrpg/easyrpg-player.AppImage"),
            &game_root,
            "ja_JP.UTF-8",
            &[],
            &empty_env,
            None,
        )
        .unwrap();
        assert!(er_ja.args.contains(&"--project-path".into()));
        assert!(er_ja.args.contains(&"932".into()));
        assert!(er_ja.args.iter().any(|a| a.contains("日本語 ゲーム")));

        let er_zh = build_easyrpg_plan(
            Path::new("/opt/easyrpg/easyrpg-player.AppImage"),
            &game_root,
            "zh_CN.UTF-8",
            &[],
            &empty_env,
            None,
        )
        .unwrap();
        assert!(er_zh.args.contains(&"936".into()));

        // mkxp-z generates valid mkxp.json with detected rgssVersion = 3
        let mkxp_cfg = tmp.path().join("mkxp.json");
        let mkxp = build_mkxp_z_plan(
            Path::new("/opt/mkxp-z/mkxp-z"),
            &game_root,
            &mkxp_cfg,
            "ja_JP.UTF-8",
            &[],
            &empty_env,
            None,
        )
        .unwrap();
        assert_eq!(mkxp.args, vec!["--config", &mkxp_cfg.to_string_lossy()]);
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mkxp_cfg).unwrap()).unwrap();
        assert_eq!(parsed["rgssVersion"].as_u64(), Some(3));
        assert_eq!(parsed["gameFolder"].as_str(), game_root.to_str());

        // Ren'Py prefers bundled .sh when Linux lib dir exists
        fs::create_dir_all(game_root.join("lib/py3-linux-x86_64")).unwrap();
        let bundled = game_root.join("Game.sh");
        fs::write(&bundled, "#!/bin/sh\necho hi\n").unwrap();
        let rp = build_renpy_plan(None, &game_root, "en_US.UTF-8", &[], &empty_env, None).unwrap();
        assert_eq!(rp.program, bundled);

        // Ren'Py falls back to SDK when no bundled .sh
        let bare_root = tmp.path().join("BareRenpy");
        fs::create_dir_all(&bare_root).unwrap();
        let rp_sdk = build_renpy_plan(
            Some(Path::new("/opt/renpy/renpy.sh")),
            &bare_root,
            "en_US.UTF-8",
            &[],
            &empty_env,
            None,
        )
        .unwrap();
        assert_eq!(rp_sdk.program, PathBuf::from("/opt/renpy/renpy.sh"));
        assert_eq!(rp_sdk.args[0], bare_root.to_string_lossy());
    }

    #[test]
    fn enforces_mtool_protection_when_switching_to_native() {
        let builtin = find_builtin_recipes_dir(None).unwrap();
        let recipes = load_recipes(Some(&builtin), None).unwrap();
        let mv_recipe = find_recipe_by_id(&recipes, "rpgm_mv_mz");

        let with_mtool = sample_game(true, false);
        let check1 = check_runner_mode_change(&with_mtool, mv_recipe, "native_nwjs");
        assert!(!check1.allowed_directly);
        assert!(check1.requires_confirmation);
        assert!(check1.warning.unwrap().contains("MTool"));

        let with_trs = sample_game(false, true);
        let check2 = check_runner_mode_change(&with_trs, mv_recipe, "native_nwjs");
        assert!(check2.requires_confirmation);

        let clean = sample_game(false, false);
        let check3 = check_runner_mode_change(&clean, mv_recipe, "native_nwjs");
        assert!(check3.allowed_directly);
        assert!(!check3.requires_confirmation);
    }
}
