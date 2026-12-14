//! Map-sourced names in the glyph repertoire the device font draws.
//!
//! The face carries ASCII, Latin-1 Supplement and Latin Extended-A, and every other character
//! draws as `?`. [`obc_render::glyph_supported`] reads that repertoire off the real font strip, so
//! it is the one definition and the bake cannot drift from the device. Names are normalized here,
//! once, rather than at each place that reads an OSM tag.

use obc_render::glyph_supported;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// Cyrillic а to я (U+0430 to U+044F) in code order. `ъ` and `ь` carry no sound and spell empty.
const CYRILLIC: [&str; 32] = [
    "a", "b", "v", "g", "d", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s", "t", "u", "f", "kh",
    "ts", "ch", "sh", "shch", "", "y", "", "e", "yu", "ya",
];

/// Greek α to ω (U+03B1 to U+03C9) in code order, including final sigma at index 17.
const GREEK: [&str; 25] = [
    "a", "v", "g", "d", "e", "z", "i", "th", "i", "k", "l", "m", "n", "x", "o", "p", "r", "s", "s", "t", "y", "f",
    "ch", "ps", "o",
];

/// One character to its ASCII spelling, for what decomposition does not reach: the typographic
/// punctuation, the letters with no decomposition, and the German digraphs decomposition would
/// flatten to a bare vowel.
///
/// Letters are listed in lowercase. An uppercase letter is looked up in lowercase and capitalized
/// again afterwards, so a digraph keeps its second letter small: `Жуков` is `Zhukov`, and a
/// shouted word gets its capitals from [`upper_word_mask`] rather than from this table.
fn spelling(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
        '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{2032}' => "'",
        '\u{201c}' | '\u{201d}' | '\u{201e}' => "\"",
        'ä' => "ae",
        'ö' => "oe",
        'ü' => "ue",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        'ø' => "o",
        'ð' | 'đ' => "d",
        'þ' => "th",
        'ł' => "l",
        'ħ' => "h",
        'ŧ' => "t",
        'ŋ' => "n",
        'ı' => "i",
        'ĸ' => "k",
        'ơ' => "o",
        'ư' => "u",
        'ə' => "e",
        'а'..='я' => CYRILLIC[c as usize - 'а' as usize],
        'ё' => "yo",
        'ґ' => "g",
        'є' => "ye",
        'і' => "i",
        'ј' => "j",
        'ђ' => "dj",
        'ћ' => "c",
        'љ' => "lj",
        'њ' => "nj",
        'џ' | 'ѕ' => "dz",
        'α'..='ω' => GREEK[c as usize - 'α' as usize],
        _ => return None,
    })
}

/// `c` spelled in printable ASCII: itself when it already is one, else the table spelling, else
/// its compatibility decomposition without the combining marks.
///
/// A decomposition piece nothing reaches is dropped rather than failing the character, because a
/// letter beside it still carries the name: `ŀ` decomposes to `l` and a middle dot.
///
/// `None` for whitespace, for a control, and for every script nothing reaches, such as CJK.
fn spell_ascii(c: char) -> Option<String> {
    if c.is_ascii_graphic() {
        return Some(c.to_string());
    }
    if c.is_whitespace() || c.is_control() {
        return None;
    }
    if let Some(spelled) = spelling(c) {
        return Some(spelled.to_string());
    }
    if c.is_uppercase() {
        if let Some(spelled) = c.to_lowercase().next().and_then(spelling) {
            return Some(capitalized(spelled));
        }
    }
    let base: String = c.nfkd().filter(|piece| !is_combining_mark(*piece)).collect();
    // Decomposition is idempotent, so a character that decomposes to itself has nothing more to
    // give, and the recursion below is therefore one level deep.
    if base.chars().eq(core::iter::once(c)) {
        return None;
    }
    let spelled: String = base.chars().filter_map(spell_ascii).collect();
    (!spelled.is_empty()).then_some(spelled)
}

/// [`spell_ascii`] for one character of a name. `upper_word` comes from [`upper_word_mask`] and
/// puts a multi-letter spelling in full capitals, so `ЖУК` is `ZHUK` where `Жуков` is `Zhukov`.
///
/// Callers turn `None` into a word break or drop the character.
pub fn to_ascii(c: char, upper_word: bool) -> Option<String> {
    let spelled = spell_ascii(c)?;
    Some(if upper_word { spelled.to_ascii_uppercase() } else { spelled })
}

/// Whether each character of `raw` sits in a word of two or more letters that are all uppercase.
///
/// A single capital is title case, not shouting, so it is not marked: the rule reads the word, and
/// one letter is not a word's worth of evidence.
fn upper_word_mask(raw: &str) -> Vec<bool> {
    let chars: Vec<char> = raw.chars().collect();
    let mut mask = vec![false; chars.len()];
    let mut at = 0;
    while at < chars.len() {
        if !chars[at].is_alphabetic() {
            at += 1;
            continue;
        }
        let end = chars[at..].iter().position(|c| !c.is_alphabetic()).map_or(chars.len(), |n| at + n);
        if end - at >= 2 && chars[at..end].iter().all(|c| c.is_uppercase()) {
            mask[at..end].fill(true);
        }
        at = end;
    }
    mask
}

/// Every character of `raw` spelled in printable ASCII, with a word break where nothing reaches
/// one. Whitespace collapses and the result is trimmed.
pub fn to_ascii_name(raw: &str) -> String {
    let spelled: String = raw
        .chars()
        .zip(upper_word_mask(raw))
        .map(|(c, upper)| to_ascii(c, upper).unwrap_or_else(|| " ".into()))
        .collect();
    collapse(&spelled)
}

fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `raw` rewritten into the device repertoire: a character the font draws is kept as it is, one it
/// does not is spelled in ASCII, and one that nothing reaches stays put, so the result still fails
/// the drawable test. Runs of whitespace collapse to one space, and the result is trimmed.
pub fn to_repertoire(raw: &str) -> String {
    let mapped: String = raw
        .chars()
        .zip(upper_word_mask(raw))
        .map(|(c, upper)| {
            if c.is_whitespace() {
                " ".to_string()
            } else if glyph_supported(c) {
                c.to_string()
            } else {
                to_ascii(c, upper).unwrap_or_else(|| c.to_string())
            }
        })
        .collect();
    collapse(&mapped)
}

/// The name the device stores: `source` folded into the repertoire, else the first `fallbacks`
/// entry that folds cleanly, else the fold with the unreachable characters dropped.
///
/// `None` when nothing readable is left. The caller then drops the name, or the record with it,
/// because a row of question marks is worse than no label.
pub fn device_name<'a>(source: &str, fallbacks: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let folded = to_repertoire(source);
    if let Some(name) = usable(&folded) {
        return Some(name);
    }
    for fallback in fallbacks {
        if let Some(name) = usable(&to_repertoire(fallback)) {
            return Some(name);
        }
    }
    // A dropped character is a word break, never nothing: `AB東CD` is two words, not `ABCD`.
    let broken: String = folded.chars().map(|c| if glyph_supported(c) { c } else { ' ' }).collect();
    usable(&collapse(&broken))
}

fn usable(folded: &str) -> Option<String> {
    (!folded.is_empty() && folded.chars().all(glyph_supported)).then(|| folded.to_string())
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The letters that decomposition does not reach are spelled by hand. Every other letter of
    /// Latin-1 and Latin Extended-A loses its marks to plain letters of its own case.
    #[test]
    fn every_latin_letter_of_the_font_has_an_ascii_spelling() {
        assert_eq!(
            to_ascii_name("Ää Öö Üü ß Ææ Œœ Øø Ðð Đđ Þþ Łł Ħħ Ŧŧ Ŋŋ ı ĸ ſ Ĳĳ ŉ"),
            "Aeae Oeoe Ueue ss Aeae Oeoe Oo Dd Dd Thth Ll Hh Tt Nn i k s IJij n"
        );
        for c in ('\u{c0}'..='\u{17f}').filter(|c| c.is_alphabetic()) {
            let spelled = to_ascii(c, false).unwrap_or_default();
            assert!(!spelled.is_empty() && spelled.chars().all(|l| l.is_ascii_alphabetic()), "{c:?} is {spelled:?}");
            assert_eq!(spelled.starts_with(|l: char| l.is_ascii_uppercase()), c.is_uppercase(), "{c:?} is {spelled:?}");
        }
    }

    /// The fold may never touch a character the device can already draw, so the packer's table can
    /// not disagree with the font about the repertoire. The device strips are Terminus, which has no
    /// glyph above U+FFFF, so the Basic Multilingual Plane holds every drawable character.
    #[test]
    fn every_drawable_character_survives_the_fold() {
        for code in 0..=0xFFFF {
            let Some(c) = char::from_u32(code) else { continue };
            // A drawable space still collapses, and a control is dropped by the record writer.
            if !glyph_supported(c) || c.is_whitespace() || c.is_control() {
                continue;
            }
            assert_eq!(to_repertoire(&c.to_string()), c.to_string(), "{c:?} (U+{code:04X}) is drawable");
        }
    }

    /// A shouted word shouts its digraphs too; one capital is a name, not shouting. A character
    /// that nothing reaches breaks the word, unless a letter beside it carries on.
    #[test]
    fn a_fold_follows_the_case_and_the_breaks_of_its_word() {
        assert_eq!(to_repertoire("ЖУК"), "ZHUK");
        assert_eq!(to_repertoire("Москва"), "Moskva");
        assert_eq!(to_repertoire("Жуков"), "Zhukov");
        assert_eq!(to_repertoire("ΑΘΗΝΑ"), "ATHINA");
        assert_eq!(to_repertoire("ЩУКА Жуков"), "SHCHUKA Zhukov", "the rule reads one word at a time");
        assert_eq!(to_repertoire("Đà Nẵng"), "Đà Nang", "Đ is in the font; the stacked Vietnamese marks are not");
        assert_eq!(to_ascii_name("Ærøskøbing"), "Aeroskobing", "a ligature takes the case of its word");
        assert_eq!(to_ascii_name("ÆRØSKØBING"), "AEROSKOBING");
        assert_eq!(to_ascii_name("Paral·lel"), "Paral lel", "a middle dot of its own is a word break");
        assert_eq!(to_ascii_name("Paraŀlel"), "Parallel", "but the ligature keeps the letter beside it");
    }

    #[test]
    fn a_name_the_fold_cannot_reach_ends_on_what_is_readable() {
        assert_eq!(device_name("東京", []), None, "nothing readable is left");
        assert_eq!(device_name("Café 東京", []).as_deref(), Some("Café"), "the last rung drops what is left");
        assert_eq!(device_name("AB東CD", []).as_deref(), Some("AB CD"), "and breaks the word rather than glue it");
    }
}
