use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::error::AppResult;

const FONT_SUBSTITUTES_MARKER: &str = "# ButterRunner CJK Font Substitutes";

/// Collect all installed `.ttc`, `.otf`, `.ttf` font files inside `fonts_root`.
pub fn collect_installed_fonts(fonts_root: &Path) -> Vec<PathBuf> {
    if !fonts_root.is_dir() {
        return Vec::new();
    }
    let mut fonts = Vec::new();
    for entry in WalkDir::new(fonts_root)
        .max_depth(4)
        .follow_links(false)
        .into_iter()
        .flatten()
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let ext = entry
            .path()
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "ttc" | "otf" | "ttf") {
            fonts.push(entry.path().to_path_buf());
        }
    }
    fonts.sort();
    fonts
}

/// Ensure prefix directory exists, link open-source CJK fonts into `drive_c/windows/Fonts/`,
/// and append safe font substitutes into `user.reg` if it already exists.
/// Returns the number of linked/copied font files.
pub fn ensure_prefix_and_link_fonts(prefix_path: &Path, fonts_root: &Path) -> AppResult<usize> {
    fs::create_dir_all(prefix_path)?;
    let wine_fonts_dir = prefix_path.join("drive_c").join("windows").join("Fonts");
    fs::create_dir_all(&wine_fonts_dir)?;

    let fonts = collect_installed_fonts(fonts_root);
    let mut linked_count = 0usize;

    for src in &fonts {
        if let Some(fname) = src.file_name() {
            let dst = wine_fonts_dir.join(fname);
            if dst.exists() || dst.symlink_metadata().is_ok() {
                // Re-link only if symlink is broken.
                if let Ok(meta) = dst.symlink_metadata() {
                    if meta.file_type().is_symlink() && !dst.exists() {
                        let _ = fs::remove_file(&dst);
                    } else {
                        linked_count += 1;
                        continue;
                    }
                }
            }
            if symlink(src, &dst).is_err() {
                fs::copy(src, &dst)?;
            }
            linked_count += 1;
        }
    }

    if linked_count > 0 {
        let user_reg = prefix_path.join("user.reg");
        if user_reg.is_file() {
            let _ = inject_font_substitutes(&user_reg);
        }
    }

    Ok(linked_count)
}

fn inject_font_substitutes(user_reg_path: &Path) -> AppResult<()> {
    let content = fs::read_to_string(user_reg_path)?;
    if content.contains(FONT_SUBSTITUTES_MARKER) {
        return Ok(());
    }

    let block = format!(
        "\n{marker}\n\
[Software\\\\Wine\\\\Fonts\\\\Replacements]\n\
\"MS Gothic\"=\"Noto Sans CJK JP\"\n\
\"MS PGothic\"=\"Noto Sans CJK JP\"\n\
\"MS UI Gothic\"=\"Noto Sans CJK JP\"\n\
\"MS Mincho\"=\"Noto Serif CJK JP\"\n\
\"Meiryo\"=\"Noto Sans CJK JP\"\n\
\"SimSun\"=\"Noto Sans CJK SC\"\n\
\"SimHei\"=\"Noto Sans CJK SC\"\n\
\"Microsoft YaHei\"=\"Noto Sans CJK SC\"\n\
\"@MS Gothic\"=\"Noto Sans CJK JP\"\n\
\"@MS PGothic\"=\"Noto Sans CJK JP\"\n",
        marker = FONT_SUBSTITUTES_MARKER
    );

    let mut updated = content;
    updated.push_str(&block);
    fs::write(user_reg_path, updated)?;
    Ok(())
}
