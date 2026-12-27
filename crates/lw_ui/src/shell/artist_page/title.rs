//! A song title in the parts that may shrink one after the other; slices of the title, so a frame can split it.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Title<'a> {
    pub(super) base: &'a str,
    /// "(Someone Remix)", "- Live": what tells two songs of one name apart.
    pub(super) version: &'a str,
    /// The names after "feat."; the row names them beside the title.
    pub(super) guests: &'a str,
}
const GUESTS: [&str; 4] = ["featuring", "feat", "ft", "with"];
const VERSIONS: [&str; 18] = [
    "mix",
    "version",
    "edit",
    "dub",
    "refix",
    "re-fix",
    "rework",
    "bootleg",
    "flip",
    "vip",
    "live",
    "instrumental",
    "acoustic",
    "demo",
    "vocal",
    "remaster",
    "remake",
    "session",
];

/// Whether "text" has "word" somewhere, ASCII letters in either case.
pub(super) fn has(text: &str, word: &str) -> bool {
    let mut windows = text.as_bytes().windows(word.len().max(1));
    windows.any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
}
/// What follows "feat." and its like at the start of "text".
fn guests(text: &str) -> Option<&str> {
    GUESTS.iter().find_map(|word| {
        let (head, rest) = text.split_at_checked(word.len())?;
        let names = rest.strip_prefix('.').unwrap_or(rest);
        (head.eq_ignore_ascii_case(word) && names.starts_with(char::is_whitespace))
            .then(|| names.trim())
    })
}
fn version(text: &str) -> (&str, &str) {
    let text = text.trim_end();
    let tail = if text.ends_with([')', ']']) {
        text.rfind(['(', '['])
    } else {
        text.rfind(" - ")
    };
    match tail.filter(|&at| at > 0) {
        Some(at) if VERSIONS.iter().any(|word| has(&text[at..], word)) => {
            (text[..at].trim_end(), text[at..].trim_start())
        }
        _ => (text, ""),
    }
}
pub(super) fn split(title: &str) -> Title<'_> {
    let spaced = title.match_indices(' ').filter_map(|(at, _)| {
        let names = guests(&title[at + 1..]).filter(|_| at > 0)?;
        // "with" is a word of many titles; only in brackets it names a guest
        (!title[at + 1..].starts_with(['w', 'W'])).then_some((at, title.len(), names))
    });
    let bracketed = title.match_indices(['(', '[']).filter_map(|(at, _)| {
        let end = at + 1 + title[at + 1..].find([')', ']'])?;
        let names = guests(&title[at + 1..end]).filter(|_| at > 0)?;
        Some((at, end + 1, names))
    });
    let found = bracketed.chain(spaced).next();
    let Some((start, end, guests)) = found else {
        let (base, version) = version(title);
        return Title {
            base,
            version,
            guests: "",
        };
    };
    let (head, tail) = (title[..start].trim_end(), title[end..].trim());
    if tail.is_empty() {
        let (base, version) = version(head);
        return Title {
            base,
            version,
            guests,
        };
    }
    if VERSIONS.iter().any(|word| has(tail, word)) {
        return Title {
            base: head,
            version: tail,
            guests,
        };
    }
    Title {
        base: title,
        ..Title::default()
    }
}

#[test]
fn titles_keep_the_song_the_mix_and_the_guests_apart() {
    for (title, base, version, guests) in [
        ("Plain", "Plain", "", ""),
        ("Song (Someone Remix)", "Song", "(Someone Remix)", ""),
        ("Song - Radio Edit", "Song", "- Radio Edit", ""),
        ("Song (feat. One & Two)", "Song", "", "One & Two"),
        ("Song (feat. One) [Two Dub]", "Song", "[Two Dub]", "One"),
        ("Song (Two Dub) ft. One", "Song", "(Two Dub)", "One"),
        ("Dance with me", "Dance with me", "", ""),
        ("Song (with One)", "Song", "", "One"),
        ("(Remix)", "(Remix)", "", ""),
        ("Song (Part 2)", "Song (Part 2)", "", ""),
        ("Été (feat. Zoë", "Été (feat. Zoë", "", ""),
        ("", "", "", ""),
    ] {
        assert_eq!(
            split(title),
            Title {
                base,
                version,
                guests
            },
            "{title}"
        );
    }
}
