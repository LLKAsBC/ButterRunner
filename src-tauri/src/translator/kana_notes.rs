/// Lightweight built-in Gojuon / Kana reference helper for Japanese beginners & puzzle clues.
/// Especially useful when games display isolated kana (e.g. `あ / い / う`, `ア イ ウ`)
/// that correspond to cipher keys, locks, or alphabetical hints.

struct KanaInfo {
    hira: char,
    kata: char,
    romaji: &'static str,
    row: &'static str,
    order: u8,
}

const KANA_TABLE: &[KanaInfo] = &[
    KanaInfo { hira: 'あ', kata: 'ア', romaji: "a", row: "あ行", order: 1 },
    KanaInfo { hira: 'い', kata: 'イ', romaji: "i", row: "あ行", order: 2 },
    KanaInfo { hira: 'う', kata: 'ウ', romaji: "u", row: "あ行", order: 3 },
    KanaInfo { hira: 'え', kata: 'エ', romaji: "e", row: "あ行", order: 4 },
    KanaInfo { hira: 'お', kata: 'オ', romaji: "o", row: "あ行", order: 5 },
    KanaInfo { hira: 'か', kata: 'カ', romaji: "ka", row: "か行", order: 6 },
    KanaInfo { hira: 'き', kata: 'キ', romaji: "ki", row: "か行", order: 7 },
    KanaInfo { hira: 'く', kata: 'ク', romaji: "ku", row: "か行", order: 8 },
    KanaInfo { hira: 'け', kata: 'ケ', romaji: "ke", row: "か行", order: 9 },
    KanaInfo { hira: 'こ', kata: 'コ', romaji: "ko", row: "か行", order: 10 },
    KanaInfo { hira: 'さ', kata: 'サ', romaji: "sa", row: "さ行", order: 11 },
    KanaInfo { hira: 'し', kata: 'シ', romaji: "shi", row: "さ行", order: 12 },
    KanaInfo { hira: 'す', kata: 'ス', romaji: "su", row: "さ行", order: 13 },
    KanaInfo { hira: 'せ', kata: 'セ', romaji: "se", row: "さ行", order: 14 },
    KanaInfo { hira: 'そ', kata: 'ソ', romaji: "so", row: "さ行", order: 15 },
    KanaInfo { hira: 'た', kata: 'タ', romaji: "ta", row: "た行", order: 16 },
    KanaInfo { hira: 'ち', kata: 'チ', romaji: "chi", row: "た行", order: 17 },
    KanaInfo { hira: 'つ', kata: 'ツ', romaji: "tsu", row: "た行", order: 18 },
    KanaInfo { hira: 'て', kata: 'テ', romaji: "te", row: "た行", order: 19 },
    KanaInfo { hira: 'と', kata: 'ト', romaji: "to", row: "た行", order: 20 },
    KanaInfo { hira: 'な', kata: 'ナ', romaji: "na", row: "な行", order: 21 },
    KanaInfo { hira: 'に', kata: 'ニ', romaji: "ni", row: "な行", order: 22 },
    KanaInfo { hira: 'ぬ', kata: 'ヌ', romaji: "nu", row: "な行", order: 23 },
    KanaInfo { hira: 'ね', kata: 'ネ', romaji: "ne", row: "な行", order: 24 },
    KanaInfo { hira: 'の', kata: 'ノ', romaji: "no", row: "な行", order: 25 },
    KanaInfo { hira: 'は', kata: 'ハ', romaji: "ha", row: "は行", order: 26 },
    KanaInfo { hira: 'ひ', kata: 'ヒ', romaji: "hi", row: "は行", order: 27 },
    KanaInfo { hira: 'ふ', kata: 'フ', romaji: "fu", row: "は行", order: 28 },
    KanaInfo { hira: 'へ', kata: 'ヘ', romaji: "he", row: "は行", order: 29 },
    KanaInfo { hira: 'ほ', kata: 'ホ', romaji: "ho", row: "は行", order: 30 },
    KanaInfo { hira: 'ま', kata: 'マ', romaji: "ma", row: "ま行", order: 31 },
    KanaInfo { hira: 'み', kata: 'ミ', romaji: "mi", row: "ま行", order: 32 },
    KanaInfo { hira: 'む', kata: 'ム', romaji: "mu", row: "ま行", order: 33 },
    KanaInfo { hira: 'め', kata: 'メ', romaji: "me", row: "ま行", order: 34 },
    KanaInfo { hira: 'も', kata: 'モ', romaji: "mo", row: "ま行", order: 35 },
    KanaInfo { hira: 'や', kata: 'ヤ', romaji: "ya", row: "や行", order: 36 },
    KanaInfo { hira: 'ゆ', kata: 'ユ', romaji: "yu", row: "や行", order: 37 },
    KanaInfo { hira: 'よ', kata: 'ヨ', romaji: "yo", row: "や行", order: 38 },
    KanaInfo { hira: 'ら', kata: 'ラ', romaji: "ra", row: "ら行", order: 39 },
    KanaInfo { hira: 'り', kata: 'リ', romaji: "ri", row: "ら行", order: 40 },
    KanaInfo { hira: 'る', kata: 'ル', romaji: "ru", row: "ら行", order: 41 },
    KanaInfo { hira: 'れ', kata: 'レ', romaji: "re", row: "ら行", order: 42 },
    KanaInfo { hira: 'ろ', kata: 'ロ', romaji: "ro", row: "ら行", order: 43 },
    KanaInfo { hira: 'わ', kata: 'ワ', romaji: "wa", row: "わ行", order: 44 },
    KanaInfo { hira: 'を', kata: 'ヲ', romaji: "wo", row: "わ行", order: 45 },
    KanaInfo { hira: 'ん', kata: 'ン', romaji: "n", row: "拨音", order: 46 },
    // Common voiced / semi-voiced
    KanaInfo { hira: 'が', kata: 'ガ', romaji: "ga", row: "が行(浊音)", order: 0 },
    KanaInfo { hira: 'ぎ', kata: 'ギ', romaji: "gi", row: "が行(浊音)", order: 0 },
    KanaInfo { hira: 'ぐ', kata: 'グ', romaji: "gu", row: "が行(浊音)", order: 0 },
    KanaInfo { hira: 'げ', kata: 'ゲ', romaji: "ge", row: "が行(浊音)", order: 0 },
    KanaInfo { hira: 'ご', kata: 'ゴ', romaji: "go", row: "が行(浊音)", order: 0 },
    KanaInfo { hira: 'ざ', kata: 'ザ', romaji: "za", row: "ざ行(浊音)", order: 0 },
    KanaInfo { hira: 'じ', kata: 'ジ', romaji: "ji", row: "ざ行(浊音)", order: 0 },
    KanaInfo { hira: 'ず', kata: 'ズ', romaji: "zu", row: "ざ行(浊音)", order: 0 },
    KanaInfo { hira: 'ぜ', kata: 'ゼ', romaji: "ze", row: "ざ行(浊音)", order: 0 },
    KanaInfo { hira: 'ぞ', kata: 'ゾ', romaji: "zo", row: "ざ行(浊音)", order: 0 },
    KanaInfo { hira: 'だ', kata: 'ダ', romaji: "da", row: "だ行(浊音)", order: 0 },
    KanaInfo { hira: 'ぢ', kata: 'ヂ', romaji: "di/ji", row: "だ行(浊音)", order: 0 },
    KanaInfo { hira: 'づ', kata: 'ヅ', romaji: "du/zu", row: "だ行(浊音)", order: 0 },
    KanaInfo { hira: 'で', kata: 'デ', romaji: "de", row: "だ行(浊音)", order: 0 },
    KanaInfo { hira: 'ど', kata: 'ド', romaji: "do", row: "だ行(浊音)", order: 0 },
    KanaInfo { hira: 'ば', kata: 'バ', romaji: "ba", row: "ば行(浊音)", order: 0 },
    KanaInfo { hira: 'び', kata: 'ビ', romaji: "bi", row: "ば行(浊音)", order: 0 },
    KanaInfo { hira: 'ぶ', kata: 'ブ', romaji: "bu", row: "ば行(浊音)", order: 0 },
    KanaInfo { hira: 'べ', kata: 'ベ', romaji: "be", row: "ば行(浊音)", order: 0 },
    KanaInfo { hira: 'ぼ', kata: 'ボ', romaji: "bo", row: "ば行(浊音)", order: 0 },
    KanaInfo { hira: 'ぱ', kata: 'パ', romaji: "pa", row: "ぱ行(半浊音)", order: 0 },
    KanaInfo { hira: 'ぴ', kata: 'ピ', romaji: "pi", row: "ぱ行(半浊音)", order: 0 },
    KanaInfo { hira: 'ぷ', kata: 'プ', romaji: "pu", row: "ぱ行(半浊音)", order: 0 },
    KanaInfo { hira: 'ぺ', kata: 'ペ', romaji: "pe", row: "ぱ行(半浊音)", order: 0 },
    KanaInfo { hira: 'ぽ', kata: 'ポ', romaji: "po", row: "ぱ行(半浊音)", order: 0 },
];

fn lookup_kana(ch: char) -> Option<&'static KanaInfo> {
    KANA_TABLE.iter().find(|k| k.hira == ch || k.kata == ch)
}

fn is_separator_or_punct(ch: char) -> bool {
    ch.is_whitespace()
        || matches!(
            ch,
            '、' | '，' | ',' | '。' | '.' | '/' | '／' | '・' | '-' | '－' | '―' | '「' | '」' | '『' | '』' | '(' | ')' | '（' | '）' | '[' | ']' | '【' | '】' | '!' | '！' | '?' | '？' | '…' | '〜' | '~' | ':' | '：' | ';' | '；' | '→' | ' '
        )
}

/// Returns concise Chinese beginner notes when `text` looks like isolated kana / puzzle hints.
pub fn analyze_kana_puzzle_notes(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut found: Vec<&'static KanaInfo> = Vec::new();
    let mut non_kana_content = 0usize;

    for ch in trimmed.chars() {
        if is_separator_or_punct(ch) {
            continue;
        }
        if let Some(info) = lookup_kana(ch) {
            found.push(info);
        } else {
            non_kana_content += 1;
        }
    }

    // Trigger only for short isolated kana sequences (1..=8 kana) with zero non-kana chars
    // so ordinary dialogue sentences are never spammed with notes.
    if found.is_empty() || found.len() > 8 || non_kana_content > 0 {
        return None;
    }

    let mut lines = Vec::new();
    lines.push("假名速查（可能对应字母/顺序密码线索）：".to_string());
    for k in &found {
        let pos = if k.order > 0 {
            format!("{} · 第 {} 位", k.row, k.order)
        } else {
            k.row.to_string()
        };
        lines.push(format!("• {} / {} → 罗马音 {}（{}）", k.hira, k.kata, k.romaji, pos));
    }

    let joined_hira: String = found.iter().map(|k| k.hira).collect();
    if joined_hira.contains("いろは") {
        lines.push("提示：「いろは（伊吕波）」是传统日语顺序（类似 A-B-C），常用于旧式解谜排序。".into());
    } else if found.iter().all(|k| k.row == "あ行") {
        lines.push("提示：全部属于元音「あ行（a / i / u / e / o）」，常见于元音暗号或键盘/密码键位对应。".into());
    }

    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explains_isolated_hiragana_and_katakana_vowels() {
        let hira = analyze_kana_puzzle_notes("あ、い、う").unwrap();
        assert!(hira.contains("罗马音 a"));
        assert!(hira.contains("罗马音 i"));
        assert!(hira.contains("罗马音 u"));
        assert!(hira.contains("元音「あ行"));

        let kata = analyze_kana_puzzle_notes("ア イ ウ").unwrap();
        assert!(kata.contains("あ / ア"));
        assert!(kata.contains("第 1 位"));
    }

    #[test]
    fn detects_iroha_sequence_hint() {
        let notes = analyze_kana_puzzle_notes("いろは").unwrap();
        assert!(notes.contains("伊吕波"));
    }

    #[test]
    fn skips_regular_dialogue_sentences() {
        assert!(analyze_kana_puzzle_notes("今日はいい天気ですね。一緒に帰りましょう！").is_none());
        assert!(analyze_kana_puzzle_notes("Password: 1234").is_none());
        assert!(analyze_kana_puzzle_notes("").is_none());
    }
}
