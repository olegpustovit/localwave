//! Bounded LRC and plain UTF-8 lyric text from a source or a user-selected file.
use super::{LyricLine, Lyrics};
use std::io;

pub const MAX_LYRIC_BYTES: usize = 256 * 1024;
pub const MAX_LYRIC_LINES: usize = 4096;

pub fn parse_lyrics(bytes: &[u8]) -> io::Result<Lyrics> {
    if bytes.len() > MAX_LYRIC_BYTES || bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid lyrics file",
        ));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
        .trim_start_matches('\u{feff}')
        .trim();
    if text.is_empty() {
        return Ok(Lyrics::None);
    }
    let mut offset = 0i64;
    let mut lines = Vec::new();
    let mut expanded = 0usize;
    let mut stanza_start = false;
    for line in text.lines() {
        let mut rest = line.trim_start();
        if rest.is_empty() {
            stanza_start = true;
            continue;
        }
        if let Some(value) = rest
            .strip_prefix("[offset:")
            .and_then(|value| value.strip_suffix(']'))
        {
            offset = value.trim().parse().unwrap_or(offset);
            continue;
        }
        let mut times = Vec::new();
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|line| line.split_once(']'))
        {
            let Some(time) = timestamp(tag) else {
                break;
            };
            if lines.len() + times.len() >= MAX_LYRIC_LINES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Too many lyric timestamps",
                ));
            }
            times.push(time);
            rest = after;
        }
        expanded = expanded.saturating_add(times.len().saturating_mul(rest.len()));
        if expanded > MAX_LYRIC_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Lyrics expand beyond the size limit",
            ));
        }
        let text = rest.trim();
        let starts = stanza_start && !text.is_empty();
        if starts && !times.is_empty() {
            stanza_start = false;
        }
        lines.extend(times.into_iter().map(|start_ms| LyricLine {
            start_ms,
            stanza_start: starts,
            text: text.to_owned(),
        }));
    }
    if lines.is_empty() {
        return Ok(Lyrics::Plain(text.to_owned()));
    }
    for line in &mut lines {
        line.start_ms = line.start_ms.saturating_add_signed(offset.saturating_neg());
    }
    lines.sort_by_key(|line| line.start_ms);
    Ok(Lyrics::Synced(lines))
}

pub fn embedded_lyrics(tags: &std::collections::BTreeMap<String, String>) -> Option<Lyrics> {
    [
        "SYNCEDLYRICS",
        "LYRICS",
        "UNSYNCEDLYRICS",
        "UNSYNCED LYRICS",
    ]
    .into_iter()
    .filter_map(|key| tags.get(key))
    .filter_map(|text| parse_lyrics(text.as_bytes()).ok())
    .find(|lyrics| *lyrics != Lyrics::None)
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, rest) = tag.split_once(':')?;
    let (seconds, decimals) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    if minutes.len() > 5 || seconds.len() != 2 || decimals.len() > 3 {
        return None;
    }
    let digits = |part: &str| part.bytes().all(|c| c.is_ascii_digit());
    if !digits(minutes) || !digits(seconds) || !digits(decimals) {
        return None;
    }
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds
        .parse::<u64>()
        .ok()
        .filter(|seconds| *seconds < 60)?;
    let ms = decimals.parse::<u64>().unwrap_or(0) * 10u64.pow(3 - decimals.len() as u32);
    Some((minutes * 60 + seconds) * 1000 + ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tags_share_the_lrc_parser() {
        let tags = std::collections::BTreeMap::from([
            (
                "SYNCEDLYRICS".into(),
                "[00:02.30]Fictional timed line".into(),
            ),
            ("LYRICS".into(), "Fictional alternate line".into()),
        ]);
        assert_eq!(
            embedded_lyrics(&tags),
            Some(Lyrics::Synced(vec![LyricLine {
                start_ms: 2300,
                stanza_start: false,
                text: "Fictional timed line".into(),
            }]))
        );
    }

    #[test]
    fn lrc_preserves_blank_stanzas_and_timed_instrumental_lines() {
        let Lyrics::Synced(lines) =
            parse_lyrics(b"[00:02]One\n\n[00:03]\n[00:05][00:15]Two\n[00:10]Three").unwrap()
        else {
            panic!("expected timed lines")
        };
        assert_eq!(
            lines
                .iter()
                .map(|line| line.stanza_start)
                .collect::<Vec<_>>(),
            [false, false, true, false, true]
        );
        assert!(lines[1].text.is_empty());
    }

    #[test]
    fn lrc_offsets_repeated_stamps_and_invalid_input() {
        let lyrics = parse_lyrics("\u{feff}[ti:Fixture]\n[00:04.2][00:15.020] First line\n[00:01.04]Earlier\n[offset:100]".as_bytes()).unwrap();
        let Lyrics::Synced(lines) = lyrics else {
            panic!("expected timed lines");
        };
        assert_eq!(
            lines.iter().map(|line| line.start_ms).collect::<Vec<_>>(),
            [940, 4100, 14920]
        );
        assert_eq!(lines[2].text, "First line");
        assert_eq!(
            parse_lyrics(b"Unstamped line\nNext line").unwrap(),
            Lyrics::Plain("Unstamped line\nNext line".into())
        );
        assert!(parse_lyrics(&[0, 255]).is_err());
        assert!(parse_lyrics(&vec![b'a'; MAX_LYRIC_BYTES + 1]).is_err());
    }
}
