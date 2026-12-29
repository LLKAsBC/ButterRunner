use std::io::Cursor;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use ashpd::desktop::screencast::{CursorMode, Screencast, SourceType};
use ashpd::desktop::PersistMode;
use ashpd::enumflags2::BitFlags;
use base64::Engine;
use futures_util::StreamExt;
use image::{ImageFormat, RgbaImage};
use pipewire as pw;
use pipewire::spa::param::video::VideoFormat;
use pipewire::spa::pod::Pod;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::db::Database;
use crate::error::{AppError, AppResult};
use crate::paths::AppPaths;
use crate::translator::brain::{translate_image_crop, translate_turn, TranslateOutput, TranslateRequest};
use crate::translator::clipboard::is_near_duplicate;
use crate::translator::diff::{
    compute_dhash_rgba, crop_rgba_region, GameTranslatorConfig, NormalizedRoi, TypewriterDebouncer,
};
use crate::translator::local_llama::LocalLlamaManager;
use crate::translator::local_onnx::OnnxMtEngine;
use crate::translator::ocr::OnnxOcrEngine;

#[derive(Debug, Clone)]
pub struct CapturedFrame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub captured_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaptureStatus {
    pub active: bool,
    pub game_id: Option<String>,
    pub width: u32,
    pub height: u32,
    pub has_frame: bool,
    pub shortcut_registered: bool,
    pub shortcut_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PreviewFrameResponse {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct CaptureRuntime {
    stop_flag: Option<Arc<AtomicBool>>,
    game_id: Option<String>,
    shortcut_registered: bool,
    shortcut_note: Option<String>,
    auto_stop_flag: Option<Arc<AtomicBool>>,
    shortcut_task: Option<tokio::task::JoinHandle<()>>,
}

#[derive(Clone, Default)]
pub struct WindowCaptureManager {
    frame: Arc<Mutex<Option<CapturedFrame>>>,
    runtime: Arc<tokio::sync::Mutex<CaptureRuntime>>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn encode_rgba_to_png_bytes(rgba: &[u8], w: u32, h: u32) -> AppResult<Vec<u8>> {
    let img = RgbaImage::from_raw(w, h, rgba.to_vec())
        .ok_or_else(|| AppError::InvalidInput("图像尺寸与缓冲不匹配".into()))?;
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png)
        .map_err(|e| AppError::Other(format!("PNG 编码失败: {}", e)))?;
    Ok(buf.into_inner())
}

impl WindowCaptureManager {
    pub async fn status(&self) -> CaptureStatus {
        let rt = self.runtime.lock().await;
        let frame_info = self
            .frame
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|f| (f.width, f.height)));
        let active = rt
            .stop_flag
            .as_ref()
            .is_some_and(|f| !f.load(Ordering::SeqCst));
        CaptureStatus {
            active,
            game_id: if active { rt.game_id.clone() } else { None },
            width: frame_info.map(|x| x.0).unwrap_or(0),
            height: frame_info.map(|x| x.1).unwrap_or(0),
            has_frame: frame_info.is_some(),
            shortcut_registered: rt.shortcut_registered,
            shortcut_note: rt.shortcut_note.clone(),
        }
    }

    pub fn latest_frame(&self) -> Option<CapturedFrame> {
        self.frame.lock().ok().and_then(|g| g.clone())
    }

    pub fn latest_frame_preview(&self) -> AppResult<PreviewFrameResponse> {
        let frame = self.latest_frame().ok_or_else(|| {
            AppError::NotFound("尚未收到游戏窗口画面帧，请先点击“授权捕获游戏窗口”并在系统弹窗选择目标窗口。".into())
        })?;
        let png = encode_rgba_to_png_bytes(&frame.rgba, frame.width, frame.height)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(png);
        Ok(PreviewFrameResponse {
            data_url: format!("data:image/png;base64,{}", b64),
            width: frame.width,
            height: frame.height,
        })
    }

    pub async fn stop(&self) {
        let mut rt = self.runtime.lock().await;
        if let Some(flag) = rt.stop_flag.take() {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(aflag) = rt.auto_stop_flag.take() {
            aflag.store(true, Ordering::SeqCst);
        }
        if let Some(handle) = rt.shortcut_task.take() {
            handle.abort();
        }
        rt.game_id = None;
        rt.shortcut_registered = false;
        if let Ok(mut g) = self.frame.lock() {
            *g = None;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start(
        &self,
        app: AppHandle,
        paths: AppPaths,
        db: Database,
        llama_mgr: LocalLlamaManager,
        onnx_engine: OnnxMtEngine,
        ocr_engine: OnnxOcrEngine,
        game_id: String,
    ) -> AppResult<CaptureStatus> {
        self.stop().await;

        // 1. Strictly use XDG Desktop Portal ScreenCast (single Window only; NEVER spectacle/grim).
        let proxy = Screencast::new().await.map_err(|e| {
            AppError::Other(format!(
                "无法连接系统 XDG Desktop Portal ScreenCast（Wayland 授权通道不可用）。你可以改用“剪贴板监听模式”。详情: {}",
                e
            ))
        })?;
        let session = proxy.create_session().await.map_err(|e| {
            AppError::Other(format!("创建单窗口捕获会话失败: {}", e))
        })?;
        proxy
            .select_sources(
                &session,
                CursorMode::Hidden,
                BitFlags::from(SourceType::Window),
                false,
                None,
                PersistMode::DoNot,
            )
            .await
            .map_err(|e| AppError::Other(format!("请求选择单个游戏窗口失败: {}", e)))?;

        let response = proxy
            .start(&session, None)
            .await
            .map_err(|e| AppError::Other(format!("用户取消授权或系统拒绝共享窗口: {}", e)))?
            .response()
            .map_err(|e| AppError::Other(format!("获取窗口共享授权结果失败: {}", e)))?;

        let stream = response
            .streams()
            .first()
            .ok_or_else(|| AppError::NotFound("系统未返回可用的游戏窗口视频流".into()))?;
        let node_id = stream.pipe_wire_node_id();
        let fd: OwnedFd = proxy
            .open_pipe_wire_remote(&session)
            .await
            .map_err(|e| AppError::Other(format!("打开 PipeWire 视频流失败: {}", e)))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let thread_stop = stop_flag.clone();
        let frame_arc = self.frame.clone();

        std::thread::Builder::new()
            .name("butter-pipewire-capture".into())
            .spawn(move || {
                let _keep_session_alive = session;
                if let Err(err) = run_pipewire_loop(fd, node_id, frame_arc, thread_stop) {
                    eprintln!("PipeWire 单窗口捕获线程退出: {}", err);
                }
            })
            .map_err(|e| AppError::Other(format!("启动 PipeWire 线程失败: {}", e)))?;

        // 2. Try registering Wayland GlobalShortcuts (gracefully degrade if unsupported).
        let (shortcut_registered, shortcut_note, shortcut_task) = spawn_global_shortcuts(
            app.clone(),
            self.clone(),
            paths.clone(),
            db.clone(),
            llama_mgr.clone(),
            onnx_engine.clone(),
            ocr_engine.clone(),
            game_id.clone(),
        )
        .await;

        // 3. Optional auto-diff loop (sleeps completely when trigger_mode == "hotkey", 0 Token).
        let auto_stop_flag = Arc::new(AtomicBool::new(false));
        let auto_stop_clone = auto_stop_flag.clone();
        let mgr_clone = self.clone();
        let app_auto = app.clone();
        let paths_auto = paths.clone();
        let db_auto = db.clone();
        let llama_auto = llama_mgr.clone();
        let onnx_auto = onnx_engine.clone();
        let ocr_auto = ocr_engine.clone();
        let gid_auto = game_id.clone();

        tokio::spawn(async move {
            let mut debouncer = TypewriterDebouncer::new(300, 5);
            let mut last_ocr_text = String::new();
            while !auto_stop_clone.load(Ordering::SeqCst) {
                tokio::time::sleep(std::time::Duration::from_millis(140)).await;
                let Ok(tcfg) = db_auto.get_translator_settings() else {
                    continue;
                };
                if tcfg.trigger_mode != "auto" {
                    // Hotkey mode: complete sleep, 0 OCR / 0 LLM cost.
                    continue;
                }
                let Ok(raw_cfg) = db_auto.get_game_translator_cfg_json(&gid_auto) else {
                    continue;
                };
                let gcfg = GameTranslatorConfig::from_json_str(&raw_cfg);
                let Some(d_roi) = gcfg.dialogue_roi else {
                    continue;
                };
                let Some(frame) = mgr_clone.latest_frame() else {
                    continue;
                };
                let Ok((crop, cw, ch)) = crop_rgba_region(&frame.rgba, frame.width, frame.height, d_roi) else {
                    continue;
                };
                let hash = compute_dhash_rgba(&crop, cw, ch);
                if debouncer.observe(hash, now_ms()) {
                    if let Ok(out) = capture_and_translate_dialogue(
                        &mgr_clone,
                        &paths_auto,
                        &db_auto,
                        &llama_auto,
                        &onnx_auto,
                        &ocr_auto,
                        &gid_auto,
                        Some(&last_ocr_text),
                    )
                    .await
                    {
                        last_ocr_text = out.source_text.clone();
                        let _ = app_auto.emit("translator://subtitle", out);
                    }
                }
            }
        });

        {
            let mut rt = self.runtime.lock().await;
            rt.stop_flag = Some(stop_flag);
            rt.game_id = Some(game_id);
            rt.shortcut_registered = shortcut_registered;
            rt.shortcut_note = shortcut_note;
            rt.auto_stop_flag = Some(auto_stop_flag);
            rt.shortcut_task = shortcut_task;
        }

        Ok(self.status().await)
    }
}

#[allow(clippy::too_many_arguments)]
async fn spawn_global_shortcuts(
    app: AppHandle,
    mgr: WindowCaptureManager,
    paths: AppPaths,
    db: Database,
    llama_mgr: LocalLlamaManager,
    onnx_engine: OnnxMtEngine,
    ocr_engine: OnnxOcrEngine,
    game_id: String,
) -> (bool, Option<String>, Option<tokio::task::JoinHandle<()>>) {
    let tcfg = db.get_translator_settings().unwrap_or_default();
    let gs = match GlobalShortcuts::new().await {
        Ok(p) => p,
        Err(e) => {
            return (
                false,
                Some(format!("当前桌面环境不支持全局快捷键门户（{}），可直接使用浮窗按钮触发。", e)),
                None,
            );
        }
    };
    let session = match gs.create_session().await {
        Ok(s) => s,
        Err(e) => {
            return (
                false,
                Some(format!("创建全局快捷键会话失败（{}），可直接使用浮窗按钮触发。", e)),
                None,
            );
        }
    };
    let shortcuts = [
        NewShortcut::new("butter_translate_dialogue", "ButterRunner：翻译游戏台词")
            .preferred_trigger(Some(tcfg.hotkey_translate.as_str())),
        NewShortcut::new("butter_quick_area", "ButterRunner：局部框选快译")
            .preferred_trigger(Some(tcfg.hotkey_quick_area.as_str())),
    ];
    if let Err(e) = gs.bind_shortcuts(&session, &shortcuts, None).await {
        return (
            false,
            Some(format!("快捷键绑定未完成（{}），仍可直接使用浮窗按钮触发。", e)),
            None,
        );
    }

    let handle = tokio::spawn(async move {
        let _keep_session = session;
        if let Ok(mut stream) = gs.receive_activated().await {
            while let Some(activated) = stream.next().await {
                match activated.shortcut_id() {
                    "butter_translate_dialogue" => {
                        match capture_and_translate_dialogue(
                            &mgr,
                            &paths,
                            &db,
                            &llama_mgr,
                            &onnx_engine,
                            &ocr_engine,
                            &game_id,
                            None,
                        )
                        .await
                        {
                            Ok(out) => {
                                let _ = app.emit("translator://subtitle", out);
                            }
                            Err(e) => {
                                let _ = app.emit(
                                    "translator://error",
                                    serde_json::json!({ "game_id": game_id, "message": e.to_string() }),
                                );
                            }
                        }
                    }
                    "butter_quick_area" => {
                        let _ = app.emit("translator://open-quick-area", serde_json::json!({ "game_id": game_id }));
                    }
                    _ => {}
                }
            }
        }
    });

    (
        true,
        Some("已通过系统 GlobalShortcuts 注册热键（若未生效，可在 KDE 系统设置 → 快捷键中确认绑定）。".into()),
        Some(handle),
    )
}

#[allow(clippy::too_many_arguments)]
pub async fn capture_and_translate_dialogue(
    mgr: &WindowCaptureManager,
    paths: &AppPaths,
    db: &Database,
    llama_mgr: &LocalLlamaManager,
    onnx_engine: &OnnxMtEngine,
    ocr_engine: &OnnxOcrEngine,
    game_id: &str,
    dedup_against: Option<&str>,
) -> AppResult<TranslateOutput> {
    let frame = mgr.latest_frame().ok_or_else(|| {
        AppError::NotFound("尚未捕获到游戏窗口画面，请先授权捕获目标窗口。".into())
    })?;
    let raw_cfg = db.get_game_translator_cfg_json(game_id)?;
    let gcfg = GameTranslatorConfig::from_json_str(&raw_cfg);
    let dialogue_roi = gcfg.dialogue_roi.ok_or_else(|| {
        AppError::InvalidInput("尚未配置台词识别区域（ROI），请先点击“配置识别区域”。".into())
    })?;

    let (d_rgba, dw, dh) = crop_rgba_region(&frame.rgba, frame.width, frame.height, dialogue_roi)?;
    let dylib = OnnxMtEngine::resolve_dylib(db)?;
    let ocr_dir = OnnxOcrEngine::resolve_model_dir(db)?;

    let ocr_d = ocr_engine.clone();
    let dylib_d = dylib.clone();
    let dir_d = ocr_dir.clone();
    let dialogue_text = tokio::task::spawn_blocking(move || {
        ocr_d.recognize_rgba_blocking(&dylib_d, &dir_d, &d_rgba, dw, dh)
    })
    .await
    .map_err(|e| AppError::Other(format!("OCR 线程异常: {}", e)))??;

    if dialogue_text.trim().is_empty() {
        return Err(AppError::NotFound("当前识别区域内未检测到文字。".into()));
    }
    if let Some(prev) = dedup_against {
        if !prev.is_empty() && is_near_duplicate(prev, &dialogue_text) {
            return Err(AppError::Conflict("台词与上一句重复，已自动跳过。".into()));
        }
    }

    let speaker_src = if let Some(s_roi) = gcfg.speaker_roi {
        if let Ok((s_rgba, sw, sh)) = crop_rgba_region(&frame.rgba, frame.width, frame.height, s_roi) {
            let ocr_s = ocr_engine.clone();
            tokio::task::spawn_blocking(move || {
                ocr_s.recognize_rgba_blocking(&dylib, &ocr_dir, &s_rgba, sw, sh)
            })
            .await
            .ok()
            .and_then(|r| r.ok())
            .filter(|s| !s.trim().is_empty())
        } else {
            None
        }
    } else {
        None
    };

    let req = TranslateRequest {
        game_id: game_id.to_string(),
        speaker_src,
        source_text: dialogue_text,
        source_mode: "ocr".into(),
        request_notes: false,
        record_history: true,
    };
    translate_turn(paths, db, llama_mgr, onnx_engine, &req).await
}

#[allow(clippy::too_many_arguments)]
pub async fn capture_and_translate_quick_area(
    mgr: &WindowCaptureManager,
    paths: &AppPaths,
    db: &Database,
    llama_mgr: &LocalLlamaManager,
    onnx_engine: &OnnxMtEngine,
    ocr_engine: &OnnxOcrEngine,
    game_id: &str,
    roi: NormalizedRoi,
    use_vision: bool,
) -> AppResult<TranslateOutput> {
    let frame = mgr.latest_frame().ok_or_else(|| {
        AppError::NotFound("尚未捕获到游戏窗口画面，请先授权捕获目标窗口。".into())
    })?;
    let (rgba, cw, ch) = crop_rgba_region(&frame.rgba, frame.width, frame.height, roi)?;

    if use_vision {
        let png = encode_rgba_to_png_bytes(&rgba, cw, ch)?;
        return translate_image_crop(paths, db, game_id, &png, true).await;
    }

    let dylib = OnnxMtEngine::resolve_dylib(db)?;
    let ocr_dir = OnnxOcrEngine::resolve_model_dir(db)?;
    let ocr_clone = ocr_engine.clone();
    let text = tokio::task::spawn_blocking(move || {
        ocr_clone.recognize_rgba_blocking(&dylib, &ocr_dir, &rgba, cw, ch)
    })
    .await
    .map_err(|e| AppError::Other(format!("OCR 线程异常: {}", e)))??;

    if text.trim().is_empty() {
        return Err(AppError::NotFound(
            "未识别出文字。若是单个孤立假名或艺术字，建议勾选“直接交给视觉模型识图”重试。".into(),
        ));
    }

    let req = TranslateRequest {
        game_id: game_id.to_string(),
        speaker_src: None,
        source_text: text,
        source_mode: "quick_area".into(),
        request_notes: true,
        record_history: false,
    };
    translate_turn(paths, db, llama_mgr, onnx_engine, &req).await
}

fn convert_frame_to_rgba(
    src: &[u8],
    width: u32,
    height: u32,
    stride: usize,
    fmt: VideoFormat,
) -> Option<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || stride < w * 4 || src.len() < stride * (h - 1) + w * 4 {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let srow = &src[y * stride..y * stride + w * 4];
        let drow = &mut out[y * w * 4..(y + 1) * w * 4];
        match fmt {
            VideoFormat::BGRA | VideoFormat::BGRx => {
                for x in 0..w {
                    let s = x * 4;
                    drow[s] = srow[s + 2];
                    drow[s + 1] = srow[s + 1];
                    drow[s + 2] = srow[s];
                    drow[s + 3] = 255;
                }
            }
            VideoFormat::RGBA | VideoFormat::RGBx => {
                drow.copy_from_slice(srow);
                for x in 0..w {
                    drow[x * 4 + 3] = 255;
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

fn run_pipewire_loop(
    fd: OwnedFd,
    node_id: u32,
    frame_arc: Arc<Mutex<Option<CapturedFrame>>>,
    stop_flag: Arc<AtomicBool>,
) -> AppResult<()> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopBox::new(None)
        .map_err(|e| AppError::Other(format!("初始化 PipeWire MainLoop 失败: {}", e)))?;
    let context = pw::context::ContextBox::new(mainloop.loop_(), None)
        .map_err(|e| AppError::Other(format!("创建 PipeWire Context 失败: {}", e)))?;
    let core = context
        .connect_fd(fd, None)
        .map_err(|e| AppError::Other(format!("连接 PipeWire fd 失败: {}", e)))?;

    let stream = pw::stream::StreamBox::new(
        &core,
        "butter-runner-capture",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
        },
    )
    .map_err(|e| AppError::Other(format!("创建 PipeWire 视频流失败: {}", e)))?;

    let format_state = Arc::new(Mutex::new((0u32, 0u32, VideoFormat::Unknown)));
    let fmt_param = format_state.clone();
    let fmt_proc = format_state.clone();
    let frame_proc = frame_arc.clone();

    let _listener = stream
        .add_local_listener_with_user_data(())
        .param_changed(move |_, _, id, param| {
            let Some(param) = param else { return };
            if id != pw::spa::param::ParamType::Format.as_raw() {
                return;
            }
            if let Ok((media_type, media_subtype)) =
                pw::spa::param::format_utils::parse_format(param)
            {
                if media_type == pw::spa::param::format::MediaType::Video
                    && media_subtype == pw::spa::param::format::MediaSubtype::Raw
                {
                    let mut info = pw::spa::param::video::VideoInfoRaw::new();
                    if info.parse(param).is_ok() {
                        if let Ok(mut st) = fmt_param.lock() {
                            *st = (info.size().width, info.size().height, info.format());
                        }
                    }
                }
            }
        })
        .process(move |stream, _| {
            let Some(mut buffer) = stream.dequeue_buffer() else {
                return;
            };
            let datas = buffer.datas_mut();
            if datas.is_empty() {
                return;
            }
            let (w, h, fmt) = fmt_proc
                .lock()
                .map(|g| *g)
                .unwrap_or((0, 0, VideoFormat::Unknown));
            if w == 0 || h == 0 {
                return;
            }
            let chunk = datas[0].chunk();
            let stride = chunk.stride() as usize;
            let offset = chunk.offset() as usize;
            let size = chunk.size() as usize;
            if let Some(raw) = datas[0].data() {
                if offset + size <= raw.len() {
                    if let Some(rgba) =
                        convert_frame_to_rgba(&raw[offset..offset + size], w, h, stride.max(w as usize * 4), fmt)
                    {
                        if let Ok(mut fg) = frame_proc.lock() {
                            *fg = Some(CapturedFrame {
                                rgba,
                                width: w,
                                height: h,
                                captured_at_ms: now_ms(),
                            });
                        }
                    }
                }
            }
        })
        .register()
        .map_err(|e| AppError::Other(format!("注册 PipeWire 监听失败: {}", e)))?;

    let mut obj = pw::spa::pod::object!(
        pw::spa::utils::SpaTypes::ObjectParamFormat,
        pw::spa::param::ParamType::EnumFormat,
        pw::spa::pod::property!(
            pw::spa::param::format::FormatProperties::MediaType,
            Id,
            pw::spa::param::format::MediaType::Video
        ),
        pw::spa::pod::property!(
            pw::spa::param::format::FormatProperties::MediaSubtype,
            Id,
            pw::spa::param::format::MediaSubtype::Raw
        ),
        pw::spa::pod::property!(
            pw::spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRA,
            VideoFormat::BGRA,
            VideoFormat::BGRx,
            VideoFormat::RGBA,
            VideoFormat::RGBx
        ),
    );
    let values: Vec<u8> = pw::spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &pw::spa::pod::Value::Object(obj.clone()),
    )
    .map_err(|e| AppError::Other(format!("序列化 PipeWire 视频参数失败: {}", e)))?
    .0
    .into_inner();
    let _ = &mut obj;
    let mut params = [Pod::from_bytes(&values).ok_or_else(|| AppError::Other("无效的视频 Pod".into()))?];

    stream
        .connect(
            pw::spa::utils::Direction::Input,
            Some(node_id),
            pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
            &mut params,
        )
        .map_err(|e| AppError::Other(format!("连接 PipeWire 视频节点失败: {}", e)))?;

    // Use manual iterate loop so we exit cleanly when stop_flag is set.
    let raw_loop = mainloop.loop_();
    while !stop_flag.load(Ordering::SeqCst) {
        raw_loop.iterate(std::time::Duration::from_millis(80));
    }

    Ok(())
}
