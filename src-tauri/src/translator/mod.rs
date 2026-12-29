pub mod brain;
pub mod clipboard;
pub mod kana_notes;
pub mod local_llama;
pub mod local_onnx;
pub mod overlay;
pub mod secrets;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

#[derive(Clone, Default)]
pub struct TranslatorState {
    pub llama_mgr: local_llama::LocalLlamaManager,
    pub onnx_engine: local_onnx::OnnxMtEngine,
    pub clipboard: clipboard::ClipboardWatcher,
    pub batch_cancel: Arc<AtomicBool>,
    pub batch_running: Arc<AtomicBool>,
}
