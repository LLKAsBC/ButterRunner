use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct NormalizedRoi {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormalizedRoi {
    /// Safely clamp coordinates into [0.0, 1.0] with a small non-zero extent.
    pub fn clamp(self) -> Self {
        let x = self.x.clamp(0.0, 0.99);
        let y = self.y.clamp(0.0, 0.99);
        let max_w = (1.0 - x).max(0.01);
        let max_h = (1.0 - y).max(0.01);
        let w = self.w.clamp(0.01, max_w);
        let h = self.h.clamp(0.01, max_h);
        Self { x, y, w, h }
    }

    /// Convert normalized ROI into `(left, top, width, height)` pixels with safe bounds.
    pub fn to_pixel_rect(self, img_w: u32, img_h: u32) -> (u32, u32, u32, u32) {
        if img_w == 0 || img_h == 0 {
            return (0, 0, 0, 0);
        }
        let c = self.clamp();
        let left = ((c.x * img_w as f32).round() as u32).min(img_w.saturating_sub(1));
        let top = ((c.y * img_h as f32).round() as u32).min(img_h.saturating_sub(1));
        let max_w = img_w - left;
        let max_h = img_h - top;
        let min_w = 4.min(max_w);
        let min_h = 4.min(max_h);
        let width = ((c.w * img_w as f32).round() as u32).clamp(min_w, max_w);
        let height = ((c.h * img_h as f32).round() as u32).clamp(min_h, max_h);
        (left, top, width, height)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameTranslatorConfig {
    pub dialogue_roi: Option<NormalizedRoi>,
    pub speaker_roi: Option<NormalizedRoi>,
    pub prefer_vision_for_quick_area: bool,
}

impl GameTranslatorConfig {
    pub fn from_json_str(raw: &str) -> Self {
        serde_json::from_str::<Self>(raw).unwrap_or_default()
    }

    pub fn sanitized(mut self) -> Self {
        self.dialogue_roi = self.dialogue_roi.map(NormalizedRoi::clamp);
        self.speaker_roi = self.speaker_roi.map(NormalizedRoi::clamp);
        self
    }
}

pub fn crop_rgba_region(
    rgba: &[u8],
    img_w: u32,
    img_h: u32,
    roi: NormalizedRoi,
) -> AppResult<(Vec<u8>, u32, u32)> {
    let expected = (img_w as usize)
        .checked_mul(img_h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| AppError::InvalidInput("画面尺寸溢出".into()))?;
    if rgba.len() < expected {
        return Err(AppError::InvalidInput("画面缓冲长度不足，无法裁剪 ROI".into()));
    }
    let (x0, y0, cw, ch) = roi.to_pixel_rect(img_w, img_h);
    if cw == 0 || ch == 0 {
        return Err(AppError::InvalidInput("裁剪区域为空".into()));
    }
    let mut out = vec![0u8; (cw * ch * 4) as usize];
    let src_stride = (img_w * 4) as usize;
    let dst_stride = (cw * 4) as usize;
    for row in 0..ch as usize {
        let src_start = (y0 as usize + row) * src_stride + (x0 as usize) * 4;
        let dst_start = row * dst_stride;
        out[dst_start..dst_start + dst_stride]
            .copy_from_slice(&rgba[src_start..src_start + dst_stride]);
    }
    Ok((out, cw, ch))
}

/// Compute a 64-bit difference hash (dHash) over a 9x8 downsampled grayscale grid.
pub fn compute_dhash_rgba(rgba: &[u8], w: u32, h: u32) -> u64 {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
        return 0;
    }
    let mut grid = [0f32; 9 * 8];
    for gy in 0..8usize {
        let sy = ((gy as f32 + 0.5) * h as f32 / 8.0) as u32;
        let sy = sy.min(h - 1);
        for gx in 0..9usize {
            let sx = ((gx as f32 + 0.5) * w as f32 / 9.0) as u32;
            let sx = sx.min(w - 1);
            let idx = ((sy * w + sx) * 4) as usize;
            let r = rgba[idx] as f32;
            let g = rgba[idx + 1] as f32;
            let b = rgba[idx + 2] as f32;
            grid[gy * 9 + gx] = 0.299 * r + 0.587 * g + 0.114 * b;
        }
    }
    let mut hash = 0u64;
    let mut bit = 0u32;
    for gy in 0..8usize {
        for gx in 0..8usize {
            if grid[gy * 9 + gx] > grid[gy * 9 + gx + 1] {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Debouncer for typewriter-style visual novel text rendering.
/// Resets the timer whenever frames keep changing and fires once after stability exceeds `debounce_ms`.
#[derive(Debug, Clone)]
pub struct TypewriterDebouncer {
    debounce_ms: u64,
    diff_threshold: u32,
    pending_hash: Option<u64>,
    last_change_ms: u64,
    last_triggered_hash: Option<u64>,
}

impl TypewriterDebouncer {
    pub fn new(debounce_ms: u64, diff_threshold: u32) -> Self {
        Self {
            debounce_ms,
            diff_threshold,
            pending_hash: None,
            last_change_ms: 0,
            last_triggered_hash: None,
        }
    }

    pub fn observe(&mut self, frame_hash: u64, now_ms: u64) -> bool {
        match self.pending_hash {
            None => {
                self.pending_hash = Some(frame_hash);
                self.last_change_ms = now_ms;
                false
            }
            Some(prev) => {
                if hamming_distance(prev, frame_hash) >= self.diff_threshold {
                    // Frame is still changing (typewriter effect or transition): reset timer.
                    self.pending_hash = Some(frame_hash);
                    self.last_change_ms = now_ms;
                    return false;
                }
                if now_ms.saturating_sub(self.last_change_ms) < self.debounce_ms {
                    return false;
                }
                let changed_since_trigger = match self.last_triggered_hash {
                    None => true,
                    Some(last) => hamming_distance(last, frame_hash) >= self.diff_threshold,
                };
                if changed_since_trigger {
                    self.last_triggered_hash = Some(frame_hash);
                    true
                } else {
                    false
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_roi_clamps_and_scales_across_resolutions() {
        let out_of_bounds = NormalizedRoi {
            x: -0.2,
            y: 0.85,
            w: 1.5,
            h: 0.4,
        };
        let c = out_of_bounds.clamp();
        assert!((c.x - 0.0).abs() < 1e-5);
        assert!((c.w - 1.0).abs() < 1e-5);
        assert!((c.y + c.h - 1.0).abs() < 1e-5);

        let roi = NormalizedRoi {
            x: 0.1,
            y: 0.7,
            w: 0.8,
            h: 0.25,
        };
        let (x1, y1, w1, h1) = roi.to_pixel_rect(1280, 720);
        let (x2, y2, w2, h2) = roi.to_pixel_rect(1920, 1080);
        assert_eq!((x1, y1, w1, h1), (128, 504, 1024, 180));
        assert_eq!((x2, y2, w2, h2), (192, 756, 1536, 270));
    }

    #[test]
    fn crop_rgba_extracts_exact_pixels() {
        // 4x4 RGBA image where pixel (x,y) has R=x, G=y, B=10, A=255
        let mut rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4u8 {
            for x in 0..4u8 {
                rgba.extend_from_slice(&[x, y, 10, 255]);
            }
        }
        let roi = NormalizedRoi {
            x: 0.5,
            y: 0.5,
            w: 0.5,
            h: 0.5,
        };
        let (crop, cw, ch) = crop_rgba_region(&rgba, 4, 4, roi).unwrap();
        assert_eq!((cw, ch), (2, 2));
        // top-left of crop should be (2,2)
        assert_eq!(&crop[0..4], &[2, 2, 10, 255]);
        // bottom-right of crop should be (3,3)
        assert_eq!(&crop[12..16], &[3, 3, 10, 255]);
    }

    #[test]
    fn debouncer_triggers_once_after_typewriter_stabilizes() {
        let mut d = TypewriterDebouncer::new(300, 5);
        // Simulate 5 frames changing every 80ms
        let hashes = [0x0000_0000_0000_0001u64, 0x00FF, 0xFFFF, 0xFF00_FF00, 0xAAAA_5555_AAAA_5555];
        for (i, &h) in hashes.iter().enumerate() {
            assert!(!d.observe(h, (i as u64) * 80));
        }
        // Still within 300ms stability window
        assert!(!d.observe(hashes[4], 320 + 200));
        // Crossed 300ms stability -> fires exactly once
        assert!(d.observe(hashes[4], 320 + 310));
        // Same frame again -> must not re-fire
        assert!(!d.observe(hashes[4], 320 + 800));
    }
}
