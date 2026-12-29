use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::Mutex;

use crate::db::Database;
use crate::paths::AppPaths;
use crate::translator::brain::{translate_turn, TranslateRequest};
use crate::translator::local_llama::LocalLlamaManager;
use crate::translator::local_onnx::OnnxMtEngine;

#[derive(Debug, Clone, Serialize)]
pub struct ClipboardWatchStatus {
    pub active: bool,
    pub game_id: Option<String>,
}

#[derive(Clone, Default)]
pub struct ClipboardWatcher {
    active: Arc<AtomicBool>,
    game_id: Arc<Mutex<Option<String>>>,
}

impl ClipboardWatcher {
    pub async fn status(&self) -> ClipboardWatchStatus {
        let game_id = self.game_id.lock().await.clone();
        ClipboardWatchStatus {
            active: self.active.load(Ordering::SeqCst),
            game_id,
        }
    }

    pub async fn stop(&self) {
        self.active.store(false, Ordering::SeqCst);
        let mut g = self.game_id.lock().await;
        *g = None;
    }

    pub async fn start(
        &self,
        app: AppHandle,
        paths: AppPaths,
        db: Database,
        llama_mgr: LocalLlamaManager,
        onnx_engine: OnnxMtEngine,
        game_id: String,
    ) {
        // Stop any existing loop before starting a fresh watcher for the target game.
        self.stop().await;
        tokio::time::sleep(Duration::from_millis(50)).await;

        self.active.store(true, Ordering::SeqCst);
        {
            let mut g = self.game_id.lock().await;
            *g = Some(game_id.clone());
        }

        let active = self.active.clone();
        let watcher_game = self.game_id.clone();

        tokio::spawn(async move {
            let mut last_seen = tokio::task::spawn_blocking(|| {
                arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_text().ok())
            })
            .await
            .ok()
            .flatten()
            .unwrap_or_default();

            while active.load(Ordering::SeqCst) {
                let current_gid = {
                    let g = watcher_game.lock().await;
                    g.clone()
                };
                if current_gid.as_deref() != Some(game_id.as_str()) {
                    break;
                }

                let text_opt = tokio::task::spawn_blocking(|| {
                    arboard::Clipboard::new().ok().and_then(|mut cb| cb.get_text().ok())
                })
                .await
                .ok()
                .flatten();

                if let Some(raw) = text_opt {
                    let trimmed = raw.trim().to_string();
                    if !trimmed.is_empty()
                        && trimmed != last_seen
                        && trimmed.chars().count() <= 1000
                        && !is_near_duplicate(&last_seen, &trimmed)
                    {
                        last_seen = trimmed.clone();
                        let req = TranslateRequest {
                            game_id: game_id.clone(),
                            speaker_src: None,
                            source_text: trimmed,
                            source_mode: "clipboard".into(),
                            request_notes: false,
                            record_history: true,
                        };
                        match translate_turn(&paths, &db, &llama_mgr, &onnx_engine, &req).await {
                            Ok(out) => {
                                let _ = app.emit("translator://subtitle", out);
                            }
                            Err(e) => {
                                let _ = app.emit(
                                    "translator://error",
                                    serde_json::json!({
                                        "game_id": game_id,
                                        "message": e.to_string(),
                                    }),
                                );
                            }
                        }
                    }
                }

                tokio::time::sleep(Duration::from_millis(350)).await;
            }
        });
    }
}

pub fn normalize_for_dedup(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation() && !matches!(c, '、' | '。' | '「' | '」' | '『' | '』' | '！' | '？' | '…' | '・'))
        .collect()
}

pub fn is_near_duplicate(a: &str, b: &str) -> bool {
    let na = normalize_for_dedup(a);
    let nb = normalize_for_dedup(b);
    if na.is_empty() || nb.is_empty() {
        return false;
    }
    if na == nb {
        return true;
    }
    let ac: Vec<char> = na.chars().collect();
    let bc: Vec<char> = nb.chars().collect();
    let max_len = ac.len().max(bc.len());
    let min_len = ac.len().min(bc.len());
    if (min_len as f32 / max_len as f32) < 0.85 {
        return false;
    }
    let common_prefix = ac.iter().zip(bc.iter()).take_while(|(x, y)| x == y).count();
    (common_prefix as f32 / max_len as f32) >= 0.92
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_identical_and_punctuation_only_variants() {
        assert!(is_near_duplicate("おはよう！", "おはよう"));
        assert!(is_near_duplicate("「今日はいい天気だね」", "今日はいい天気だね。"));
        assert!(!is_near_duplicate("おはようございます", "おやすみなさい"));
    }
}
