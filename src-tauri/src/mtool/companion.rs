use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::AppResult;
use crate::launcher::toml_gen::build_umu_toml;
use crate::mtool::{check_arch_compatibility, linux_to_wine_path};

#[derive(Debug, Clone)]
pub struct CompanionLaunchPlan {
    pub tool_toml: String,
    pub game_toml: String,
    pub shared_prefix: PathBuf,
    pub shared_proton: PathBuf,
    pub game_wine_path: String,
    pub tool_exe: PathBuf,
    pub game_exe: PathBuf,
    pub env: BTreeMap<String, String>,
    pub arch_warning: Option<String>,
}

/// Build a same-WINEPREFIX / same-PROTONPATH companion launch plan for embedded or external MTool/LunaTranslator.
#[allow(clippy::too_many_arguments)]
pub fn build_companion_launch_plan(
    shared_prefix: &Path,
    shared_proton: &Path,
    game_exe: &Path,
    game_arch: &str,
    game_args: &[String],
    tool_exe: &Path,
    tool_arch: &str,
    tool_kind: &str,
    tool_args: &[String],
    merged_env: &BTreeMap<String, String>,
) -> AppResult<CompanionLaunchPlan> {
    let game_wine_path = linux_to_wine_path(game_exe);
    let tool_toml = build_umu_toml(
        shared_prefix,
        shared_proton,
        tool_exe,
        "0",
        tool_args,
        merged_env,
    )?;
    let game_toml = build_umu_toml(
        shared_prefix,
        shared_proton,
        game_exe,
        "0",
        game_args,
        merged_env,
    )?;
    let arch_warning = check_arch_compatibility(game_arch, tool_arch, tool_kind);

    Ok(CompanionLaunchPlan {
        tool_toml,
        game_toml,
        shared_prefix: shared_prefix.to_path_buf(),
        shared_proton: shared_proton.to_path_buf(),
        game_wine_path,
        tool_exe: tool_exe.to_path_buf(),
        game_exe: game_exe.to_path_buf(),
        env: merged_env.clone(),
        arch_warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companion_and_game_share_exact_prefix_and_proton() {
        let mut env = BTreeMap::new();
        env.insert("LC_ALL".into(), "zh_CN.UTF-8".into());
        let pfx = Path::new("/home/user/.local/share/butter-runner/prefixes/shared-zh");
        let proton = Path::new("/home/user/.local/share/butter-runner/runtimes/ge-proton11-20");
        let game = Path::new("/home/user/游戏 目录/Game.exe");
        let tool = Path::new("/home/user/游戏 目录/Tool.exe");

        let plan = build_companion_launch_plan(
            pfx,
            proton,
            game,
            "x64",
            &[],
            tool,
            "x64",
            "mtool",
            &[],
            &env,
        )
        .unwrap();

        let t_toml: toml::Value = toml::from_str(&plan.tool_toml).unwrap();
        let g_toml: toml::Value = toml::from_str(&plan.game_toml).unwrap();

        assert_eq!(t_toml["umu"]["prefix"], g_toml["umu"]["prefix"]);
        assert_eq!(t_toml["umu"]["proton"], g_toml["umu"]["proton"]);
        assert_eq!(t_toml["umu"]["exe"].as_str(), tool.to_str());
        assert_eq!(g_toml["umu"]["exe"].as_str(), game.to_str());
        assert_eq!(
            plan.game_wine_path,
            "Z:\\home\\user\\游戏 目录\\Game.exe"
        );
        assert!(plan.arch_warning.is_none());
    }
}
