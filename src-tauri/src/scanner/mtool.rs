use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MtoolDetection {
    pub has_embedded_mtool: bool,
    pub embedded_mtool_exe: Option<String>,
    pub has_trs_data_bin: bool,
    pub has_manual_trans: bool,
    pub excluded_exes: HashSet<PathBuf>,
}

impl MtoolDetection {
    pub fn has_any_localization(&self) -> bool {
        self.has_embedded_mtool || self.has_trs_data_bin || self.has_manual_trans
    }
}

/// Detect embedded MTool executables/directories and offline translation files within a game root.
/// Uses bounded depth (max 3) so huge asset trees remain fast to scan.
pub fn detect_mtool_and_translation_files(game_root: &Path) -> MtoolDetection {
    let mut det = MtoolDetection::default();

    for entry in WalkDir::new(game_root)
        .max_depth(3)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        let path = entry.path();
        if path == game_root {
            continue;
        }
        let rel = match path.strip_prefix(game_root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let depth = rel.components().count();
        let file_name = entry.file_name().to_string_lossy();
        let lower = file_name.to_ascii_lowercase();

        if entry.file_type().is_dir() {
            if lower == "mtool" || lower == "mtool.app" {
                det.has_embedded_mtool = true;
                // Mark every exe inside MTool/ as excluded from game candidates.
                for sub in WalkDir::new(path).max_depth(3).into_iter().flatten() {
                    if sub.file_type().is_file()
                        && sub
                            .path()
                            .extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    {
                        let sub_name = sub.file_name().to_string_lossy().to_ascii_lowercase();
                        det.excluded_exes.insert(sub.path().to_path_buf());
                        if det.embedded_mtool_exe.is_none()
                            && (sub_name == "tool.exe" || sub_name.starts_with("mtool"))
                        {
                            det.embedded_mtool_exe =
                                Some(sub.path().to_string_lossy().to_string());
                        }
                    }
                }
            }
            continue;
        }

        // File checks
        if lower == "trsdata.bin" {
            det.has_trs_data_bin = true;
        } else if lower == "manualtransfile.json" {
            det.has_manual_trans = true;
        } else if lower.starts_with("mtool_config") {
            det.has_embedded_mtool = true;
        } else if depth <= 2 && (lower == "tool.exe" || lower == "mtool.exe" || (lower.starts_with("mtool") && lower.ends_with(".exe"))) {
            det.has_embedded_mtool = true;
            det.excluded_exes.insert(path.to_path_buf());
            if det.embedded_mtool_exe.is_none() {
                det.embedded_mtool_exe = Some(path.to_string_lossy().to_string());
            } else if lower == "tool.exe" && depth == 1 {
                // Prefer root-level Tool.exe if found.
                det.embedded_mtool_exe = Some(path.to_string_lossy().to_string());
            }
        }
    }

    det
}
