//! Preserve the tag's credit punctuation when every name can be linked without overlaps.
use super::{Library, Route};
use std::ops::Range;

pub(crate) struct CreditLine {
    text: String,
    runs: Vec<(Range<usize>, Option<usize>)>,
    /// Where the credit ends: an album's line goes on with its year.
    end: usize,
    artists_end: usize,
}

impl CreditLine {
    pub fn runs(&self) -> impl Iterator<Item = (&str, Option<usize>)> {
        self.runs
            .iter()
            .map(|(range, artist)| (&self.text[range.clone()], *artist))
    }

    /// The whole line, an album's year included.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn credit(&self) -> &str {
        &self.text[..self.end]
    }

    pub fn main_credit(&self) -> &str {
        &self.text[..self.artists_end]
    }

    /// Each artist's bytes in the line, in reading order.
    pub fn links(&self) -> impl Iterator<Item = (Range<usize>, usize)> {
        self.runs
            .iter()
            .filter_map(|(range, artist)| Some((range.clone(), (*artist)?)))
    }

    /// An album's credit, then its first song's year.
    pub(super) fn album(library: &Library, album: usize) -> Self {
        let group = &library.albums[album];
        let credit = match &*group.context {
            lw_core::context::PlaybackContext::Album { artist, .. } => crate::clip(artist),
            _ => "",
        };
        let names = |artist: usize| library.artists[artist].title.as_str();
        // before discovery the whole credit is one artist, most often a song's own
        let whole = || {
            group
                .rows
                .iter()
                .find(|&&row| library.row(row).artist == credit)
                .and_then(|&row| match library.byline_routes[row][0] {
                    Route::Artist(artist) => Some(artist),
                    _ => None,
                })
                .or_else(|| library.artists.iter().position(|a| a.title == credit))
        };
        let mut line = match library.discovery.releases.get(album) {
            Some(release) => Self::new(credit, &release.artists, &[], names),
            None => Self::new(credit, whole().as_slice(), &[], names),
        };
        if let Some(year) = group
            .rows
            .first()
            .and_then(|&row| library.row(row).release_year)
        {
            line.push(&format!(" · {year}"), None);
        }
        line
    }

    pub(super) fn prepare(library: &Library, song: usize) -> Self {
        let row = library.row(song);
        let credits = library.discovery.credits.get(song);
        let names = |artist: usize| library.artists[artist].title.as_str();
        let fallback = match library.byline_routes[song][0] {
            Route::Artist(artist) => Some(artist),
            _ => None,
        };
        let artists = credits.map_or(fallback.as_slice(), |data| data.artists.as_slice());
        let credit = credits
            .filter(|c| !c.display_artist.is_empty())
            .map_or(row.artist, |c| c.display_artist.as_str());
        let mix = credits.map_or(&[][..], |data| &data.remixers);
        Self::new(credit, artists, mix, names)
    }

    fn new<'a>(
        credit: &str,
        artists: &[usize],
        remixers: &[usize],
        name: impl Fn(usize) -> &'a str,
    ) -> Self {
        let mut line = Self {
            text: String::new(),
            runs: Vec::new(),
            end: 0,
            artists_end: 0,
        };
        let mut by_length = artists.to_vec();
        by_length.sort_by_key(|&artist| std::cmp::Reverse(name(artist).len()));
        let mut found: Vec<(Range<usize>, usize)> = Vec::new();
        for artist in by_length {
            let who = name(artist);
            let hit = credit.char_indices().find_map(|(start, _)| {
                let end = start + who.len();
                let value = credit.get(start..end)?;
                if value.eq_ignore_ascii_case(who)
                    && !who.is_empty()
                    && found
                        .iter()
                        .all(|(range, _)| start >= range.end || end <= range.start)
                {
                    Some(start..end)
                } else {
                    None
                }
            });
            if let Some(range) = hit {
                found.push((range, artist));
            } else {
                break;
            }
        }
        if found.len() == artists.len() {
            found.sort_by_key(|(range, _)| range.start);
            let mut end = 0;
            for (range, artist) in found {
                line.push(&credit[end..range.start], None);
                end = range.end;
                line.push(&credit[range], Some(artist));
            }
            line.push(&credit[end..], None);
        } else if let [artist] = artists {
            line.push(
                if credit.is_empty() {
                    name(*artist)
                } else {
                    credit
                },
                Some(*artist),
            );
        } else {
            for (at, &artist) in artists.iter().enumerate() {
                if at > 0 {
                    line.push(if at + 1 == artists.len() { " & " } else { ", " }, None);
                }
                line.push(name(artist), Some(artist));
            }
        }
        line.artists_end = line.text.len();
        let mut mix = remixers
            .iter()
            .copied()
            .filter(|artist| !artists.contains(artist))
            .peekable();
        if mix.peek().is_some() {
            line.push(
                if line.text.is_empty() {
                    "Remix by "
                } else {
                    ", remix by "
                },
                None,
            );
        }
        while let Some(artist) = mix.next() {
            line.push(name(artist), Some(artist));
            if mix.peek().is_some() {
                line.push(", ", None);
            }
        }
        line.end = line.text.len();
        line
    }

    fn push(&mut self, text: &str, artist: Option<usize>) {
        if !text.is_empty() {
            let start = self.text.len();
            self.text.push_str(text);
            self.runs.push((start..self.text.len(), artist));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_album_line_links_its_artist_before_the_year() {
        let library = Library::new(vec![lw_core::Song {
            id: Some(1),
            artist: "Björk".into(),
            album: "Homogenic".into(),
            release_year: Some(1997),
            ..Default::default()
        }]);
        let line = CreditLine::album(&library, 0);
        assert_eq!((line.text(), line.credit()), ("Björk · 1997", "Björk"));
        assert_eq!(line.links().collect::<Vec<_>>(), [(0.."Björk".len(), 0)]);
    }

    #[test]
    fn original_order_punctuation_and_remix_credit_are_preserved() {
        let names = ["The Bee", "Bee", "Cédar"];
        let line = CreditLine::new("THE BEE feat. Bee", &[1, 0], &[2, 1], |i| names[i]);
        assert_eq!(line.main_credit(), "THE BEE feat. Bee");
        assert_eq!(
            line.runs().collect::<Vec<_>>(),
            [
                ("THE BEE", Some(0)),
                (" feat. ", None),
                ("Bee", Some(1)),
                (", remix by ", None),
                ("Cédar", Some(2)),
            ]
        );
    }
}
