//! Text and ordering for the artist index, prepared with the catalog.
use super::Library;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtistSort {
    #[default]
    Name,
    Releases,
    Songs,
    Remixes,
    Plays,
    Added,
}

impl ArtistSort {
    pub(crate) const ALL: [Self; 6] = [
        Self::Name,
        Self::Releases,
        Self::Songs,
        Self::Remixes,
        Self::Plays,
        Self::Added,
    ];
}

pub(crate) const LETTERS: [&str; 27] = [
    "#", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R",
    "S", "T", "U", "V", "W", "X", "Y", "Z",
];

pub struct ArtistIndexRow {
    pub name_key: String,
    pub go_to: String,
    pub letter: usize,
    pub initials: String,
    pub titles: String,
    pub numbers: [String; 4],
    pub facts: String,
    pub played_note: String,
    pub added_note: String,
    pub added: String,
    pub cover_row: Option<usize>,
}

pub(crate) struct Order {
    pub positions: Vec<usize>,
    pub first: [Option<usize>; 27],
}

impl Order {
    fn new(positions: Vec<usize>, rows: &[ArtistIndexRow]) -> Self {
        let mut first = [None; 27];
        for (index, &artist) in positions.iter().enumerate() {
            first[rows[artist].letter].get_or_insert(index);
        }
        Self { positions, first }
    }
}

pub struct ArtistIndex {
    pub rows: Vec<ArtistIndexRow>,
    pub main: Vec<bool>,
    pub(crate) counts: [usize; 2],
    order: [[[Order; 2]; 2]; 6],
}

impl ArtistIndex {
    pub fn order(&self, sort: ArtistSort, ascending: bool) -> &[usize] {
        &self.scope(sort, ascending, true).positions
    }

    pub(crate) fn scope(&self, sort: ArtistSort, ascending: bool, all: bool) -> &Order {
        &self.order[sort as usize][usize::from(!ascending)][usize::from(all)]
    }

    pub(super) fn prepare(library: &Library) -> Self {
        let discovered = library.discovery.artists.len() == library.artists.len();
        let mut main = vec![!discovered; library.artists.len()];
        for &artist in &library.discovery.main_artists {
            main[artist] = true;
        }
        let mut counts = Vec::with_capacity(main.len());
        let mut sort_keys = Vec::with_capacity(main.len());
        let rows: Vec<_> = library
            .artists
            .iter()
            .enumerate()
            .map(|(index, artist)| {
                let discovery = library.discovery.artists.get(index);
                let albums = &library.artist_albums[index];
                let own = discovery.map_or(albums.len(), |data| data.own_releases.len());
                let songs = discovery.map_or(artist.rows.len(), |data| data.top_songs.len());
                let remixes = discovery.map_or(0, |data| data.remixes_by.len());
                let plays = discovery.map_or(0, |data| data.plays.max(0) as usize);
                let added = discovery.and_then(|data| data.added_at);
                let mut releases: Vec<_> = discovery.map_or_else(
                    || albums.clone(),
                    |data| {
                        data.albums
                            .iter()
                            .chain(&data.eps_and_singles)
                            .copied()
                            .collect()
                    },
                );
                releases.sort_by_key(|album| std::cmp::Reverse(library.albums[*album].rows.len()));
                let guest = releases.is_empty();
                if guest {
                    releases = discovery.map_or_else(Vec::new, |data| data.appears_on.clone());
                }
                let mut titles = Vec::new();
                for id in releases.into_iter().take(if guest { 5 } else { 8 }) {
                    let title = library.albums[id].title.as_str();
                    if !titles.contains(&title) {
                        titles.push(title);
                    }
                }
                let titles = if guest && !titles.is_empty() {
                    format!("on {}", titles.join(", "))
                } else {
                    titles.join(", ")
                };
                let name_key = lw_core::discovery::normalize(&artist.title);
                let sort_key = lw_core::discovery::alphabetical_key(&artist.title);
                let letter = sort_key
                    .as_bytes()
                    .first()
                    .filter(|c| c.is_ascii_lowercase())
                    .map_or(0, |c| usize::from(c - b'a') + 1);
                sort_keys.push(sort_key);
                let initials = initials(&artist.title);
                let mut facts = Vec::with_capacity(3);
                if own > 0 {
                    let suffix = if own == 1 { "release" } else { "releases" };
                    facts.push(format!("{} {suffix}", own));
                }
                if songs != 0 {
                    let prefix = if own == 0 { "Guest on " } else { "" };
                    let suffix = if songs == 1 { "song" } else { "songs" };
                    facts.push(format!("{prefix}{songs} {suffix}"));
                }
                if remixes != 0 {
                    let suffix = if remixes == 1 { "remix" } else { "remixes" };
                    facts.push(format!("{remixes} {suffix}"));
                }
                let numbers = [own, songs, remixes, plays];
                counts.push((numbers, added));
                let cover_row = match discovery {
                    Some(data) => data
                        .cover_album
                        .and_then(|album| library.albums[album].artwork_row),
                    None => artist
                        .artwork_row
                        .filter(|&row| library.row(row).cover_art_path.is_some()),
                };
                ArtistIndexRow {
                    name_key,
                    go_to: format!("Go to {}", artist.title),
                    letter,
                    initials,
                    titles,
                    numbers: numbers.map(|n| if n == 0 { String::new() } else { n.to_string() }),
                    facts: facts.join(" · "),
                    played_note: if plays == 0 {
                        String::new()
                    } else if plays == 1 {
                        "1 play".to_owned()
                    } else {
                        format!("{plays} plays")
                    },
                    added_note: added
                        .map_or_else(String::new, |date| format!("Added {}", added_label(date))),
                    added: added.map_or_else(String::new, added_label),
                    cover_row,
                }
            })
            .collect();
        let mut names = if discovered {
            library.discovery.everyone.clone()
        } else {
            (0..rows.len()).collect()
        };
        names.sort_by(|&a, &b| {
            sort_keys[a]
                .encode_utf16()
                .cmp(sort_keys[b].encode_utf16())
                .then_with(|| a.cmp(&b))
        });
        let scope_counts = [names.iter().filter(|&&id| main[id]).count(), names.len()];
        let order = std::array::from_fn(|sort| {
            std::array::from_fn(|direction| {
                let mut order = names.clone();
                if sort == 0 {
                    if direction == 1 {
                        order.reverse();
                    }
                } else {
                    order.sort_by(|&a, &b| {
                        let cmp = if sort == ArtistSort::Added as usize {
                            counts[a]
                                .1
                                .partial_cmp(&counts[b].1)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        } else {
                            counts[a].0[sort - 1].cmp(&counts[b].0[sort - 1])
                        };
                        if direction == 1 { cmp.reverse() } else { cmp }
                    });
                }
                let main_order = order.iter().copied().filter(|&id| main[id]).collect();
                [Order::new(main_order, &rows), Order::new(order, &rows)]
            })
        });
        Self {
            rows,
            main,
            counts: scope_counts,
            order,
        }
    }
}

fn initials(name: &str) -> String {
    let words = name
        .split(|c: char| c.is_whitespace() || "-–—_/.,:;()[]\"“”'’!?&+".contains(c))
        .filter(|word| !word.is_empty());
    let initial_letters = |words: &mut dyn Iterator<Item = &str>| -> String {
        words
            .take(2)
            .filter_map(|word| word.chars().next())
            .flat_map(char::to_uppercase)
            .collect()
    };
    let mut initials = initial_letters(&mut words.clone().filter(|word| {
        !["the", "a", "an", "of", "and"]
            .iter()
            .any(|small| word.eq_ignore_ascii_case(small))
    }));
    if initials.is_empty() {
        initials = initial_letters(&mut words.clone());
    }
    if initials.is_empty() {
        initials.push('–');
    }
    initials
}

// The library stores Foundation dates, in seconds since January 1, 2001.
fn added_label(seconds: f64) -> String {
    let day = (seconds / 86_400.0).floor();
    if !(-730_000.0..=730_000.0).contains(&day) {
        return String::new();
    }
    // Convert days to a Gregorian month and day. March is the first month of each era.
    let z = day as i64 + 730_791;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = [
        "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb",
    ][mp as usize];
    format!("{d} {month}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artist_order_keeps_punctuation_and_folds_accents_without_affecting_search() {
        let titles = ["A-Trak", "A$AP Rocky", "A$AP Ferg", "The Álpha", "A$AP Mob"];
        let library = Library::new(
            titles
                .into_iter()
                .enumerate()
                .map(|(i, title)| lw_core::Song {
                    id: Some(i as i64),
                    artist: title.into(),
                    album: title.into(),
                    ..Default::default()
                })
                .collect(),
        );
        let index = ArtistIndex::prepare(&library);
        let order: Vec<_> = index
            .order(ArtistSort::Name, true)
            .iter()
            .map(|&id| library.artists[id].title.as_str())
            .collect();
        assert_eq!(
            order,
            ["A$AP Ferg", "A$AP Mob", "A$AP Rocky", "A-Trak", "The Álpha"]
        );
        assert_eq!(
            index.rows[index.order(ArtistSort::Name, true)[0]].name_key,
            "asap ferg"
        );
    }

    #[test]
    fn artist_orders_prepare_scope_and_letter_offsets_together() {
        let mut library = Library::new(
            ["Alpha", "Beta", "Zulu"]
                .into_iter()
                .enumerate()
                .map(|(i, name)| lw_core::Song {
                    id: Some(i as i64),
                    artist: name.into(),
                    album: name.into(),
                    ..Default::default()
                })
                .collect(),
        );
        let alpha = library
            .artists
            .iter()
            .position(|a| a.title == "Alpha")
            .unwrap();
        let zulu = library
            .artists
            .iter()
            .position(|a| a.title == "Zulu")
            .unwrap();
        std::sync::Arc::get_mut(&mut library.discovery)
            .unwrap()
            .main_artists = vec![alpha, zulu];
        let index = ArtistIndex::prepare(&library);
        assert_eq!(index.counts, [2, 3]);
        for sort in ArtistSort::ALL {
            for ascending in [true, false] {
                let scoped = index.scope(sort, ascending, false);
                let everyone = index.order(sort, ascending);
                assert!(
                    scoped
                        .positions
                        .iter()
                        .copied()
                        .eq(everyone.iter().copied().filter(|&id| index.main[id]))
                );
                assert!(scoped.first[2].is_none());
                for (offset, &id) in scoped.positions.iter().enumerate() {
                    assert_eq!(scoped.first[index.rows[id].letter], Some(offset));
                }
            }
        }
    }

    #[test]
    fn displays_foundation_dates_including_leap_day() {
        assert_eq!(added_label(0.0), "1 Jan");
        assert_eq!(added_label(-86_400.0), "31 Dec");
        assert_eq!(added_label(-86_400.0 * 307.0), "29 Feb");
        assert!(added_label(f64::NAN).is_empty());
    }
}
