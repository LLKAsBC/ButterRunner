use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;

pub const OVERLAY_LABEL: &str = "subtitle-overlay";

pub fn open_subtitle_overlay(
    app: &AppHandle,
    paths: &AppPaths,
    db: &Database,
    game_id: &str,
) -> AppResult<Option<String>> {
    let settings = db.get_translator_settings()?;
    if let Some(existing) = app.get_webview_window(OVERLAY_LABEL) {
        let _ = existing.set_always_on_top(settings.overlay_always_on_top);
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(None);
    }

    let url = format!("index.html?window=overlay&gameId={}", game_id);
    let win = WebviewWindowBuilder::new(app, OVERLAY_LABEL, WebviewUrl::App(url.into()))
        .title("ButterRunner 字幕浮窗")
        .inner_size(760.0, 240.0)
        .min_inner_size(420.0, 150.0)
        .transparent(true)
        .decorations(false)
        .always_on_top(settings.overlay_always_on_top)
        .data_directory(paths.webview_dir.clone())
        .build()
        .map_err(|e| AppError::Other(format!("无法创建透明字幕浮窗: {}", e)))?;

    let mut warning = None;
    if settings.overlay_click_through {
        if let Err(e) = win.set_ignore_cursor_events(true) {
            warning = Some(format!(
                "当前桌面合成器暂不支持鼠标点击穿透，已自动保留普通悬浮模式: {}",
                e
            ));
        }
    }
    Ok(warning)
}

pub fn close_subtitle_overlay(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(OVERLAY_LABEL) {
        let _ = win.close();
    }
}

pub fn update_overlay_window_options(
    app: &AppHandle,
    always_on_top: bool,
    click_through: bool,
) -> AppResult<Option<String>> {
    let Some(win) = app.get_webview_window(OVERLAY_LABEL) else {
        return Ok(None);
    };
    let mut warnings = Vec::new();
    if let Err(e) = win.set_always_on_top(always_on_top) {
        warnings.push(format!("置顶切换失败: {}", e));
    }
    if let Err(e) = win.set_ignore_cursor_events(click_through) {
        warnings.push(format!(
            "当前桌面合成器暂不支持鼠标点击穿透，已回退普通悬浮模式（{}）",
            e
        ));
    }
    if warnings.is_empty() {
        Ok(None)
    } else {
        Ok(Some(warnings.join("；")))
    }
}
