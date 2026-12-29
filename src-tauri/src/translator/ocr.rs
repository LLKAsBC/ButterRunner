use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use image::imageops::FilterType;
use image::{Rgba, RgbaImage};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

use crate::db::Database;
use crate::error::{AppError, AppResult};

/// Extract merged axis-aligned text bounding boxes from a PP-OCR DB probability map.
pub fn extract_text_boxes_from_prob_map(
    prob: &[f32],
    w: usize,
    h: usize,
    threshold: f32,
) -> Vec<(usize, usize, usize, usize)> {
    if w == 0 || h == 0 || prob.len() < w * h {
        return Vec::new();
    }
    let mut visited = vec![false; w * h];
    let mut boxes = Vec::new();
    let mut queue = VecDeque::new();

    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if visited[idx] || prob[idx] < threshold {
                continue;
            }
            visited[idx] = true;
            queue.push_back((x, y));
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (x, y, x, y);
            let mut area = 0usize;

            while let Some((cx, cy)) = queue.pop_front() {
                area += 1;
                if cx < min_x { min_x = cx; }
                if cy < min_y { min_y = cy; }
                if cx > max_x { max_x = cx; }
                if cy > max_y { max_y = cy; }

                for (nx, ny) in [
                    (cx.wrapping_sub(1), cy),
                    (cx + 1, cy),
                    (cx, cy.wrapping_sub(1)),
                    (cx, cy + 1),
                ] {
                    if nx < w && ny < h {
                        let nidx = ny * w + nx;
                        if !visited[nidx] && prob[nidx] >= threshold {
                            visited[nidx] = true;
                            queue.push_back((nx, ny));
                        }
                    }
                }
            }

            let bw = max_x - min_x + 1;
            let bh = max_y - min_y + 1;
            if area >= 6 && bw >= 6 && bh >= 4 {
                boxes.push((min_x, min_y, max_x + 1, max_y + 1));
            }
        }
    }

    // Sort top-to-bottom (grouping close lines within 10px), then left-to-right.
    boxes.sort_by(|a, b| {
        let ya = a.1 / 12;
        let yb = b.1 / 12;
        ya.cmp(&yb).then_with(|| a.0.cmp(&b.0))
    });
    boxes
}

/// Standard PP-OCR CTC greedy decoding:
/// - index 0 is CTC blank
/// - indices 1..=dict.len() map to dict[idx - 1]
/// - index dict.len() + 1 (if present) maps to ASCII space
pub fn ctc_greedy_decode(
    logits: &[f32],
    time_steps: usize,
    num_classes: usize,
    dict: &[String],
) -> String {
    if time_steps == 0 || num_classes == 0 || logits.len() < time_steps * num_classes {
        return String::new();
    }
    let mut out = String::new();
    let mut prev_idx = 0usize;

    for t in 0..time_steps {
        let row = &logits[t * num_classes..(t + 1) * num_classes];
        let mut best_idx = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (idx, &v) in row.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best_idx = idx;
            }
        }
        if best_idx != 0 && best_idx != prev_idx {
            if let Some(ch) = dict.get(best_idx - 1) {
                out.push_str(ch);
            } else if best_idx == dict.len() + 1 {
                out.push(' ');
            }
        }
        prev_idx = best_idx;
    }
    out.trim().to_string()
}

pub fn cleanup_ocr_text(raw: &str) -> String {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("")
        .replace("  ", " ")
        .trim()
        .to_string()
}

struct LoadedOnnxOcr {
    dylib_path: PathBuf,
    model_dir: PathBuf,
    det: Session,
    rec: Session,
    dict: Vec<String>,
}

#[derive(Clone, Default)]
pub struct OnnxOcrEngine {
    inner: Arc<Mutex<Option<LoadedOnnxOcr>>>,
}

impl OnnxOcrEngine {
    pub fn resolve_model_dir(db: &Database) -> AppResult<PathBuf> {
        let runtimes = db.list_runtimes()?;
        let found = runtimes
            .iter()
            .filter(|r| r.kind == "ocr_model")
            .max_by_key(|r| (r.is_default, r.installed_at));
        let Some(rt) = found else {
            return Err(AppError::InvalidInput(
                "尚未下载本地 OCR 模型包（RapidOCR 日语）。请前往“运行时管家”下载（同时需先安装 ONNX Runtime 动态库）。".into(),
            ));
        };
        let dir = PathBuf::from(&rt.install_path);
        for req in ["det.onnx", "rec.onnx", "dict.txt"] {
            if !dir.join(req).is_file() {
                return Err(AppError::NotFound(format!(
                    "OCR 模型包缺少文件: {}",
                    dir.join(req).display()
                )));
            }
        }
        Ok(dir)
    }

    fn ensure_loaded<'a>(
        guard: &'a mut Option<LoadedOnnxOcr>,
        dylib_path: &Path,
        model_dir: &Path,
    ) -> AppResult<&'a mut LoadedOnnxOcr> {
        let needs_reload = match guard {
            Some(l) => l.dylib_path != dylib_path || l.model_dir != model_dir,
            None => true,
        };
        if needs_reload {
            let env = ort::init_from(dylib_path)
                .map_err(|e| AppError::Other(format!("加载 ONNX Runtime 失败: {}", e)))?
                .with_name("butter-runner-ocr")
                .build()
                .map_err(|e| AppError::Other(format!("初始化 OCR 环境失败: {}", e)))?;

            let det = Session::builder(&env)
                .map_err(|e| AppError::Other(format!("创建 OCR Det 失败: {}", e)))?
                .with_optimization_level(GraphOptimizationLevel::Level2)
                .map_err(|e| AppError::Other(format!("设置 OCR 优化级别失败: {}", e)))?
                .with_intra_threads(4)
                .map_err(|e| AppError::Other(format!("设置 OCR 线程数失败: {}", e)))?
                .commit_from_file(model_dir.join("det.onnx"))
                .map_err(|e| AppError::Other(format!("加载 OCR det.onnx 失败: {}", e)))?;

            let rec = Session::builder(&env)
                .map_err(|e| AppError::Other(format!("创建 OCR Rec 失败: {}", e)))?
                .with_optimization_level(GraphOptimizationLevel::Level2)
                .map_err(|e| AppError::Other(format!("设置 OCR 优化级别失败: {}", e)))?
                .with_intra_threads(4)
                .map_err(|e| AppError::Other(format!("设置 OCR 线程数失败: {}", e)))?
                .commit_from_file(model_dir.join("rec.onnx"))
                .map_err(|e| AppError::Other(format!("加载 OCR rec.onnx 失败: {}", e)))?;

            let dict_raw = fs::read_to_string(model_dir.join("dict.txt"))?;
            let dict: Vec<String> = dict_raw.lines().map(|l| l.trim_end_matches('\r').to_string()).collect();

            *guard = Some(LoadedOnnxOcr {
                dylib_path: dylib_path.to_path_buf(),
                model_dir: model_dir.to_path_buf(),
                det,
                rec,
                dict,
            });
        }
        Ok(guard.as_mut().expect("loaded ocr engine"))
    }

    pub fn recognize_rgba_blocking(
        &self,
        dylib_path: &Path,
        model_dir: &Path,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> AppResult<String> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::Other("OCR 引擎锁损坏".into()))?;
        let loaded = Self::ensure_loaded(&mut guard, dylib_path, model_dir)?;

        let img = RgbaImage::from_raw(width, height, rgba.to_vec())
            .ok_or_else(|| AppError::InvalidInput("OCR 输入图像尺寸与缓冲不匹配".into()))?;

        // Prepare detection input (multiple of 32, capped to 960px on long side)
        let det_max = 960.0f32;
        let scale = (det_max / width.max(height).max(1) as f32).min(1.0);
        let target_w = (((width as f32 * scale) / 32.0).round() as u32 * 32).max(32);
        let target_h = (((height as f32 * scale) / 32.0).round() as u32 * 32).max(32);
        let resized_det = image::imageops::resize(&img, target_w, target_h, FilterType::Triangle);

        let mut det_input = vec![0f32; (3 * target_h * target_w) as usize];
        let plane = (target_h * target_w) as usize;
        let mean = [0.485f32, 0.456f32, 0.406f32];
        let std = [0.229f32, 0.224f32, 0.225f32];
        for y in 0..target_h as usize {
            for x in 0..target_w as usize {
                let p = resized_det.get_pixel(x as u32, y as u32);
                let idx = y * target_w as usize + x;
                det_input[idx] = (p[0] as f32 / 255.0 - mean[0]) / std[0];
                det_input[plane + idx] = (p[1] as f32 / 255.0 - mean[1]) / std[1];
                det_input[2 * plane + idx] = (p[2] as f32 / 255.0 - mean[2]) / std[2];
            }
        }

        let det_tensor = Tensor::from_array(([1usize, 3, target_h as usize, target_w as usize], det_input))
            .map_err(|e| AppError::Other(format!("构建 OCR det 张量失败: {}", e)))?;
        let det_out = loaded
            .det
            .run(ort::inputs![det_tensor])
            .map_err(|e| AppError::Other(format!("OCR 文本检测失败: {}", e)))?;
        let (_, prob_slice) = det_out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| AppError::Other(format!("读取 OCR 检测结果失败: {}", e)))?;

        let raw_boxes = extract_text_boxes_from_prob_map(
            prob_slice,
            target_w as usize,
            target_h as usize,
            0.3,
        );
        drop(det_out);

        let sx = width as f32 / target_w as f32;
        let sy = height as f32 / target_h as f32;
        let mut crops: Vec<RgbaImage> = Vec::new();
        for (bx0, by0, bx1, by1) in raw_boxes {
            let pad = 6i32;
            let x0 = ((bx0 as f32 * sx) as i32 - pad).clamp(0, width as i32 - 1) as u32;
            let y0 = ((by0 as f32 * sy) as i32 - pad).clamp(0, height as i32 - 1) as u32;
            let x1 = ((bx1 as f32 * sx) as i32 + pad).clamp(x0 as i32 + 1, width as i32) as u32;
            let y1 = ((by1 as f32 * sy) as i32 + pad).clamp(y0 as i32 + 1, height as i32) as u32;
            crops.push(image::imageops::crop_imm(&img, x0, y0, x1 - x0, y1 - y0).to_image());
        }

        // Fallback: short speaker boxes or single-kana tiles may not trigger det threshold; run rec on full crop.
        if crops.is_empty() {
            crops.push(img);
        }

        let mut lines = Vec::new();
        for crop in crops {
            let cw = crop.width().max(1);
            let ch = crop.height().max(1);
            let rec_h = 48u32;
            let rec_w = ((cw as f32 * (rec_h as f32 / ch as f32)).ceil() as u32).clamp(16, 1280);
            let resized_rec = image::imageops::resize(&crop, rec_w, rec_h, FilterType::Triangle);

            let mut rec_input = vec![0f32; (3 * rec_h * rec_w) as usize];
            let rplane = (rec_h * rec_w) as usize;
            for y in 0..rec_h as usize {
                for x in 0..rec_w as usize {
                    let Rgba([r, g, b, _]) = *resized_rec.get_pixel(x as u32, y as u32);
                    let idx = y * rec_w as usize + x;
                    rec_input[idx] = (r as f32 / 255.0 - 0.5) / 0.5;
                    rec_input[rplane + idx] = (g as f32 / 255.0 - 0.5) / 0.5;
                    rec_input[2 * rplane + idx] = (b as f32 / 255.0 - 0.5) / 0.5;
                }
            }

            let rec_tensor = Tensor::from_array(([1usize, 3, rec_h as usize, rec_w as usize], rec_input))
                .map_err(|e| AppError::Other(format!("构建 OCR rec 张量失败: {}", e)))?;
            let rec_out = loaded
                .rec
                .run(ort::inputs![rec_tensor])
                .map_err(|e| AppError::Other(format!("OCR 文字识别失败: {}", e)))?;
            let (shape, logits) = rec_out[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| AppError::Other(format!("读取 OCR 识别结果失败: {}", e)))?;
            if shape.len() == 3 {
                let time_steps = shape[1] as usize;
                let num_classes = shape[2] as usize;
                let text = ctc_greedy_decode(logits, time_steps, num_classes, &loaded.dict);
                if !text.is_empty() {
                    lines.push(text);
                }
            }
        }

        Ok(cleanup_ocr_text(&lines.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_and_sorts_text_boxes_from_prob_map() {
        let (w, h) = (64usize, 40usize);
        let mut prob = vec![0.0f32; w * h];
        // Box 1 (top-right): x=30..46, y=4..10
        for y in 4..10 {
            for x in 30..46 {
                prob[y * w + x] = 0.9;
            }
        }
        // Box 2 (top-left): x=4..20, y=5..11
        for y in 5..11 {
            for x in 4..20 {
                prob[y * w + x] = 0.85;
            }
        }
        // Box 3 (bottom): x=8..28, y=24..32
        for y in 24..32 {
            for x in 8..28 {
                prob[y * w + x] = 0.95;
            }
        }
        // Noise speck (should be filtered out)
        prob[38 * w + 60] = 1.0;

        let boxes = extract_text_boxes_from_prob_map(&prob, w, h, 0.3);
        assert_eq!(boxes.len(), 3);
        assert_eq!(boxes[0].0, 4);
        assert_eq!(boxes[1].0, 30);
        assert_eq!(boxes[2].1, 24);
    }

    #[test]
    fn ctc_greedy_decode_collapses_repeats_and_skips_blanks() {
        let dict = vec!["あ".to_string(), "い".to_string(), "う".to_string()];
        // classes: 0=blank, 1='あ', 2='い', 3='う', 4=' '
        let num_classes = 5usize;
        let seq = [0, 1, 1, 0, 2, 4, 3, 3, 0];
        let mut logits = vec![-10.0f32; seq.len() * num_classes];
        for (t, &c) in seq.iter().enumerate() {
            logits[t * num_classes + c] = 5.0;
        }
        assert_eq!(ctc_greedy_decode(&logits, seq.len(), num_classes, &dict), "あい う");
    }
}
