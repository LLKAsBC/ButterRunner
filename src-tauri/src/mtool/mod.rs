pub mod companion;
pub mod trans_files;

use std::path::Path;

use serde::{Deserialize, Serialize};

/// Convert an absolute Linux path into a Wine `Z:\...` path, preserving spaces and CJK characters.
pub fn linux_to_wine_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let normalized = raw.replace('/', "\\");
    if normalized.starts_with('\\') {
        format!("Z:{}", normalized)
    } else {
        format!("Z:\\{}", normalized)
    }
}

/// Check PE architecture compatibility between a game executable and a companion tool.
pub fn check_arch_compatibility(
    game_arch: &str,
    tool_arch: &str,
    tool_kind: &str,
) -> Option<String> {
    if game_arch == "unknown" || tool_arch == "unknown" || game_arch == tool_arch {
        return None;
    }
    if tool_kind == "lunatranslator" {
        return Some(format!(
            "架构不匹配：游戏为 {}，所选 LunaTranslator 为 {}。HOOK 模式要求与游戏架构一致，建议换用对应位数的版本或改用剪贴板/OCR 模式。",
            game_arch, tool_arch
        ));
    }
    Some(format!(
        "提示：游戏架构为 {}，汉化工具架构为 {}。部分注入型工具可能出现兼容性问题，若异常请留意日志。",
        game_arch, tool_arch
    ))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UnityPluginStatus {
    pub has_bepinex: bool,
    pub has_xunity_autotranslator: bool,
    pub plugins_dir: Option<String>,
}

/// Read-only inspection of Unity BepInEx / XUnity.AutoTranslator directory status.
pub fn inspect_unity_bepinex(game_root: &Path) -> UnityPluginStatus {
    let bepinex = game_root.join("BepInEx");
    if !bepinex.is_dir() {
        return UnityPluginStatus::default();
    }
    let plugins = bepinex.join("plugins");
    let has_xunity = plugins.is_dir()
        && walkdir::WalkDir::new(&plugins)
            .max_depth(3)
            .into_iter()
            .flatten()
            .any(|e| {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                name.contains("xunity") || name.contains("autotranslator")
            });

    UnityPluginStatus {
        has_bepinex: true,
        has_xunity_autotranslator: has_xunity,
        plugins_dir: if plugins.is_dir() {
            Some(plugins.to_string_lossy().to_string())
        } else {
            Some(bepinex.to_string_lossy().to_string())
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_linux_path_with_spaces_and_cjk_to_wine_z_path() {
        let p = Path::new("/home/user/游戏 目录/My Game/Game.exe");
        assert_eq!(
            linux_to_wine_path(p),
            "Z:\\home\\user\\游戏 目录\\My Game\\Game.exe"
        );
    }

    #[test]
    fn warns_on_arch_mismatch() {
        assert!(check_arch_compatibility("x86", "x86", "lunatranslator").is_none());
        let w = check_arch_compatibility("x86", "x64", "lunatranslator").unwrap();
        assert!(w.contains("HOOK"));
        assert!(w.contains("x86"));
        assert!(w.contains("x64"));
    }
}
