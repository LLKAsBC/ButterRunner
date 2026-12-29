use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tauri::{AppHandle, Emitter};

use crate::db::{
    AppendHistoryInput, AppSettings, Database, GlossaryEntry, ProxyMode,
    TranslationHistoryEntry, UpsertGlossaryInput,
};
use crate::error::{AppError, AppResult};
use crate::mtool::trans_files::{backup_translation_files, inspect_translation_files};
use crate::paths::AppPaths;
use crate::translator::kana_notes::analyze_kana_puzzle_notes;
use crate::translator::local_llama::LocalLlamaManager;
use crate::translator::local_onnx::{
    apply_glossary_placeholders, restore_glossary_placeholders, OnnxMtEngine,
};
use crate::translator::secrets::{load_api_key, redact_secret};

const STOP_TERMS: &[&str] = &[
    "これ", "それ", "あれ", "どれ", "ここ", "そこ", "あそこ", "私", "僕", "俺", "あなた", "彼女", "彼",
    "今日", "明日", "昨日", "本当", "大丈夫", "ありがとう", "ごめん", "おはよう", "こんにちは",
    "こんばんは", "さようなら", "はい", "いいえ", "そう", "どう", "なに", "なん", "だれ",
    "the", "and", "you", "this", "that", "what", "when", "where", "here", "there",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateRequest {
    pub game_id: String,
    pub speaker_src: Option<String>,
    pub source_text: String,
    #[serde(default = "default_source_mode")]
    pub source_mode: String, // "manual" | "clipboard" | "ocr" | "vision" | "manual_trans"
    #[serde(default)]
    pub request_notes: bool,
    #[serde(default = "default_true")]
    pub record_history: bool,
}

fn default_source_mode() -> String {
    "manual".into()
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateOutput {
    pub speaker_src: Option<String>,
    pub speaker_dst: Option<String>,
    pub source_text: String,
    pub translated_text: String,
    pub notes: Option<String>,
    pub new_terms_added: usize,
    pub backend_used: String,
    pub latency_ms: u64,
    pub history_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ParsedNewTerm {
    pub source: String,
    pub target: String,
    #[serde(default = "default_other_category")]
    pub category: String,
}

fn default_other_category() -> String {
    "other".into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLlmPayload {
    pub speaker_dst: Option<String>,
    pub translation: String,
    pub notes: Option<String>,
    pub new_terms: Vec<(String, String, String)>,
    pub parse_fallback: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct BatchTranslateProgress {
    pub game_id: String,
    pub phase: String, // "running" | "completed" | "cancelled" | "failed"
    pub total: usize,
    pub completed: usize,
    pub message: String,
}

pub fn build_translation_http_client(
    app_settings: &AppSettings,
    base_url: &str,
    timeout_ms: u64,
) -> AppResult<Client> {
    let is_local = base_url.contains("127.0.0.1")
        || base_url.contains("localhost")
        || base_url.contains("[::1]");
    let mut builder = Client::builder()
        .user_agent("ButterRunner/1.0.0")
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_millis(timeout_ms.clamp(3_000, 180_000)));

    if is_local {
        builder = builder.no_proxy();
    } else {
        match app_settings.proxy_mode {
            ProxyMode::Direct => {
                builder = builder.no_proxy();
            }
            ProxyMode::System => {}
            ProxyMode::Custom => {
                let url = app_settings.proxy_url.trim();
                if !url.is_empty() {
                    let proxy = Proxy::all(url).map_err(|e| {
                        AppError::InvalidInput(format!("代理地址格式无效 ({}): {}", url, e))
                    })?;
                    builder = builder.proxy(proxy);
                }
            }
        }
    }
    builder.build().map_err(Into::into)
}

pub fn collect_matched_glossary<'a>(
    glossary: &'a [GlossaryEntry],
    speaker_src: Option<&str>,
    source_text: &str,
) -> Vec<&'a GlossaryEntry> {
    let mut matched: Vec<&GlossaryEntry> = Vec::new();
    for entry in glossary {
        let hit_spk = speaker_src.is_some_and(|s| s.contains(&entry.source_term));
        let hit_txt = source_text.contains(&entry.source_term);
        if hit_spk || hit_txt {
            matched.push(entry);
        }
    }
    // Keep locked entries first, then highest hit_count.
    matched.sort_by(|a, b| {
        let la = if a.status == "locked" { 0 } else { 1 };
        let lb = if b.status == "locked" { 0 } else { 1 };
        la.cmp(&lb).then_with(|| b.hit_count.cmp(&a.hit_count))
    });
    matched
}

/// Build System + User prompt pair incorporating matched glossary (locked first),
/// sliding window chapter context, and optional beginner document explanation instructions.
pub fn build_translation_prompts(
    matched_glossary: &[&GlossaryEntry],
    context_history: &[TranslationHistoryEntry],
    speaker_src: Option<&str>,
    source_text: &str,
    request_notes: bool,
) -> (String, String) {
    let glossary_block = if matched_glossary.is_empty() {
        "（当前句子暂无命中词条）".to_string()
    } else {
        matched_glossary
            .iter()
            .take(30)
            .map(|g| {
                let tag = if g.status == "locked" { "已锁定" } else { "自动" };
                format!("- {} => {}（{} / {}）", g.source_term, g.target_term, g.category, tag)
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let notes_instruction = if request_notes {
        "5. 本次需要额外输出 `notes`（日语零基础文档解释）：\n   - 若原文包含单独的平/片假名（如 あ/い/う、ア/イ/ウ），请逐一列出罗马音读法、五十音行位及可能对应的字母/数字/顺序密码线索；\n   - 若包含日语双关、汉字拆字、特定称谓或文化梗，用通俗简短的中文说明；确实无特殊知识点时填 null。"
    } else {
        "5. `notes` 字段默认填 null（除非遇到极明显的假名密码、谐音双关等影响理解的线索）。"
    };

    let system_prompt = format!(
        "你是一位精通日系视觉小说/RPG 剧情的本地化翻译专家。请将玩家提供的台词或画面文字准确、自然、符合角色口吻地翻译为简体中文。\n\
\n\
【硬性要求】\n\
1. 若下方给出【专有名词与人名表】，必须严格使用表中指定的中文译名，严禁自行改名或音译变体。\n\
2. 结合【近期剧情上下文】保持人称、敬语/口吻与省略主语的连贯性。\n\
3. 保留必要的标点与语气停顿，不要输出解释、注释或多余前后缀。\n\
4. 仅返回合法 JSON，不要包含 Markdown 代码块。\n\
{notes_instruction}\n\
\n\
【专有名词与人名表】\n\
{glossary_block}\n\
\n\
【输出 JSON 格式】\n\
{{\"speaker_dst\": \"说话人中文译名或null\", \"translation\": \"简体中文译文\", \"notes\": \"文档解释或null\", \"new_terms\": [{{\"source\": \"原文词\", \"target\": \"建议译名\", \"category\": \"person|title|place|skill|other\"}}]}}"
    );

    let mut user_parts = Vec::new();
    if !context_history.is_empty() {
        let lines: Vec<String> = context_history
            .iter()
            .map(|h| match (&h.speaker_dst, &h.speaker_src) {
                (Some(dst), _) => format!("[{}] {} -> {}", dst, h.source_text, h.translated_text),
                (None, Some(src)) => format!("[{}] {} -> {}", src, h.source_text, h.translated_text),
                (None, None) => format!("{} -> {}", h.source_text, h.translated_text),
            })
            .collect();
        user_parts.push(format!("【近期剧情上下文】\n{}", lines.join("\n")));
    }

    let target_line = match speaker_src.map(str::trim).filter(|s| !s.is_empty()) {
        Some(spk) => format!("【待翻译】\n说话人: {}\n正文: {}", spk, source_text.trim()),
        None => format!("【待翻译】\n{}", source_text.trim()),
    };
    user_parts.push(target_line);

    (system_prompt, user_parts.join("\n\n"))
}

fn strip_code_fences(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```json") {
        if let Some(end) = rest.rfind("```") {
            return rest[..end].trim();
        }
    }
    if let Some(rest) = trimmed.strip_prefix("```") {
        if let Some(end) = rest.rfind("```") {
            return rest[..end].trim();
        }
    }
    trimmed
}

/// Resilient parser for LLM JSON output. Never panics or pollutes glossary on malformed output.
pub fn parse_llm_translation_response(raw: &str) -> ParsedLlmPayload {
    let candidate = strip_code_fences(raw);
    let json_slice = if candidate.starts_with('{') && candidate.ends_with('}') {
        Some(candidate)
    } else if let (Some(s), Some(e)) = (candidate.find('{'), candidate.rfind('}')) {
        if e > s {
            Some(&candidate[s..=e])
        } else {
            None
        }
    } else {
        None
    };

    if let Some(slice) = json_slice {
        if let Ok(val) = serde_json::from_str::<Value>(slice) {
            if let Some(obj) = val.as_object() {
                let translation = obj
                    .get("translation")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                if let Some(tr) = translation {
                    let speaker_dst = obj
                        .get("speaker_dst")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
                        .map(ToOwned::to_owned);
                    let notes = obj
                        .get("notes")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("null"))
                        .map(ToOwned::to_owned);
                    let new_terms = obj
                        .get("new_terms")
                        .and_then(Value::as_array)
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| serde_json::from_value::<ParsedNewTerm>(item.clone()).ok())
                                .map(|t| (t.source, t.target, t.category))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default();

                    return ParsedLlmPayload {
                        speaker_dst,
                        translation: tr,
                        notes,
                        new_terms,
                        parse_fallback: false,
                    };
                }
            }
        }
    }

    // Safe fallback: treat plain text output as translation without injecting glossary terms.
    ParsedLlmPayload {
        speaker_dst: None,
        translation: candidate.trim().to_string(),
        notes: None,
        new_terms: Vec::new(),
        parse_fallback: true,
    }
}

pub fn filter_valid_new_terms(raw_terms: &[(String, String, String)]) -> Vec<(String, String, String)> {
    raw_terms
        .iter()
        .filter_map(|(src, dst, cat)| {
            let s = src.trim();
            let d = dst.trim();
            let char_len = s.chars().count();
            if !(2..=16).contains(&char_len) || d.is_empty() || d.chars().count() > 24 {
                return None;
            }
            if s == d {
                return None;
            }
            let lower = s.to_ascii_lowercase();
            if STOP_TERMS.iter().any(|w| *w == s || *w == lower) {
                return None;
            }
            let clean_cat = match cat.as_str() {
                "person" | "title" | "place" | "skill" | "other" => cat.as_str(),
                _ => "other",
            };
            Some((s.to_string(), d.to_string(), clean_cat.to_string()))
        })
        .collect()
}

pub async fn call_openai_chat(
    client: &Client,
    base_url: &str,
    api_key: Option<&str>,
    model: &str,
    system_prompt: &str,
    user_prompt: &str,
    temperature: f32,
) -> AppResult<String> {
    let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let body = json!({
        "model": model,
        "temperature": temperature,
        "messages": [
            { "role": "system", "content": system_prompt },
            { "role": "user", "content": user_prompt }
        ]
    });

    let mut req = client.post(&endpoint).json(&body);
    if let Some(key) = api_key.map(str::trim).filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }

    let resp = req.send().await.map_err(|e| {
        let msg = redact_secret(&format!("请求翻译接口失败: {}", e), api_key);
        AppError::Other(msg)
    })?;

    let status = resp.status();
    let text = resp.text().await.map_err(|e| {
        AppError::Other(redact_secret(&format!("读取翻译响应失败: {}", e), api_key))
    })?;

    if !status.is_success() {
        let snippet: String = text.chars().take(240).collect();
        let msg = redact_secret(
            &format!("翻译接口返回错误 HTTP {}: {}", status.as_u16(), snippet),
            api_key,
        );
        return Err(AppError::Other(msg));
    }

    let val: Value = serde_json::from_str(&text).map_err(|e| {
        AppError::Other(redact_secret(
            &format!("翻译接口响应不是合法 JSON: {}", e),
            api_key,
        ))
    })?;
    let content = val
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Other("翻译接口返回缺少 choices[0].message.content".into()))?;
    Ok(content.to_string())
}

pub async fn translate_turn(
    paths: &AppPaths,
    db: &Database,
    llama_mgr: &LocalLlamaManager,
    onnx_engine: &OnnxMtEngine,
    req: &TranslateRequest,
) -> AppResult<TranslateOutput> {
    let source_text = req.source_text.trim();
    if source_text.is_empty() {
        return Err(AppError::InvalidInput("待翻译文本不能为空".into()));
    }
    let started = Instant::now();
    let tcfg = db.get_translator_settings()?;
    let app_settings = db.get_app_settings()?;
    let glossary = db.list_glossary(&req.game_id)?;
    let matched = collect_matched_glossary(&glossary, req.speaker_src.as_deref(), source_text);
    let epoch = db.get_current_chapter_epoch(&req.game_id)?;
    let context_history = if req.record_history {
        db.list_context_history(&req.game_id, epoch, tcfg.context_window_size)?
    } else {
        Vec::new()
    };

    let want_notes = req.request_notes || tcfg.enable_notes_in_dialogue;
    let kana_hint = analyze_kana_puzzle_notes(source_text);

    let (speaker_dst, translated_text, notes, valid_new_terms, backend_used) = match tcfg.backend.as_str() {
        "local_onnx" => {
            let dylib = OnnxMtEngine::resolve_dylib(db)?;
            let model_dir = OnnxMtEngine::resolve_model_dir(db)?;
            let (masked_text, placeholder_map) = apply_glossary_placeholders(source_text, &glossary);
            let speaker_dst = req
                .speaker_src
                .as_deref()
                .and_then(|spk| {
                    glossary
                        .iter()
                        .find(|g| g.source_term == spk.trim())
                        .map(|g| g.target_term.clone())
                });

            let engine_clone = onnx_engine.clone();
            let src_lang = tcfg.onnx_src_lang.clone();
            let tgt_lang = tcfg.onnx_tgt_lang.clone();
            let mt_raw = tokio::task::spawn_blocking(move || {
                engine_clone.translate_blocking(&dylib, &model_dir, &masked_text, &src_lang, &tgt_lang)
            })
            .await
            .map_err(|e| AppError::Other(format!("ONNX 推理线程异常: {}", e)))??;

            let restored = restore_glossary_placeholders(&mt_raw, &placeholder_map);
            (
                speaker_dst,
                restored,
                kana_hint.clone(),
                Vec::new(),
                "local_onnx".to_string(),
            )
        }
        "local_llama" => {
            let base_url = llama_mgr.ensure_running_and_base_url(db, &tcfg).await?;
            let client = build_translation_http_client(&app_settings, &base_url, 60_000)?;
            let (sys_p, user_p) = build_translation_prompts(
                &matched,
                &context_history,
                req.speaker_src.as_deref(),
                source_text,
                want_notes,
            );
            let raw = call_openai_chat(
                &client,
                &base_url,
                None,
                "local-model",
                &sys_p,
                &user_p,
                tcfg.openai_temperature.min(0.4),
            )
            .await?;
            let parsed = parse_llm_translation_response(&raw);
            let final_notes = parsed.notes.or_else(|| kana_hint.clone());
            let new_terms = if parsed.parse_fallback {
                Vec::new()
            } else {
                filter_valid_new_terms(&parsed.new_terms)
            };
            (
                parsed.speaker_dst,
                parsed.translation,
                final_notes,
                new_terms,
                "local_llama".to_string(),
            )
        }
        _ => {
            let base_url = tcfg.openai_base_url.trim();
            if base_url.is_empty() {
                return Err(AppError::InvalidInput("请先在设置中填写 OpenAI 兼容接口 Base URL".into()));
            }
            let api_key = load_api_key(paths).map(|(k, _)| k);
            let client =
                build_translation_http_client(&app_settings, base_url, tcfg.openai_timeout_ms)?;
            let (sys_p, user_p) = build_translation_prompts(
                &matched,
                &context_history,
                req.speaker_src.as_deref(),
                source_text,
                want_notes,
            );
            let raw = call_openai_chat(
                &client,
                base_url,
                api_key.as_deref(),
                tcfg.openai_model.trim(),
                &sys_p,
                &user_p,
                tcfg.openai_temperature,
            )
            .await?;
            let parsed = parse_llm_translation_response(&raw);
            let final_notes = parsed.notes.or_else(|| kana_hint.clone());
            let new_terms = if parsed.parse_fallback {
                Vec::new()
            } else {
                filter_valid_new_terms(&parsed.new_terms)
            };
            (
                parsed.speaker_dst,
                parsed.translation,
                final_notes,
                new_terms,
                "openai".to_string(),
            )
        }
    };

    // Record hits for matched glossary terms.
    let hit_ids: Vec<i64> = matched.iter().map(|g| g.id).collect();
    let _ = db.record_glossary_hits(&hit_ids);

    // Insert new auto terms (DAO guarantees `locked` entries are never overwritten).
    let mut new_terms_added = 0usize;
    if req.record_history {
        for (src, dst, cat) in valid_new_terms {
            let already_exists = glossary.iter().any(|g| g.source_term == src);
            if !already_exists {
                let _ = db.upsert_glossary_term(&UpsertGlossaryInput {
                    game_id: req.game_id.clone(),
                    source_term: src,
                    target_term: dst,
                    category: cat,
                    status: "auto".into(),
                    notes: String::new(),
                });
                new_terms_added += 1;
            }
        }
        // If dual-box speaker was supplied and yielded a new translation, remember it as auto person.
        if let (Some(ref spk_s), Some(ref spk_d)) = (&req.speaker_src, &speaker_dst) {
            let s = spk_s.trim();
            let d = spk_d.trim();
            if !s.is_empty() && !d.is_empty() && !glossary.iter().any(|g| g.source_term == s) {
                let _ = db.upsert_glossary_term(&UpsertGlossaryInput {
                    game_id: req.game_id.clone(),
                    source_term: s.to_string(),
                    target_term: d.to_string(),
                    category: "person".into(),
                    status: "auto".into(),
                    notes: String::new(),
                });
                new_terms_added += 1;
            }
        }
    }

    let history_id = if req.record_history {
        db.append_translation_history(&AppendHistoryInput {
            game_id: req.game_id.clone(),
            speaker_src: req.speaker_src.clone(),
            speaker_dst: speaker_dst.clone(),
            source_text: source_text.to_string(),
            translated_text: translated_text.clone(),
            source_mode: req.source_mode.clone(),
            chapter_epoch: epoch,
            notes: notes.clone().unwrap_or_default(),
        })
        .ok()
        .map(|h| h.id)
    } else {
        None
    };

    Ok(TranslateOutput {
        speaker_src: req.speaker_src.clone(),
        speaker_dst,
        source_text: source_text.to_string(),
        translated_text,
        notes,
        new_terms_added,
        backend_used,
        latency_ms: started.elapsed().as_millis() as u64,
        history_id,
    })
}

/// Apply translated entries back into a `ManualTransFile.json` object while strictly preserving
/// `MTool_Meta_DO_NOT_REMOVE` and every original key.
pub fn apply_manual_trans_updates(
    map: &mut Map<String, Value>,
    updates: &[(String, String)],
) -> usize {
    let mut updated = 0usize;
    for (k, v) in updates {
        if k == "MTool_Meta_DO_NOT_REMOVE" || k.starts_with("MTool_Meta") {
            continue;
        }
        if map.contains_key(k) {
            map.insert(k.clone(), Value::String(v.clone()));
            updated += 1;
        }
    }
    updated
}

pub fn collect_untranslated_manual_trans_keys(map: &Map<String, Value>) -> Vec<String> {
    map.iter()
        .filter(|(k, v)| {
            if k.as_str() == "MTool_Meta_DO_NOT_REMOVE" || k.starts_with("MTool_Meta") {
                return false;
            }
            match v.as_str() {
                Some(s) => s.trim().is_empty() || s.trim() == k.trim(),
                None => false,
            }
        })
        .map(|(k, _)| k.clone())
        .collect()
}

pub async fn batch_translate_manual_trans(
    app: &AppHandle,
    paths: &AppPaths,
    db: &Database,
    llama_mgr: &LocalLlamaManager,
    onnx_engine: &OnnxMtEngine,
    cancel_flag: &Arc<AtomicBool>,
    game_id: &str,
) -> AppResult<usize> {
    let game = db
        .get_game_by_id(game_id)?
        .ok_or_else(|| AppError::NotFound(format!("游戏不存在: {}", game_id)))?;
    let game_root = Path::new(&game.root_dir);
    let status = inspect_translation_files(game_root);
    let Some(mt_meta) = status.manual_trans else {
        return Err(AppError::NotFound("当前游戏目录未检测到 ManualTransFile.json".into()));
    };

    let mt_path = Path::new(&mt_meta.path);
    let raw = fs::read_to_string(mt_path)?;
    let mut root_val: Value = serde_json::from_str(&raw)
        .map_err(|e| AppError::InvalidInput(format!("ManualTransFile.json 解析失败: {}", e)))?;
    let map = root_val
        .as_object_mut()
        .ok_or_else(|| AppError::InvalidInput("ManualTransFile.json 顶层不是对象".into()))?;

    let keys = collect_untranslated_manual_trans_keys(map);
    let total = keys.len();
    if total == 0 {
        let _ = app.emit(
            "translator://batch-progress",
            BatchTranslateProgress {
                game_id: game_id.to_string(),
                phase: "completed".into(),
                total: 0,
                completed: 0,
                message: "没有需要翻译的未完成条目".into(),
            },
        );
        return Ok(0);
    }

    // Always create a safety backup before modifying ManualTransFile.json.
    backup_translation_files(&paths.backups_dir, game_id, game_root, Some("pre-ai-batch"))?;

    cancel_flag.store(false, Ordering::SeqCst);
    let mut completed = 0usize;
    let batch_size = 10usize;

    for chunk in keys.chunks(batch_size) {
        if cancel_flag.load(Ordering::SeqCst) {
            let _ = app.emit(
                "translator://batch-progress",
                BatchTranslateProgress {
                    game_id: game_id.to_string(),
                    phase: "cancelled".into(),
                    total,
                    completed,
                    message: format!("已取消（已完成 {}/{} 条，进度已保存可断点续翻）", completed, total),
                },
            );
            return Ok(completed);
        }

        let mut updates = Vec::new();
        for key in chunk {
            if cancel_flag.load(Ordering::SeqCst) {
                break;
            }
            let req = TranslateRequest {
                game_id: game_id.to_string(),
                speaker_src: None,
                source_text: key.clone(),
                source_mode: "manual_trans".into(),
                request_notes: false,
                record_history: true,
            };
            match translate_turn(paths, db, llama_mgr, onnx_engine, &req).await {
                Ok(out) => {
                    if !out.translated_text.trim().is_empty() {
                        updates.push((key.clone(), out.translated_text));
                    }
                    completed += 1;
                }
                Err(e) => {
                    let _ = app.emit(
                        "translator://batch-progress",
                        BatchTranslateProgress {
                            game_id: game_id.to_string(),
                            phase: "failed".into(),
                            total,
                            completed,
                            message: format!("批量翻译中断（已完成 {}/{}）: {}", completed, total, e),
                        },
                    );
                    return Err(e);
                }
            }
        }

        if !updates.is_empty() {
            if let Some(m) = root_val.as_object_mut() {
                apply_manual_trans_updates(m, &updates);
            }
            let serialized = serde_json::to_string_pretty(&root_val)?;
            let tmp = mt_path.with_extension("json.tmp");
            fs::write(&tmp, serialized)?;
            fs::rename(&tmp, mt_path)?;
        }

        let _ = app.emit(
            "translator://batch-progress",
            BatchTranslateProgress {
                game_id: game_id.to_string(),
                phase: "running".into(),
                total,
                completed,
                message: format!("正在批量翻译：{}/{} 条（支持中途取消与断点续翻）", completed, total),
            },
        );
    }

    let _ = app.emit(
        "translator://batch-progress",
        BatchTranslateProgress {
            game_id: game_id.to_string(),
            phase: "completed".into(),
            total,
            completed,
            message: format!("批量翻译完成，共翻译 {} 条", completed),
        },
    );
    Ok(completed)
}

/// Send a cropped image directly to an OpenAI-compatible vision model for high-accuracy
/// recognition + translation + beginner kana/puzzle document explanation (`notes`).
pub async fn translate_image_crop(
    paths: &AppPaths,
    db: &Database,
    game_id: &str,
    png_bytes: &[u8],
    request_notes: bool,
) -> AppResult<TranslateOutput> {
    let started = Instant::now();
    let tcfg = db.get_translator_settings()?;
    if tcfg.backend != "openai" {
        return Err(AppError::InvalidInput(
            "图片直传识图仅支持“路线 C · OpenAI 兼容视觉大模型”。请先在设置页切换并填写支持视觉输入的模型，或取消勾选“直接交给视觉模型识图”改用本地 RapidOCR。".into(),
        ));
    }
    let base_url = tcfg.openai_base_url.trim();
    if base_url.is_empty() {
        return Err(AppError::InvalidInput("请先在设置中填写 OpenAI 兼容接口 Base URL".into()));
    }
    let app_settings = db.get_app_settings()?;
    let api_key = load_api_key(paths).map(|(k, _)| k);
    let client = build_translation_http_client(&app_settings, base_url, tcfg.openai_timeout_ms)?;

    let b64 = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png_bytes);
    let data_url = format!("data:image/png;base64,{}", b64);

    let glossary = db.list_glossary(game_id)?;
    let glossary_lines = glossary
        .iter()
        .take(25)
        .map(|g| format!("- {} => {}", g.source_term, g.target_term))
        .collect::<Vec<_>>()
        .join("\n");

    let notes_hint = if request_notes {
        "若图片中出现单独的假名（如 あ/い/う、ア/イ/ウ）、特殊符号或谜题提示，必须在 notes 中逐一列出罗马音读法、五十音行位及可能对应的字母/顺序密码线索；无特殊线索时填 null。"
    } else {
        "notes 可填 null。"
    };

    let sys = format!(
        "你是精通日系游戏视觉文字识别与本地化的专家。请先识别图片中的原文，再翻译为简体中文。{notes_hint}\n\
严格遵循已有译名表：\n{glossary_lines}\n\
仅返回合法 JSON：{{\"source_text\": \"识别出的原文\", \"speaker_dst\": null, \"translation\": \"简体中文译文\", \"notes\": \"文档解释或null\", \"new_terms\": []}}"
    );

    let endpoint = format!("{}/chat/completions", base_url.trim_end_matches('/'));
    let body = json!({
        "model": tcfg.openai_model.trim(),
        "temperature": 0.2,
        "messages": [
            { "role": "system", "content": sys },
            {
                "role": "user",
                "content": [
                    { "type": "text", "text": "请识别并翻译这张局部截图中的日文/英文内容，并按 JSON 格式返回。" },
                    { "type": "image_url", "image_url": { "url": data_url } }
                ]
            }
        ]
    });

    let mut req = client.post(&endpoint).json(&body);
    if let Some(key) = api_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        req = req.bearer_auth(key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| AppError::Other(redact_secret(&format!("视觉识别请求失败: {}", e), api_key.as_deref())))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| AppError::Other(redact_secret(&format!("读取视觉响应失败: {}", e), api_key.as_deref())))?;
    if !status.is_success() {
        let snippet: String = text.chars().take(240).collect();
        return Err(AppError::Other(redact_secret(
            &format!("视觉接口返回错误 HTTP {}: {}", status.as_u16(), snippet),
            api_key.as_deref(),
        )));
    }

    let val: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Other(format!("视觉接口返回非合法 JSON: {}", e)))?;
    let content = val
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Other("视觉接口返回缺少 content".into()))?;

    let parsed = parse_llm_translation_response(content);
    let source_text = strip_code_fences(content)
        .find('{')
        .and_then(|s| serde_json::from_str::<Value>(&strip_code_fences(content)[s..]).ok())
        .and_then(|v| v.get("source_text").and_then(Value::as_str).map(ToOwned::to_owned))
        .unwrap_or_else(|| "（视觉直读局部截图）".into());
    let final_notes = parsed.notes.or_else(|| analyze_kana_puzzle_notes(&source_text));

    Ok(TranslateOutput {
        speaker_src: None,
        speaker_dst: parsed.speaker_dst,
        source_text,
        translated_text: parsed.translation,
        notes: final_notes,
        new_terms_added: 0,
        backend_used: "openai_vision".into(),
        latency_ms: started.elapsed().as_millis() as u64,
        history_id: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clean_fenced_and_malformed_llm_responses() {
        let clean = r#"{"speaker_dst":"艾莉丝","translation":"早上好！","notes":null,"new_terms":[{"source":"魔法学院","target":"魔法学院","category":"place"}]}"#;
        let p1 = parse_llm_translation_response(clean);
        assert!(!p1.parse_fallback);
        assert_eq!(p1.speaker_dst.as_deref(), Some("艾莉丝"));
        assert_eq!(p1.translation, "早上好！");
        assert_eq!(p1.new_terms.len(), 1);

        let fenced = "```json\n{\"speaker_dst\": null, \"translation\": \"这里有线索\", \"notes\": \"あ→a\", \"new_terms\": []}\n```";
        let p2 = parse_llm_translation_response(fenced);
        assert!(!p2.parse_fallback);
        assert_eq!(p2.notes.as_deref(), Some("あ→a"));

        let broken = "抱歉，我直接给你翻译：你好世界。";
        let p3 = parse_llm_translation_response(broken);
        assert!(p3.parse_fallback);
        assert_eq!(p3.translation, broken);
        assert!(p3.new_terms.is_empty());
    }

    #[test]
    fn builds_prompt_with_locked_glossary_priority_and_notes_mode() {
        let locked = GlossaryEntry {
            id: 1,
            game_id: "g".into(),
            source_term: "アリス".into(),
            target_term: "艾莉丝".into(),
            category: "person".into(),
            status: "locked".into(),
            notes: "".into(),
            hit_count: 1,
            created_at: 0,
            updated_at: 0,
        };
        let auto = GlossaryEntry {
            id: 2,
            game_id: "g".into(),
            source_term: "魔法".into(),
            target_term: "魔术".into(),
            category: "skill".into(),
            status: "auto".into(),
            notes: "".into(),
            hit_count: 10,
            created_at: 0,
            updated_at: 0,
        };
        let all = vec![auto, locked];
        let matched = collect_matched_glossary(&all, Some("アリス"), "アリスは魔法を使った。");
        assert_eq!(matched[0].source_term, "アリス");

        let hist = vec![TranslationHistoryEntry {
            id: 1,
            game_id: "g".into(),
            speaker_src: Some("アリス".into()),
            speaker_dst: Some("艾莉丝".into()),
            source_text: "行くよ".into(),
            translated_text: "走吧".into(),
            source_mode: "clipboard".into(),
            chapter_epoch: 2,
            notes: "".into(),
            created_at: 0,
        }];
        let (sys, usr) = build_translation_prompts(&matched, &hist, Some("アリス"), "あ、い、う", true);
        assert!(sys.contains("アリス => 艾莉丝（person / 已锁定）"));
        assert!(sys.contains("五十音行位"));
        assert!(usr.contains("[艾莉丝] 行くよ -> 走吧"));
    }

    #[test]
    fn preserves_mtool_meta_and_original_keys_during_batch_update() {
        let mut val: Value = serde_json::from_str(
            r#"{
                "MTool_Meta_DO_NOT_REMOVE": {"ver": 2, "note": "keep"},
                "おはよう": "早上好",
                "こんにちは": "こんにちは",
                "さようなら": ""
            }"#,
        )
        .unwrap();
        let map = val.as_object_mut().unwrap();
        let pending = collect_untranslated_manual_trans_keys(map);
        assert_eq!(pending.len(), 2);
        assert!(!pending.iter().any(|k| k.contains("MTool_Meta")));
        assert!(!pending.iter().any(|k| k == "おはよう"));

        let updates = vec![
            ("MTool_Meta_DO_NOT_REMOVE".into(), "CORRUPTED".into()),
            ("こんにちは".into(), "你好".into()),
            ("さようなら".into(), "再见".into()),
        ];
        let count = apply_manual_trans_updates(map, &updates);
        assert_eq!(count, 2);
        assert_eq!(map["MTool_Meta_DO_NOT_REMOVE"]["ver"], 2);
        assert_eq!(map["おはよう"], "早上好");
        assert_eq!(map["こんにちは"], "你好");
        assert_eq!(map["さようなら"], "再见");
    }
}
