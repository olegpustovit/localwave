use super::{ArtistCredit, Credits, normalize};
use crate::Song;
use std::collections::{HashMap, HashSet};

fn named(name: &str) -> ArtistCredit {
    ArtistCredit {
        id: None,
        name: name.to_owned(),
    }
}

const FEATURES: &[&str] = &["feat.", "feat", "ft.", "ft", "featuring"];
const COLLABORATION: &[&str] = &[
    " & ", " and ", " with ", " x ", ", ", " / ", " vs. ", " vs ",
];

fn featured(text: &str) -> Option<&str> {
    let (tag, name) = text.trim().split_once(char::is_whitespace)?;
    FEATURES
        .iter()
        .any(|feature| tag.eq_ignore_ascii_case(feature))
        .then_some(name.trim())
}

fn split_credit(text: &str, known: &HashSet<String>) -> Vec<ArtistCredit> {
    let mut parts = Vec::new();
    let lower = text.to_ascii_lowercase();
    let feature = [" feat. ", " feat ", " ft. ", " ft ", " featuring "]
        .into_iter()
        .filter_map(|separator| lower.find(separator).map(|pos| (pos, separator.len())))
        .min();
    let text = if let Some((at, len)) = feature {
        parts.extend(split_credit(
            text[..at].trim_end_matches(['(', '[', ' ']),
            known,
        ));
        text[at + len..].trim_end_matches([')', ']', ' '])
    } else {
        text
    };
    for component in text
        .split(';')
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        let lower = component.to_ascii_lowercase();
        let mut cuts: Vec<_> = COLLABORATION
            .iter()
            .flat_map(|sep| lower.match_indices(sep).map(|(at, _)| (at, at + sep.len())))
            .collect();
        if cuts.is_empty() {
            parts.push(named(component));
            continue;
        }
        cuts.sort_unstable();
        // Resolve every component before splitting an ambiguous conjunction.
        let mut resolved = Vec::new();
        let mut start = 0;
        while start < component.len() {
            let end = cuts
                .iter()
                .map(|(at, _)| *at)
                .filter(|at| *at > start)
                .chain(std::iter::once(component.len()))
                .find(|at| known.contains(&normalize(component[start..*at].trim())));
            let Some(end) = end else {
                break;
            };
            resolved.push(component[start..end].trim());
            start = cuts
                .iter()
                .find(|(at, _)| *at == end)
                .map_or(end, |(_, next)| *next);
        }
        if start == component.len() && resolved.len() > 1 {
            parts.extend(resolved.into_iter().map(named));
        } else {
            parts.push(named(component));
        }
    }
    parts
}

fn annotations(title: &str) -> impl Iterator<Item = &str> {
    let mut remaining = title;
    std::iter::from_fn(move || {
        while let Some(open) = remaining.find(['(', '[']) {
            let closer = if remaining.as_bytes()[open] == b'(' {
                ')'
            } else {
                ']'
            };
            let tail = &remaining[open + 1..];
            if let Some(close) = tail.find(closer) {
                remaining = &tail[close + 1..];
                return Some(&tail[..close]);
            }
            remaining = tail;
        }
        None
    })
    .chain(title.rsplit_once(" - ").map(|(_, suffix)| suffix))
}

fn title_remixer<'a>(body: &'a str, known: &HashSet<String>) -> Option<&'a str> {
    let body = body.trim();
    let lower = body.to_ascii_lowercase();
    if let Some(prefix) = ["remix by ", "remixed by "]
        .into_iter()
        .find(|prefix| lower.starts_with(prefix))
    {
        return Some(body[prefix.len()..].trim()).filter(|name| !name.is_empty());
    }
    let ending = [
        " nite version",
        " night version",
        " extended remix",
        " club remix",
        " radio edit",
        " remix",
        " re-mix",
        " rework",
        " bootleg",
        " flip",
        " refix",
        " dub",
        " mix",
        " version",
        " edit",
    ]
    .into_iter()
    .find(|ending| lower.ends_with(ending))?;
    let name = body[..body.len() - ending.len()].trim();
    let normalized = normalize(name);
    if normalized.is_empty()
        || normalized.split_whitespace().next().is_some_and(|label| {
            [
                "original",
                "radio",
                "album",
                "single",
                "live",
                "remaster",
                "extended",
                "instrumental",
                "club",
                "early",
                "demo",
                "acoustic",
                "remastered",
                "alternate",
                "alternative",
                "preview",
                "vocal",
                "clean",
            ]
            .contains(&label)
        })
    {
        return None;
    }
    if known.contains(&normalized) {
        return Some(name);
    }
    if let Some((artist, _)) = name.split_once("'s ").or_else(|| name.split_once("’s ")) {
        return Some(artist.trim());
    }
    if let Some(artist) = name.strip_suffix("'s").or_else(|| name.strip_suffix("’s")) {
        return Some(artist.trim());
    }
    let lower = name.to_ascii_lowercase();
    let start = COLLABORATION
        .iter()
        .filter_map(|sep| lower.rfind(sep).map(|i| i + sep.len()))
        .max()
        .unwrap_or(0);
    // A named mix can include an edition adjective after its credited artist.
    let prefix = name
        .rmatch_indices(char::is_whitespace)
        .map(|(at, _)| at)
        .take_while(|at| *at > start)
        .find(|at| known.contains(&normalize(name[start..*at].trim())));
    if let Some(at) = prefix {
        return Some(name[..at].trim());
    }
    (!matches!(ending, " version" | " edit" | " mix" | " radio edit")).then_some(name)
}

/// Expand legacy credit text with the names this library can distinguish.
pub fn complete_credits(songs: &[Song], stored: &mut HashMap<i64, Credits>) {
    let known: HashSet<_> = songs
        .iter()
        .flat_map(|song| [&song.artist, &song.album_artist])
        .filter(|text| !text.is_empty())
        .map(String::as_str)
        .chain(
            songs
                .iter()
                .flat_map(|song| annotations(&song.title).filter_map(featured)),
        )
        .chain(stored.values().flat_map(|credit| {
            credit
                .artists
                .iter()
                .chain(&credit.album_artists)
                .chain(&credit.remixers)
                .map(|artist| artist.name.as_str())
        }))
        .map(|name| normalize(name))
        .collect();
    for song in songs {
        let Some(id) = song.id else { continue };
        let credit = stored.entry(id).or_default();
        if credit.display_artist.is_empty() {
            credit.display_artist.clone_from(&song.artist);
        }
        if credit.artists.is_empty() {
            credit.artists = split_credit(&credit.display_artist, &known);
            for name in annotations(&song.title).filter_map(featured) {
                for artist in split_credit(name, &known) {
                    if !credit
                        .artists
                        .iter()
                        .any(|existing| normalize(&existing.name) == normalize(&artist.name))
                    {
                        credit.artists.push(artist);
                    }
                }
            }
        }
        if credit.album_artists.is_empty() {
            credit.album_artists = if song.album_artist.is_empty() {
                credit.artists.clone()
            } else {
                split_credit(&song.album_artist, &known)
            };
        }
        if !credit.remixers_complete
            && credit.remixers.is_empty()
            && let Some(name) = annotations(&song.title)
                .filter_map(|body| title_remixer(body, &known))
                .last()
        {
            credit.remixers = split_credit(name, &known);
        }
        let remixers: HashSet<_> = credit
            .remixers
            .iter()
            .map(|person| normalize(&person.name))
            .collect();
        if credit
            .artists
            .iter()
            .any(|person| !remixers.contains(&normalize(&person.name)))
        {
            credit
                .artists
                .retain(|person| !remixers.contains(&normalize(&person.name)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_titles_recover_explicit_features_and_qualified_remixes() {
        let song = |id, artist: &str, title: &str| Song {
            id: Some(id),
            artist: artist.into(),
            title: title.into(),
            ..Song::default()
        };
        let songs = [
            song(
                1,
                "Maker, Singer & Guest",
                "Track (feat. Voice) (Mixer's Garage Remix) [Preview]",
            ),
            song(2, "Maker", "Track (Producer Vocal Mix)"),
            song(3, "Singer", "Track (Original Club Mix)"),
            song(4, "Guest", "Track (Guest Remix)"),
            song(5, "Producer", "Track (Early Version)"),
        ];
        let mut credits = HashMap::from([(
            4,
            Credits {
                artists: vec![named("As tagged")],
                remixers_complete: true,
                ..Credits::default()
            },
        )]);
        complete_credits(&songs, &mut credits);
        assert_eq!(
            credits[&1].artists,
            [
                named("Maker"),
                named("Singer"),
                named("Guest"),
                named("Voice")
            ]
        );
        assert_eq!(credits[&1].remixers, [named("Mixer")]);
        assert_eq!(credits[&2].remixers, [named("Producer")]);
        assert!(credits[&3].remixers.is_empty());
        assert_eq!(credits[&4].artists, [named("As tagged")]);
        assert!(credits[&4].remixers.is_empty());
        assert!(credits[&5].remixers.is_empty());
    }

    #[test]
    fn keeps_band_names_and_infers_remixers_from_titles() {
        let mut songs = vec![
            Song {
                id: Some(1),
                artist: "Juniper Vale & The Copper Kites".into(),
                ..Song::default()
            },
            Song {
                id: Some(2),
                artist: "Lumen Harbor feat. Guest".into(),
                title: "Signal Garden II (Velvet Comet Nite Version)".into(),
                ..Song::default()
            },
            Song {
                id: Some(3),
                artist: "Maker".into(),
                title: "X (Lumen Harbor Remix)".into(),
                ..Song::default()
            },
            Song {
                id: Some(4),
                artist: "Maker".into(),
                title: "Y (Original Mix)".into(),
                ..Song::default()
            },
        ];
        let mut credits = HashMap::new();
        complete_credits(&songs, &mut credits);
        assert_eq!(
            credits[&1].artists,
            [named("Juniper Vale & The Copper Kites")]
        );
        assert_eq!(credits[&2].artists, [named("Lumen Harbor"), named("Guest")]);
        assert_eq!(credits[&2].remixers, [named("Velvet Comet")]);
        assert_eq!(credits[&3].remixers, [named("Lumen Harbor")]);
        assert!(credits[&4].remixers.is_empty());
        for (id, artist) in [(5, "Juniper Vale"), (6, "The Copper Kites")] {
            songs.push(Song {
                id: Some(id),
                artist: artist.into(),
                ..Song::default()
            });
        }
        credits.clear();
        complete_credits(&songs, &mut credits);
        assert_eq!(
            credits[&1].artists,
            [named("Juniper Vale"), named("The Copper Kites")]
        );
    }
}
