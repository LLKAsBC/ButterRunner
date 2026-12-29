use std::env;

/// Environment variables injected by AppImage `AppRun` that must never leak to host child processes
/// (especially `umu-run` / `/usr/bin/python3`, native game runtimes, and `unrar`).
const REMOVE_EXACT_VARS: &[&str] = &[
    "PYTHONHOME",
    "PYTHONPATH",
    "PYTHONUSERBASE",
    "APPDIR",
    "APPIMAGE",
    "ARGV0",
    "OWD",
    "PERLLIB",
    "GTK_PATH",
    "GTK_EXE_PREFIX",
    "GTK_DATA_PREFIX",
    "GSETTINGS_SCHEMA_DIR",
    "GIO_MODULE_DIR",
    "GDK_PIXBUF_MODULE_FILE",
    "GDK_PIXBUF_MODULEDIR",
    "QT_PLUGIN_PATH",
    "QML2_IMPORT_PATH",
];

const FILTER_PATH_LIST_VARS: &[&str] = &["LD_LIBRARY_PATH", "PATH", "XDG_DATA_DIRS", "LD_PRELOAD"];

/// Strip entries pointing inside `$APPDIR` or `/tmp/.mount_*` from a colon-separated env var.
/// Returns `None` when the variable becomes empty (caller should remove it).
pub fn filter_appimage_path_list(val: &str, appdir: Option<&str>) -> Option<String> {
    let appdir_clean = appdir.map(|s| s.trim_end_matches('/')).filter(|s| !s.is_empty());

    let kept: Vec<&str> = val
        .split(':')
        .filter(|seg| {
            let trimmed = seg.trim();
            if trimmed.is_empty() {
                return false;
            }
            if trimmed.contains("/tmp/.mount_") {
                return false;
            }
            if let Some(ad) = appdir_clean {
                if trimmed == ad || trimmed.starts_with(&format!("{}/", ad)) {
                    return false;
                }
            }
            true
        })
        .collect();

    if kept.is_empty() {
        None
    } else {
        Some(kept.join(":"))
    }
}

fn compute_sanitized_path_lists() -> Vec<(&'static str, Option<String>)> {
    let appdir = env::var("APPDIR").ok();
    FILTER_PATH_LIST_VARS
        .iter()
        .filter_map(|&key| {
            let val = env::var(key).ok()?;
            let filtered = filter_appimage_path_list(&val, appdir.as_deref());
            Some((key, filtered))
        })
        .collect()
}

pub fn sanitize_tokio_command(cmd: &mut tokio::process::Command) {
    for key in REMOVE_EXACT_VARS {
        cmd.env_remove(key);
    }
    for (key, new_val) in compute_sanitized_path_lists() {
        match new_val {
            Some(v) => {
                cmd.env(key, v);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
}

pub fn sanitize_std_command(cmd: &mut std::process::Command) {
    for key in REMOVE_EXACT_VARS {
        cmd.env_remove(key);
    }
    for (key, new_val) in compute_sanitized_path_lists() {
        match new_val {
            Some(v) => {
                cmd.env(key, v);
            }
            None => {
                cmd.env_remove(key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_appimage_mount_entries_preserving_host_paths() {
        let appdir = Some("/tmp/.mount_ButterXYZ");

        assert_eq!(
            filter_appimage_path_list(
                "/tmp/.mount_ButterXYZ/usr/lib:/tmp/.mount_Other/lib:/usr/lib64:/usr/local/lib",
                appdir
            ),
            Some("/usr/lib64:/usr/local/lib".into())
        );

        assert_eq!(
            filter_appimage_path_list("/tmp/.mount_ButterXYZ/usr/bin:/usr/bin:/bin", appdir),
            Some("/usr/bin:/bin".into())
        );

        assert_eq!(
            filter_appimage_path_list("/tmp/.mount_ButterXYZ/usr/share", appdir),
            None
        );

        assert_eq!(
            filter_appimage_path_list(
                "/tmp/.mount_ButterXYZ/usr/share:/usr/local/share:/usr/share",
                appdir
            ),
            Some("/usr/local/share:/usr/share".into())
        );
    }

    #[test]
    fn preserves_appimagedesk_xdg_portable_vars() {
        for xdg in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "XDG_STATE_HOME",
        ] {
            assert!(
                !REMOVE_EXACT_VARS.contains(&xdg),
                "{} must not be stripped",
                xdg
            );
            assert!(
                !FILTER_PATH_LIST_VARS.contains(&xdg),
                "{} must not be path-filtered",
                xdg
            );
        }
    }
}
