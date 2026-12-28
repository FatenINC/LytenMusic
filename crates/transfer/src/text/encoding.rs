//! Байты файла в текст: UTF-8 с меткой и без, иначе Windows-1251.

use std::borrow::Cow;

/// 0x80..=0xBF. Дальше идут А–я подряд.
const CP1251_UPPER: [char; 64] = [
    'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', //
    'ђ', '‘', '’', '“', '”', '•', '–', '—', '\u{98}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', //
    '\u{A0}', 'Ў', 'ў', 'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©', 'Є', '«', '¬', '\u{AD}', '®',
    'Ї', //
    '°', '±', 'І', 'і', 'ґ', 'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ', 'ї',
];

pub(super) fn decode(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(bytes.iter().map(|&byte| from_cp1251(byte)).collect()),
    }
}

fn from_cp1251(byte: u8) -> char {
    match byte {
        0..=0x7F => char::from(byte),
        0x80..=0xBF => CP1251_UPPER[usize::from(byte - 0x80)],
        0xC0..=0xFF => char::from_u32(0x410 + u32::from(byte - 0xC0)).unwrap_or('\u{FFFD}'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_three_encodings() {
        assert_eq!(decode("Ёлка — я".as_bytes()), "Ёлка — я");
        assert_eq!(decode(b"\xEF\xBB\xBFabc"), "abc");
        // iconv -t cp1251
        assert_eq!(
            decode(b"\xA8\xEB\xEA\xE0 \x97 \xFF \xB9\xB8"),
            "Ёлка — я №ё"
        );
    }
}
