/// Inspect the tail of a game launch log and return a user-friendly Chinese diagnostic hint.
pub fn diagnose_exit_log(log_text: &str, exit_code: Option<i32>) -> Option<String> {
    let lower = log_text.to_ascii_lowercase();

    if lower.contains("fuse") && (lower.contains("not found") || lower.contains("permission denied") || lower.contains("cannot mount")) {
        return Some("检测到 FUSE 挂载失败：容器运行时需要系统支持 fuse2/fuse3（或排查沙盒权限）。".into());
    }
    if lower.contains("vulkan") && (lower.contains("no suitable") || lower.contains("icd") || lower.contains("failed to initialize") || lower.contains("libvulkan")) {
        return Some("检测到 Vulkan 驱动异常：请确认已安装 64 位与 32 位 Vulkan 显卡驱动（如 mesa-vulkan-drivers / nvidia-utils）。".into());
    }
    if lower.contains("pressure-vessel") || lower.contains("steamlinuxruntime") || lower.contains("bwrap") {
        return Some("Steam Linux Runtime 容器初始化失败：首次启动需要联网下载运行时，请检查代理设置或查看完整日志。".into());
    }
    if lower.contains("unicodedecodeerror") || lower.contains("utf-8") && lower.contains("codec can't decode") {
        return Some("检测到路径或参数编码异常：建议检查游戏目录名是否包含损坏的非 UTF-8 字符。".into());
    }
    if lower.contains("notadirectoryerror") || lower.contains("filenotfounderror") {
        return Some("启动配置中的路径不存在：请确认游戏主程序、GE-Proton 与沙盒目录未被移动或删除。".into());
    }
    if lower.contains("err_file_not_found") || (lower.contains("404") && lower.contains("nwjs")) {
        return Some("检测到 NW.js 资源加载失败（Linux 文件系统区分大小写，可能存在图片/音频大小写不一致），建议切回 GE-Proton 运行。".into());
    }
    if lower.contains("err:module:import_dll") || lower.contains("mfc140") || lower.contains("vcruntime140") || lower.contains("d3dcompiler_47") {
        return Some("检测到游戏可能缺少 Windows 运行库 DLL（如 VC++ / d3dcompiler），后续版本可一键通过 winetricks 补装。".into());
    }
    if let Some(code) = exit_code {
        if code != 0 {
            return Some(format!("游戏进程异常退出（退出码 {}），请点击“查看日志”排查具体原因。", code));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnoses_common_failure_patterns() {
        assert!(diagnose_exit_log("bwrap: failed to launch pressure-vessel", Some(1))
            .unwrap()
            .contains("Steam Linux Runtime"));
        assert!(diagnose_exit_log("ERROR: libvulkan.so.1 not found", Some(1))
            .unwrap()
            .contains("Vulkan"));
        assert!(diagnose_exit_log("fuse: device not found, try modprobe fuse", Some(1))
            .unwrap()
            .contains("FUSE"));
        assert!(diagnose_exit_log("UnicodeDecodeError: 'utf-8' codec can't decode byte", Some(1))
            .unwrap()
            .contains("编码"));
        assert!(diagnose_exit_log("clean exit", Some(0)).is_none());
    }
}
