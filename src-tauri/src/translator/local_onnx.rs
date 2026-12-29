use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;
use tokenizers::Tokenizer;

use crate::db::{Database, GlossaryEntry};
use crate::error::{AppError, AppResult};

/// Glossary placeholder protection for traditional neural machine translation (route B).
/// Keeps locked character/place names intact during non-LLM translation.
pub fn apply_glossary_placeholders(
    text: &str,
    entries: &[GlossaryEntry],
) -> (String, Vec<(String, String)>) {
    let mut sorted: Vec<&GlossaryEntry> = entries
        .iter()
        .filter(|e| !e.source_term.trim().is_empty() && !e.target_term.trim().is_empty())
        .collect();
    // Replace longer terms first to avoid partial shadowing.
    sorted.sort_by(|a, b| {
        b.source_term
            .chars()
            .count()
            .cmp(&a.source_term.chars().count())
    });

    let mut masked = text.to_string();
    let mut replacements = Vec::new();
    for entry in sorted {
        if masked.contains(&entry.source_term) {
            let token = format!("__BRTERM{}__", replacements.len());
            masked = masked.replace(&entry.source_term, &token);
            replacements.push((token, entry.target_term.clone()));
        }
    }
    (masked, replacements)
}

pub fn restore_glossary_placeholders(translated: &str, map: &[(String, String)]) -> String {
    let mut out = translated.to_string();
    for (token, target) in map {
        out = out.replace(token, target);
        // Handle tokenizer occasionally inserting spaces around underscores or lowercasing.
        let lower = token.to_ascii_lowercase();
        if out.contains(&lower) {
            out = out.replace(&lower, target);
        }
    }
    out
}

/// Lookup NLLB-200 Flores-200 language token IDs from tokenizer vocab.
fn resolve_nllb_lang_id(tokenizer: &Tokenizer, lang_code: &str) -> AppResult<i64> {
    if let Some(id) = tokenizer.token_to_id(lang_code) {
        return Ok(id as i64);
    }
    Err(AppError::InvalidInput(format!(
        "NLLB 分词器中未找到语言标记: {}",
        lang_code
    )))
}

struct LoadedOnnxMt {
    model_dir: PathBuf,
    dylib_path: PathBuf,
    encoder: Session,
    decoder: Session,
    tokenizer: Tokenizer,
}

#[derive(Clone, Default)]
pub struct OnnxMtEngine {
    inner: Arc<Mutex<Option<LoadedOnnxMt>>>,
}

impl OnnxMtEngine {
    pub fn resolve_dylib(db: &Database) -> AppResult<PathBuf> {
        let runtimes = db.list_runtimes()?;
        let found = runtimes
            .iter()
            .filter(|r| r.kind == "onnxruntime")
            .max_by_key(|r| (r.is_default, r.installed_at));
        let Some(rt) = found else {
            return Err(AppError::InvalidInput(
                "尚未安装 ONNX Runtime 动态库。请前往“运行时管家”下载纯 CPU 版 ONNX Runtime（路线 B 离线机翻与后续本地 OCR 共用）。".into(),
            ));
        };
        let p = PathBuf::from(&rt.install_path);
        if !p.is_file() {
            return Err(AppError::NotFound(format!(
                "ONNX Runtime 动态库不存在: {}",
                p.display()
            )));
        }
        Ok(p)
    }

    pub fn resolve_model_dir(db: &Database) -> AppResult<PathBuf> {
        let runtimes = db.list_runtimes()?;
        let found = runtimes
            .iter()
            .filter(|r| r.kind == "mt_model")
            .max_by_key(|r| (r.is_default, r.installed_at));
        let Some(rt) = found else {
            return Err(AppError::InvalidInput(
                "尚未下载离线 ONNX 翻译模型包（NLLB-200）。请前往“运行时管家”下载后重试。".into(),
            ));
        };
        let dir = PathBuf::from(&rt.install_path);
        let required = [
            "encoder_model_quantized.onnx",
            "decoder_model_quantized.onnx",
            "tokenizer.json",
        ];
        for file in required {
            if !dir.join(file).is_file() {
                return Err(AppError::NotFound(format!(
                    "离线翻译模型包缺少文件: {}",
                    dir.join(file).display()
                )));
            }
        }
        Ok(dir)
    }

    fn ensure_loaded<'a>(
        guard: &'a mut Option<LoadedOnnxMt>,
        dylib_path: &Path,
        model_dir: &Path,
    ) -> AppResult<&'a mut LoadedOnnxMt> {
        let needs_reload = match guard {
            Some(loaded) => loaded.model_dir != model_dir || loaded.dylib_path != dylib_path,
            None => true,
        };
        if needs_reload {
            let env = ort::init_from(dylib_path)
                .map_err(|e| AppError::Other(format!("加载 ONNX Runtime 失败: {}", e)))?
                .with_name("butter-runner-mt")
                .build()
                .map_err(|e| AppError::Other(format!("初始化 ONNX Runtime 环境失败: {}", e)))?;

            let encoder = Session::builder(&env)
                .map_err(|e| AppError::Other(format!("创建 ONNX Encoder 失败: {}", e)))?
                .with_optimization_level(GraphOptimizationLevel::Level2)
                .map_err(|e| AppError::Other(format!("设置 ONNX 优化级别失败: {}", e)))?
                .with_intra_threads(4)
                .map_err(|e| AppError::Other(format!("设置 ONNX 线程数失败: {}", e)))?
                .commit_from_file(model_dir.join("encoder_model_quantized.onnx"))
                .map_err(|e| AppError::Other(format!("加载 Encoder 模型失败: {}", e)))?;

            let decoder = Session::builder(&env)
                .map_err(|e| AppError::Other(format!("创建 ONNX Decoder 失败: {}", e)))?
                .with_optimization_level(GraphOptimizationLevel::Level2)
                .map_err(|e| AppError::Other(format!("设置 ONNX 优化级别失败: {}", e)))?
                .with_intra_threads(4)
                .map_err(|e| AppError::Other(format!("设置 ONNX 线程数失败: {}", e)))?
                .commit_from_file(model_dir.join("decoder_model_quantized.onnx"))
                .map_err(|e| AppError::Other(format!("加载 Decoder 模型失败: {}", e)))?;

            let tokenizer = Tokenizer::from_file(model_dir.join("tokenizer.json"))
                .map_err(|e| AppError::Other(format!("加载 NLLB 分词器失败: {}", e)))?;

            *guard = Some(LoadedOnnxMt {
                model_dir: model_dir.to_path_buf(),
                dylib_path: dylib_path.to_path_buf(),
                encoder,
                decoder,
                tokenizer,
            });
        }
        Ok(guard.as_mut().expect("loaded onnx mt engine"))
    }

    pub fn translate_blocking(
        &self,
        dylib_path: &Path,
        model_dir: &Path,
        text: &str,
        src_lang: &str,
        tgt_lang: &str,
    ) -> AppResult<String> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Other("ONNX 推理引擎锁损坏".into()))?;
        let loaded = Self::ensure_loaded(&mut guard, dylib_path, model_dir)?;

        let src_lang_id = resolve_nllb_lang_id(&loaded.tokenizer, src_lang)?;
        let tgt_lang_id = resolve_nllb_lang_id(&loaded.tokenizer, tgt_lang)?;
        let eos_id: i64 = 2;

        let encoding = loaded
            .tokenizer
            .encode(text, false)
            .map_err(|e| AppError::Other(format!("分词失败: {}", e)))?;
        let mut input_ids: Vec<i64> = Vec::with_capacity(encoding.get_ids().len() + 2);
        input_ids.push(src_lang_id);
        for &id in encoding.get_ids() {
            let id64 = id as i64;
            if id64 != src_lang_id && id64 != eos_id {
                input_ids.push(id64);
            }
        }
        input_ids.push(eos_id);
        let seq_len = input_ids.len();
        let attention_mask: Vec<i64> = vec![1i64; seq_len];

        let enc_ids_tensor = Tensor::from_array(([1usize, seq_len], input_ids))
            .map_err(|e| AppError::Other(format!("构建 input_ids 张量失败: {}", e)))?;
        let enc_mask_tensor = Tensor::from_array(([1usize, seq_len], attention_mask.clone()))
            .map_err(|e| AppError::Other(format!("构建 attention_mask 张量失败: {}", e)))?;

        let enc_outputs = loaded
            .encoder
            .run(ort::inputs![
                "input_ids" => enc_ids_tensor,
                "attention_mask" => enc_mask_tensor
            ])
            .map_err(|e| AppError::Other(format!("Encoder 推理失败: {}", e)))?;

        let (hidden_shape, hidden_slice) = enc_outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| AppError::Other(format!("读取 Encoder 输出失败: {}", e)))?;
        let hidden_dims: Vec<usize> = hidden_shape.iter().map(|&d| d as usize).collect();
        let hidden_vec: Vec<f32> = hidden_slice.to_vec();
        drop(enc_outputs);

        let mut decoder_ids: Vec<i64> = vec![eos_id, tgt_lang_id];
        let mut generated: Vec<u32> = Vec::new();
        let max_steps = 160usize;

        for _ in 0..max_steps {
            let dec_len = decoder_ids.len();
            let dec_ids_tensor = Tensor::from_array(([1usize, dec_len], decoder_ids.clone()))
                .map_err(|e| AppError::Other(format!("构建 decoder_input_ids 失败: {}", e)))?;
            let enc_hidden_tensor =
                Tensor::from_array((hidden_dims.clone(), hidden_vec.clone()))
                    .map_err(|e| AppError::Other(format!("构建 encoder_hidden_states 失败: {}", e)))?;
            let dec_mask_tensor =
                Tensor::from_array(([1usize, seq_len], attention_mask.clone()))
                    .map_err(|e| AppError::Other(format!("构建 encoder_attention_mask 失败: {}", e)))?;

            let dec_outputs = loaded
                .decoder
                .run(ort::inputs![
                    "input_ids" => dec_ids_tensor,
                    "encoder_attention_mask" => dec_mask_tensor,
                    "encoder_hidden_states" => enc_hidden_tensor
                ])
                .map_err(|e| AppError::Other(format!("Decoder 推理失败: {}", e)))?;

            let (logits_shape, logits_slice) = dec_outputs["logits"]
                .try_extract_tensor::<f32>()
                .map_err(|e| AppError::Other(format!("读取 Decoder logits 失败: {}", e)))?;
            let vocab_size = *logits_shape.last().unwrap_or(&0) as usize;
            if vocab_size == 0 || logits_slice.len() < vocab_size {
                return Err(AppError::Other("Decoder 输出维度异常".into()));
            }
            let last_offset = (dec_len - 1) * vocab_size;
            let last_logits = &logits_slice[last_offset..last_offset + vocab_size];

            let mut best_id = 0usize;
            let mut best_val = f32::NEG_INFINITY;
            for (idx, &val) in last_logits.iter().enumerate() {
                if val > best_val {
                    best_val = val;
                    best_id = idx;
                }
            }
            let next_id = best_id as i64;
            if next_id == eos_id {
                break;
            }
            decoder_ids.push(next_id);
            generated.push(best_id as u32);

            // Guard against degenerate repetition loops on greedy decoding.
            if generated.len() >= 6 {
                let n = generated.len();
                if generated[n - 3..n] == generated[n - 6..n - 3] {
                    generated.truncate(n - 3);
                    break;
                }
            }
        }

        let decoded = loaded
            .tokenizer
            .decode(&generated, true)
            .map_err(|e| AppError::Other(format!("解码译文失败: {}", e)))?;
        Ok(decoded.trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(src: &str, dst: &str) -> GlossaryEntry {
        GlossaryEntry {
            id: 1,
            game_id: "g".into(),
            source_term: src.into(),
            target_term: dst.into(),
            category: "person".into(),
            status: "locked".into(),
            notes: "".into(),
            hit_count: 0,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn glossary_placeholders_prefer_longer_terms_and_restore_cleanly() {
        let entries = vec![
            entry("アリス", "艾莉丝"),
            entry("アリス先生", "艾莉丝老师"),
            entry("魔法学院", "魔法学院"),
        ];
        let (masked, map) = apply_glossary_placeholders("アリス先生は魔法学院でアリスを呼んだ。", &entries);
        assert!(!masked.contains("アリス"));
        assert!(!masked.contains("魔法学院"));
        assert_eq!(map.len(), 3);

        let fake_mt = masked.replace("は", "在").replace("で", "的");
        let restored = restore_glossary_placeholders(&fake_mt, &map);
        assert!(restored.contains("艾莉丝老师"));
        assert!(restored.contains("魔法学院"));
        assert!(restored.contains("艾莉丝"));
        assert!(!restored.contains("__BRTERM"));
    }
}
