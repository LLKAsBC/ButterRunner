use chardetng::EncodingDetector;
use encoding_rs::{Encoding, GB18030, GBK, SHIFT_JIS, UTF_8};

/// Supported encoding keys exposed to the frontend.
pub const ENC_AUTO: &str = "auto";
pub const ENC_UTF8: &str = "utf-8";
pub const ENC_SHIFT_JIS: &str = "shift_jis";
pub const ENC_GBK: &str = "gbk";
pub const ENC_GB18030: &str = "gb18030";

#[derive(Debug, Clone)]
pub struct EncodingDetection {
    pub encoding: &'static str,
    pub label: &'static str,
    pub confidence: f32,
}

pub fn encoding_from_key(key: &str) -> (&'static str, &'static str, &'static Encoding) {
    match key.trim().to_ascii_lowercase().as_str() {
        "utf-8" | "utf8" => (ENC_UTF8, "UTF-8", UTF_8),
        "shift_jis" | "shift-jis" | "sjis" | "cp932" | "ms932" => {
            (ENC_SHIFT_JIS, "日文 Shift-JIS (CP932)", SHIFT_JIS)
        }
        "gbk" | "cp936" => (ENC_GBK, "简中 GBK (CP936)", GBK),
        "gb18030" => (ENC_GB18030, "简中 GB18030", GB18030),
        _ => (ENC_UTF8, "UTF-8", UTF_8),
    }
}

pub fn decode_bytes(raw: &[u8], enc_key: &str) -> String {
    let (_, _, encoding) = encoding_from_key(enc_key);
    let (cow, _, _) = encoding.decode(raw);
    cow.into_owned()
}

/// Detect the most likely filename encoding from a sample of raw archive entry names.
pub fn detect_filename_encoding(raw_names: &[Vec<u8>], all_utf8_flagged: bool) -> EncodingDetection {
    if all_utf8_flagged {
        return EncodingDetection {
            encoding: ENC_UTF8,
            label: "UTF-8",
            confidence: 1.0,
        };
    }

    let non_ascii: Vec<&[u8]> = raw_names
        .iter()
        .map(|v| v.as_slice())
        .filter(|b| b.iter().any(|&c| c >= 0x80))
        .take(200)
        .collect();

    if non_ascii.is_empty() {
        return EncodingDetection {
            encoding: ENC_UTF8,
            label: "UTF-8（纯英文/ASCII）",
            confidence: 1.0,
        };
    }

    // If every non-ASCII name is valid strict UTF-8, prefer UTF-8.
    let all_valid_utf8 = non_ascii.iter().all(|b| std::str::from_utf8(b).is_ok());
    if all_valid_utf8 {
        return EncodingDetection {
            encoding: ENC_UTF8,
            label: "UTF-8",
            confidence: 0.98,
        };
    }

    // Use chardetng as a strong signal across concatenated non-ASCII names.
    let mut detector = EncodingDetector::new();
    for name in &non_ascii {
        detector.feed(name, false);
        detector.feed(b"\n", false);
    }
    let guessed = detector.guess(None, true);

    let candidates: [(&'static str, &'static str, &'static Encoding); 4] = [
        (ENC_SHIFT_JIS, "日文 Shift-JIS (CP932)", SHIFT_JIS),
        (ENC_GBK, "简中 GBK (CP936)", GBK),
        (ENC_GB18030, "简中 GB18030", GB18030),
        (ENC_UTF8, "UTF-8", UTF_8),
    ];

    let mut best_key = ENC_SHIFT_JIS;
    let mut best_label = "日文 Shift-JIS (CP932)";
    let mut best_score = f32::NEG_INFINITY;
    let mut second_score = f32::NEG_INFINITY;

    for (key, label, enc) in candidates {
        let mut score = 0.0f32;
        if enc == guessed {
            score += 28.0;
        }
        // Slight bonus for GBK over GB18030 on identical strings so users see familiar label.
        if key == ENC_GBK && guessed == GBK {
            score += 2.0;
        }
        if key == ENC_SHIFT_JIS && guessed == SHIFT_JIS {
            score += 2.0;
        }

        let mut total_chars = 0usize;
        let mut error_count = 0usize;

        for name in &non_ascii {
            let (decoded, _, had_errors) = enc.decode(name);
            if had_errors {
                error_count += 1;
                score -= 40.0;
            }
            for ch in decoded.chars() {
                total_chars += 1;
                match ch {
                    '\u{FFFD}' => score -= 25.0,
                    // Hiragana & Katakana strongly signal Shift-JIS Japanese game archives.
                    '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' => score += 5.5,
                    // Common CJK punctuation / fullwidth brackets.
                    '。' | '、' | '「' | '」' | '『' | '』' | '【' | '】' | '（' | '）' | '〜' | '　' => {
                        score += 3.0
                    }
                    // Halfwidth Katakana often appears as mojibake when GBK bytes are read as Shift-JIS.
                    '\u{FF61}'..='\u{FF9F}' => score -= 3.5,
                    // Standard CJK Unified Ideographs.
                    '\u{4E00}'..='\u{9FFF}' => score += 1.6,
                    // ASCII printable is neutral-positive.
                    ' '..='~' => score += 0.2,
                    // Control characters or Latin-1 supplement mojibake.
                    '\u{0000}'..='\u{001F}' => score -= 12.0,
                    '\u{00A1}'..='\u{024F}' => score -= 4.0,
                    // Box drawing / Cyrillic / Greek often appear as mojibake when Shift-JIS is read as GBK.
                    '\u{0370}'..='\u{04FF}' | '\u{2500}'..='\u{257F}' => score -= 3.0,
                    _ => score -= 0.5,
                }
            }

            // Heuristic bonus for common game file keywords
            let lower = decoded.to_ascii_lowercase();
            if lower.contains("game.exe")
                || lower.contains(".xp3")
                || lower.contains("www/")
                || lower.contains("data/")
                || lower.contains("savedata")
                || lower.contains("manual")
                || lower.contains("readme")
                || lower.contains("汉化")
                || lower.contains("中文")
                || lower.contains("本体")
                || lower.contains("体験版")
                || lower.contains("製品版")
                || lower.contains("マニュアル")
            {
                score += 6.0;
            }
        }

        // Penalize candidates that produced decode errors heavily on short archives.
        if total_chars > 0 && error_count == 0 {
            score += 10.0;
        }

        if score > best_score {
            second_score = best_score;
            best_score = score;
            best_key = key;
            best_label = label;
        } else if score > second_score {
            second_score = score;
        }
    }

    let margin = (best_score - second_score).max(0.0);
    let confidence = (0.55 + (margin / 120.0).min(0.44)).clamp(0.55, 0.99);

    EncodingDetection {
        encoding: best_key,
        label: best_label,
        confidence,
    }
}
