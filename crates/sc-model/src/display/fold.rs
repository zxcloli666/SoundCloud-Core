use unicode_normalization::UnicodeNormalization;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

fn small_cap(ch: char) -> char {
    match ch {
        'ᴀ' => 'a',
        'ʙ' => 'b',
        'ᴄ' => 'c',
        'ᴅ' => 'd',
        'ᴇ' => 'e',
        'ꜰ' => 'f',
        'ɢ' => 'g',
        'ʜ' => 'h',
        'ɪ' => 'i',
        'ᴊ' => 'j',
        'ᴋ' => 'k',
        'ʟ' => 'l',
        'ᴍ' => 'm',
        'ɴ' => 'n',
        'ᴏ' => 'o',
        'ᴘ' => 'p',
        'ꞯ' => 'q',
        'ʀ' => 'r',
        'ꜱ' => 's',
        'ᴛ' => 't',
        'ᴜ' => 'u',
        'ᴠ' => 'v',
        'ᴡ' => 'w',
        'ʏ' => 'y',
        'ᴢ' => 'z',
        '$' => 's',
        other => other,
    }
}

fn is_invisible(ch: char) -> bool {
    matches!(
        ch,
        '\u{200B}'..='\u{200F}' | '\u{FEFF}' | '\u{2060}' | '\u{FFFC}' | '\u{00AD}'
    )
}

fn is_mark(ch: char) -> bool {
    ch.general_category_group() == GeneralCategoryGroup::Mark
}

pub(crate) fn is_letter(ch: char) -> bool {
    ch.general_category_group() == GeneralCategoryGroup::Letter
}

fn is_letter_or_number(ch: char) -> bool {
    matches!(
        ch.general_category_group(),
        GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number
    )
}

fn is_apostrophe(ch: char) -> bool {
    matches!(ch, '\'' | '’' | 'ʼ' | '`')
}

pub fn fold_name(s: &str) -> String {
    let folded: String = s
        .nfkd()
        .filter(|ch| !is_mark(*ch) && !is_invisible(*ch))
        .map(small_cap)
        .collect::<String>()
        .to_lowercase();
    let mut out = String::with_capacity(folded.len());
    let mut prev_space = true;
    for ch in folded.chars() {
        if ch == '&' {
            if !prev_space {
                out.push(' ');
            }
            out.push_str("and ");
            prev_space = true;
        } else if is_letter_or_number(ch) {
            out.push(ch);
            prev_space = false;
        } else if is_apostrophe(ch) {
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    let out = out.trim();
    out.strip_prefix("the ").unwrap_or(out).to_string()
}

#[cfg(test)]
mod tests {
    use super::fold_name;

    #[test]
    fn case_and_punctuation_fold_away() {
        assert_eq!(fold_name("Hello, World!"), "hello world");
        assert_eq!(fold_name("  A--B  "), "a b");
        assert_eq!(fold_name(""), "");
        assert_eq!(fold_name("!!!"), "");
    }

    #[test]
    fn diacritics_fold_to_the_base_letter() {
        assert_eq!(fold_name("Beyoncé"), "beyonce");
        assert_eq!(fold_name("Sigur Rós"), "sigur ros");
        assert_eq!(fold_name("Mötley Crüe"), "motley crue");
    }

    #[test]
    fn compatibility_forms_fold() {
        assert_eq!(fold_name("ＭＯＮＡＲＣＨ"), "monarch");
        assert_eq!(fold_name("𝐌𝐎𝐍𝐀𝐑𝐂𝐇"), "monarch");
        assert_eq!(fold_name("ﬁx"), "fix");
    }

    #[test]
    fn small_caps_fold_to_latin() {
        assert_eq!(fold_name("ᴍᴏɴᴀʀᴄʜ"), "monarch");
        assert_eq!(fold_name("ꜱᴀɴᴛᴀ"), "santa");
    }

    #[test]
    fn dollar_is_s() {
        assert_eq!(fold_name("A$AP Rocky"), "asap rocky");
        assert_eq!(fold_name("Ke$ha"), "kesha");
    }

    #[test]
    fn ampersand_is_and() {
        assert_eq!(fold_name("Simon & Garfunkel"), "simon and garfunkel");
        assert_eq!(fold_name("Simon&Garfunkel"), "simon and garfunkel");
        assert_eq!(fold_name("Simon and Garfunkel"), "simon and garfunkel");
        assert_eq!(fold_name("&co"), "and co");
    }

    #[test]
    fn apostrophes_collapse() {
        assert_eq!(fold_name("Don't"), "dont");
        assert_eq!(fold_name("Don’t"), "dont");
        assert_eq!(fold_name("Donʼt"), "donʼt");
        assert_eq!(fold_name("Don`t"), "dont");
    }

    #[test]
    fn invisible_characters_vanish_without_a_gap() {
        assert_eq!(fold_name("МО\u{200B}КЕРИ"), "мокери");
        assert_eq!(fold_name("\u{FEFF}Name"), "name");
        assert_eq!(fold_name("soft\u{00AD}hyphen"), "softhyphen");
    }

    #[test]
    fn cyrillic_combining_marks_are_dropped() {
        assert_eq!(fold_name("а\u{0483}б"), "аб");
    }

    #[test]
    fn leading_the_is_dropped_once() {
        assert_eq!(fold_name("The Weeknd"), "weeknd");
        assert_eq!(fold_name("the the"), "the");
        assert_eq!(fold_name("Theodor"), "theodor");
        assert_eq!(fold_name("The"), "the");
    }

    #[test]
    fn digits_and_non_latin_letters_stay() {
        assert_eq!(fold_name("Blink-182"), "blink 182");
        assert_eq!(fold_name("Моргенштерн"), "моргенштерн");
        assert_eq!(fold_name("日本語"), "日本語");
    }
}
