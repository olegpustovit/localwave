//! Unicode decomposition and mark removal for the prototype's search keys.

// Generated with tools/discovery-unicode.py. Records contain a code point and a
// packed 24-bit payload offset / 8-bit UTF-8 length, both little endian.
const SEARCH: &[u8] = include_bytes!("unicode.bin");
const SORT: &[u8] = include_bytes!("unicode-sort.bin");

fn decomposition(data: &'static [u8], c: char) -> Option<&'static str> {
    let count = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let records = &data[4..4 + count * 8];
    let mut low = 0;
    let mut high = count;
    while low < high {
        let middle = (low + high) / 2;
        let row = &records[middle * 8..][..8];
        match u32::from_le_bytes(row[..4].try_into().unwrap()).cmp(&(c as u32)) {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => {
                let size = u32::from_le_bytes(row[4..].try_into().unwrap()) as usize;
                let offset = 4 + count * 8 + (size >> 8);
                return std::str::from_utf8(&data[offset..offset + (size & 255)]).ok();
            }
        }
    }
    None
}

pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    normalize_into(text, &mut out);
    out
}

/// Reuses a caller-provided normalization buffer.
pub fn normalize_into(text: &str, out: &mut String) {
    out.clear();
    let mut space = false;
    let mut emit = |c: char| {
        let replacement = match c {
            '&' => {
                if !out.is_empty() && !space {
                    out.push(' ');
                }
                space = true;
                "and"
            }
            '\'' | '’' | '‘' => return,
            'ø' => "o",
            'æ' => "ae",
            'œ' => "oe",
            'ß' => "ss",
            'đ' | 'ð' => "d",
            'þ' => "th",
            'ł' => "l",
            'ı' => "i",
            '$' => "s",
            '¥' => "y",
            c if c.is_alphanumeric() => {
                if space && !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
                space = false;
                out.push(c);
                return;
            }
            _ => {
                space = true;
                return;
            }
        };
        if space && !out.is_empty() && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push_str(replacement);
        space = c == '&';
    };
    unaccented(text, SEARCH, &mut emit);
}

fn unaccented(text: &str, data: &'static [u8], emit: &mut impl FnMut(char)) {
    for c in text.chars() {
        if ('\u{ac00}'..='\u{d7a3}').contains(&c) {
            let syllable = c as u32 - 0xac00;
            emit(char::from_u32(0x1100 + syllable / 588).unwrap());
            emit(char::from_u32(0x1161 + syllable % 588 / 28).unwrap());
            if !syllable.is_multiple_of(28) {
                emit(char::from_u32(0x11a7 + syllable % 28).unwrap());
            }
        } else if !c.is_ascii()
            && let Some(expanded) = decomposition(data, c)
        {
            expanded
                .chars()
                .flat_map(char::to_lowercase)
                .for_each(&mut *emit);
        } else {
            c.to_lowercase().for_each(&mut *emit);
        }
    }
}

/// The library's alphabetical order keeps punctuation and ignores accents, case and leading "The".
pub fn alphabetical_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    unaccented(text, SORT, &mut |c| out.push(c));
    if let Some(rest) = out
        .strip_prefix("the")
        .filter(|rest| rest.starts_with(char::is_whitespace))
    {
        let at = out.len() - rest.trim_start().len();
        out.drain(..at);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{alphabetical_key, normalize};

    #[test]
    fn alphabetical_order_keeps_punctuation_and_removes_articles_and_accents() {
        assert_eq!(alphabetical_key("The Écho (Live)"), "echo (live)");
        assert!(alphabetical_key("#Test") < alphabetical_key("1 Test"));
        assert_eq!(alphabetical_key("E\u{301}cho"), "echo");
        assert_eq!(alphabetical_key("The\t… Écho"), "… echo");
        assert_eq!(alphabetical_key("한글"), alphabetical_key("한글"));
    }

    #[test]
    fn folds_accents_compatibility_characters_and_special_letters() {
        assert_eq!(
            normalize(" Café / Cafe\u{301} Ａ＆Ｂ Łødź ’Tést' ﬀ ①"),
            "cafe cafe a and b lodz test ff 1"
        );
        assert_eq!(normalize("한글"), normalize("한글"));
    }
}
