//! Prepared catalog discovery views. Indices are local to the accompanying library snapshot.
use super::{Library, Route, artist_sort_name};
use lw_core::context::PlaybackContext;
use lw_core::discovery::{ArtistCredit, Credits, Lyrics, ReleaseKind, normalize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Default)]
pub struct SongCredits {
    pub display_artist: String,
    pub artists: Vec<usize>,
    pub album_artists: Vec<usize>,
    pub remixers: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Collaborations {
    pub(crate) order: Vec<usize>,
    pub(crate) songs: HashMap<usize, Vec<usize>>,
}

#[derive(Clone, Default)]
pub struct ArtistDiscovery {
    pub search_lead_facts: String,
    pub search_remixes_title: String,
    pub own_releases: Vec<usize>,
    pub added_at: Option<f64>,
    pub on_device_view: Option<Arc<ArtistDiscovery>>,
    pub albums: Vec<usize>,
    pub eps_and_singles: Vec<usize>,
    pub album_parts: Vec<usize>,
    pub appears_on: Vec<usize>,
    pub top_songs: Vec<usize>,
    pub remixes_by: Vec<usize>,
    pub remixes_of: Vec<usize>,
    pub(crate) collaborations: Option<Arc<Collaborations>>,
    pub plays: i64,
    pub last_played: Option<f64>,
    pub seconds: f64,
    pub on_device: usize,
    pub playable_ids: Arc<[i64]>,
    pub on_device_ids: Arc<[i64]>,
    pub cover_album: Option<usize>,
}

impl ArtistDiscovery {
    pub(crate) fn search_facts(&self) -> &str {
        self.search_lead_facts
            .strip_prefix("Artist · ")
            .unwrap_or("")
    }
}

#[derive(Clone, Default)]
pub struct ReleaseDiscovery {
    pub remote_cover_song: Option<(i64, i64)>,
    pub kind: ReleaseKind,
    original_kind: ReleaseKind,
    pub year: Option<i64>,
    pub search_kind: String,
    pub search_year: String,
    pub search_time: String,
    pub genres: Vec<String>,
    pub artists: Vec<usize>,
    pub on_device: usize,
    pub total: usize,
    pub added_at: Option<f64>,
    pub on_device_label: String,
    pub on_device_rows: Vec<usize>,
    pub on_device_ids: Arc<[i64]>,
    pub has_cover: bool,
}

#[derive(Clone, Default)]
pub struct Discovery {
    pub credits: Vec<SongCredits>,
    pub artists: Vec<ArtistDiscovery>,
    pub releases: Vec<ReleaseDiscovery>,
    pub versions: Vec<Arc<[usize]>>,
    pub main_artists: Vec<usize>,
    pub everyone: Vec<usize>,
    pub lyrics_sources: HashMap<i64, &'static str>,
    pub track_to_release: Vec<usize>,
    pub play_counts: Vec<i64>,
    pub song_plays: Vec<i64>,
    on_device: Vec<bool>,
    histories: Vec<(i64, Option<f64>)>,
    search: Arc<search::Index>,
    pub lyrics: HashMap<i64, Arc<Lyrics>>,
    pub find_home: FindHome,
}

impl Discovery {
    pub(crate) fn is_on_device(&self, row: usize) -> bool {
        self.on_device.get(row).copied().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SearchHit {
    Song(usize),
    Release(usize),
    Artist(usize),
    Lyrics {
        row: usize,
        line: usize,
        source: usize,
    },
    List(Route),
}

#[derive(Clone, Default)]
pub struct DiscoverySearch {
    pub top: Option<SearchHit>,
    pub songs: Vec<usize>,
    pub releases: Vec<usize>,
    pub artists: Vec<usize>,
    pub remixes: Vec<usize>,
    pub other_songs: Vec<usize>,
    pub named_releases: Vec<usize>,
    pub song_ids: Arc<[i64]>,
    pub remix_ids: Arc<[i64]>,
    pub other_song_ids: Arc<[i64]>,
    pub all_song_ids: Arc<[i64]>,
    pub lyrics: Vec<SearchHit>,
    pub(crate) lyric_sources: HashMap<usize, Arc<Lyrics>>,
    pub lists: Vec<Route>,
    pub artist_intent: Option<usize>,
    pub typo: bool,
    pub top_caption: String,
    pub empty_facts: String,
    pub name_marks: HashMap<SearchHit, Box<[pxui::TextSpan]>>,
    pub(crate) songs_caption: String,
    pub(crate) named_caption: String,
    pub(crate) song_detail: HashMap<usize, String>,
    pub(crate) group_counts: [String; 7],
    pub(crate) group_more: [String; 7],
}

impl crate::browse::FindGroup {
    pub(crate) fn len(self, search: &DiscoverySearch) -> usize {
        match self {
            Self::Artists => search.artists.len(),
            Self::Releases => search.releases.len(),
            Self::Songs => search.songs.len(),
            Self::Remixes => search.remixes.len(),
            Self::Lyrics => search.lyrics.len(),
            Self::OtherSongs => search.other_songs.len(),
            Self::Lists => search.lists.len(),
        }
    }
}

/// Visible song and server pairs, in the order the cover worker should fetch them.
pub type CoverPriority = [Option<(i64, i64)>; 24];

pub(super) struct TrackFacts {
    pub credit: Credits,
    pub added: f64,
    pub on_device: bool,
}

fn unique(indices: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let mut seen = HashSet::new();
    indices
        .into_iter()
        .filter(|index| seen.insert(*index))
        .collect()
}

fn credit_names(credits: &Credits) -> impl Iterator<Item = &ArtistCredit> {
    credits
        .artists
        .iter()
        .chain(&credits.album_artists)
        .chain(&credits.remixers)
}

fn person_key(name: &str) -> String {
    // Credit identity is case-insensitive, but distinct names can share a search key.
    name.trim().to_lowercase()
}

fn kind(
    rows: &[usize],
    facts: &[TrackFacts],
    library: &Library,
    count: usize,
) -> (ReleaseKind, ReleaseKind) {
    use ReleaseKind::*;
    let has = |kind| {
        rows.iter()
            .any(|row| facts[*row].credit.release_types.contains(&kind))
    };
    let compilation = rows
        .first()
        .is_some_and(|row| various(library.row(*row).album_artist));
    let last = rows
        .iter()
        .filter_map(|row| library.row(*row).track_number)
        .max()
        .unwrap_or(0);
    if compilation || has(Compilation) {
        return (Compilation, Compilation);
    }
    if has(Part) {
        return (Part, Part);
    }
    let tag = [Soundtrack, Live, Remix, Album, Ep, Single, Other]
        .into_iter()
        .find(|tag| has(*tag));
    if count > rows.len()
        || (rows.len() <= 3 && (has(Album) || !has(Single) && last > rows.len().max(3) as i64))
    {
        return (Part, tag.unwrap_or(Part));
    }
    let kind = tag.unwrap_or_else(|| {
        let seconds: f64 = rows
            .iter()
            .filter_map(|row| library.row(*row).seconds)
            .sum();
        match rows.len() {
            0..=3 => Single,
            4..=6 if seconds < 1800.0 => Ep,
            _ => Album,
        }
    });
    (kind, kind)
}

fn various(name: &str) -> bool {
    name.eq_ignore_ascii_case("Various Artists")
}

fn work_title(title: &str) -> String {
    fn edition(text: &str) -> bool {
        let text = text.trim().to_ascii_lowercase();
        [
            "feat",
            "ft",
            "with",
            "remaster",
            "explicit",
            "clean",
            "radio edit",
            "single version",
            "album version",
            "original mix",
            "original version",
            "bonus",
        ]
        .iter()
        .any(|prefix| text.starts_with(prefix))
            || text.split_once(' ').is_some_and(|(year, tag)| {
                year.len() == 4
                    && year.bytes().all(|b| b.is_ascii_digit())
                    && tag.starts_with("remaster")
            })
    }
    let mut rest = title;
    let mut out = String::new();
    while let Some(open) = rest.find(['(', '[']) {
        let close = if rest.as_bytes()[open] == b'(' {
            ')'
        } else {
            ']'
        };
        let Some(end) = rest[open + 1..].find(close).map(|pos| open + 1 + pos) else {
            break;
        };
        if edition(&rest[open + 1..end]) {
            out.push_str(&rest[..open]);
        } else {
            out.push_str(&rest[..=end]);
        }
        rest = &rest[end + 1..];
    }
    out.push_str(
        rest.rsplit_once(" - ")
            .filter(|(_, suffix)| edition(suffix))
            .map_or(rest, |(base, _)| base),
    );
    normalize(&out)
}

impl Discovery {
    pub(super) fn history_matches(&self, records: &[(i64, Option<f64>)]) -> bool {
        self.histories == records
    }
}

impl Library {
    pub(super) fn prepare_discovery(
        &mut self,
        facts: Vec<TrackFacts>,
        lyrics: HashMap<i64, Arc<Lyrics>>,
        mut history: impl FnMut(i64) -> (i64, Option<f64>),
    ) {
        let mut people = HashMap::new();
        for name in facts
            .iter()
            .flat_map(|track| credit_names(&track.credit).map(|artist| &artist.name))
        {
            people
                .entry(person_key(name))
                .or_insert_with(|| name.clone());
        }
        let mut names: Vec<_> = people.into_iter().collect();
        names.sort_by_cached_key(|(key, name)| (normalize(artist_sort_name(name)), key.clone()));
        let indices: HashMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(index, (key, _))| (key.as_str(), index))
            .collect();
        let ids = |artists: &[ArtistCredit]| {
            unique(
                artists
                    .iter()
                    .map(|artist| indices[person_key(&artist.name).as_str()]),
            )
        };
        let mut discovery = Discovery {
            credits: facts
                .iter()
                .map(|track| SongCredits {
                    display_artist: crate::clip(&track.credit.display_artist).to_owned(),
                    artists: ids(&track.credit.artists),
                    album_artists: ids(&track.credit.album_artists),
                    remixers: ids(&track.credit.remixers),
                })
                .collect(),
            track_to_release: self
                .byline_routes
                .iter()
                .map(|route| match route[1] {
                    Route::Album(album) => album,
                    _ => unreachable!(),
                })
                .collect(),
            on_device: facts.iter().map(|track| track.on_device).collect(),
            lyrics,
            ..Discovery::default()
        };
        discovery.releases =
            self.albums
                .iter()
                .map(|album| {
                    let total = album
                        .rows
                        .iter()
                        .filter_map(|row| facts[*row].credit.release_track_count)
                        .max()
                        .unwrap_or(0)
                        .max(album.rows.len());
                    let on_device_rows = album
                        .rows
                        .iter()
                        .copied()
                        .filter(|row| facts[*row].on_device)
                        .collect::<Vec<_>>();
                    let on_device = on_device_rows.len();
                    let (kind, original_kind) = kind(&album.rows, &facts, self, total);
                    let search_kind = if kind == ReleaseKind::Single && total == 1 {
                        kind.label().to_owned()
                    } else {
                        format!("{} · {}", kind.label(), super::songs(total))
                    };
                    let seconds: f64 = album
                        .rows
                        .iter()
                        .filter_map(|&row| self.row(row).seconds)
                        .sum();
                    let search_time = if seconds > 0.0 {
                        format!("{} min", (seconds / 60.0).round() as u64)
                    } else {
                        String::new()
                    };
                    let year = album
                        .rows
                        .iter()
                        .find_map(|&row| self.row(row).release_year);
                    ReleaseDiscovery {
                        kind,
                        original_kind,
                        search_kind,
                        search_year: year.map_or_else(String::new, |year| year.to_string()),
                        search_time,
                        genres: album
                            .rows
                            .iter()
                            .flat_map(|row| facts[*row].credit.genres.iter())
                            .map(|name| normalize(name))
                            .filter(|name| !name.is_empty())
                            .collect::<std::collections::BTreeSet<_>>()
                            .into_iter()
                            .collect(),
                        year,
                        artists: unique(
                            album.rows.iter().flat_map(|row| {
                                discovery.credits[*row].album_artists.iter().copied()
                            }),
                        ),
                        on_device,
                        total,
                        added_at: album
                            .rows
                            .iter()
                            .map(|row| facts[*row].added)
                            .filter(|time| time.is_finite())
                            .max_by(f64::total_cmp),
                        on_device_label: if on_device == total {
                            "On this device".into()
                        } else {
                            format!("{on_device} of {total} on device")
                        },
                        on_device_ids: on_device_rows.iter().map(|row| self.row(*row).id).collect(),
                        on_device_rows,
                        has_cover: album.artwork_row.is_some(),
                        remote_cover_song: None,
                    }
                })
                .collect();
        let mut groups = vec![Vec::new(); names.len()];
        for (row, credit) in discovery.credits.iter().enumerate() {
            for person in unique(credit.artists.iter().chain(&credit.remixers).copied()) {
                groups[person].push(row);
            }
            if let Some(person) = credit.artists.first() {
                self.byline_routes[row][0] = Route::Artist(*person);
            }
        }
        let only_album_credit: Vec<_> = groups.iter().map(Vec::is_empty).collect();
        for (album, release) in discovery.releases.iter().enumerate() {
            for person in &release.artists {
                if only_album_credit[*person] {
                    groups[*person].extend_from_slice(&self.albums[album].rows);
                }
            }
        }
        self.artists = names
            .into_iter()
            .zip(groups)
            .map(|((_, name), mut rows)| {
                rows.sort_unstable_by_key(|row| self.rows[*row].id);
                self.make_collection(&name, "Artist", rows, PlaybackContext::Artist(name.clone()))
            })
            .collect();
        discovery.everyone = (0..self.artists.len())
            .filter(|person| !various(&self.artists[*person].title))
            .collect();
        let main: HashSet<_> = discovery
            .releases
            .iter()
            .flat_map(|release| release.artists.iter().copied())
            .collect();
        discovery.main_artists = discovery
            .everyone
            .iter()
            .copied()
            .filter(|index| main.contains(index))
            .collect();
        let mut works = HashMap::new();
        for (row, credit) in discovery.credits.iter().enumerate() {
            let data = self.row(row);
            let kind = discovery.releases[discovery.track_to_release[row]].original_kind;
            let edition = match kind {
                ReleaseKind::Live => Some(ReleaseKind::Live),
                ReleaseKind::Remix if credit.remixers.is_empty() => Some(ReleaseKind::Remix),
                _ => None,
            };
            let key = (
                credit.artists.first().copied(),
                work_title(data.title),
                credit.remixers.as_slice(),
                edition,
            );
            works.entry(key).or_insert_with(Vec::new).push(row);
        }
        discovery.versions = vec![Arc::from([]); facts.len()];
        for mut rows in works.into_values() {
            rows.sort_by_cached_key(|row| {
                let album = discovery.track_to_release[*row];
                // Missing tracks affect the label, while the declared kind still identifies the original.
                let rank = match discovery.releases[album].original_kind {
                    ReleaseKind::Album => 0,
                    ReleaseKind::Ep | ReleaseKind::Part => 1,
                    ReleaseKind::Compilation => 3,
                    _ => 2,
                };
                (
                    rank,
                    self.row(*row)
                        .release_year
                        .filter(|year| *year != 0)
                        .unwrap_or(i64::MAX),
                    self.row(*row).id,
                )
            });
            let shared: Arc<[usize]> = rows.into();
            for row in &*shared {
                discovery.versions[*row] = shared.clone();
            }
        }
        discovery.histories = self.rows.iter().map(|row| history(row.id)).collect();
        discovery.calculate_artists(self);
        discovery.search = Arc::new(search::Index::new(self, &discovery));
        discovery.find_home = FindHome::prepare(self, &discovery);
        self.discovery = Arc::new(discovery);
    }

    pub(super) fn prepare_discovery_history(&mut self, records: Vec<(i64, Option<f64>)>) {
        let mut discovery = std::mem::take(&mut self.discovery);
        let data = Arc::make_mut(&mut discovery);
        data.histories = records;
        data.calculate_artists(self);
        data.find_home = FindHome::prepare(self, data);
        self.discovery = discovery;
    }
}

mod artists;
mod find_home;
pub use find_home::{FindCell, FindHome};
mod search;

#[cfg(test)]
mod tests {
    use super::*;
    use lw_core::Song;

    #[test]
    fn missing_tracks_preserve_the_original_release_order() {
        let songs = [
            (3, "Promo", 2000),
            (2, "Edition B", 2002),
            (1, "Edition A", 2002),
        ]
        .into_iter()
        .map(|(id, album, year)| Song {
            id: Some(id),
            title: "A song".into(),
            artist: "Maker".into(),
            album: album.into(),
            release_year: Some(year),
            ..Song::default()
        })
        .collect();
        let credit = |kind, count| Credits {
            release_types: vec![kind],
            release_track_count: Some(count),
            ..Credits::default()
        };
        let library = Library::with_discovery(
            songs,
            &[],
            HashMap::from([
                (1, credit(ReleaseKind::Album, 8)),
                (2, credit(ReleaseKind::Album, 8)),
                (3, credit(ReleaseKind::Ep, 4)),
            ]),
            HashMap::new(),
            None,
            |_| (0, None),
        );
        assert!(
            library
                .discovery
                .releases
                .iter()
                .all(|release| release.kind == ReleaseKind::Part)
        );
        assert_eq!(
            library.discovery.versions[0]
                .iter()
                .map(|row| library.row(*row).id)
                .collect::<Vec<_>>(),
            [1, 2, 3]
        );
    }

    #[test]
    fn an_explicit_album_part_keeps_its_kind_when_the_first_track_is_present() {
        let song = Song {
            id: Some(1),
            album: "Example Album".into(),
            track_number: Some(1),
            ..Song::default()
        };
        let credits = Credits {
            release_types: vec![ReleaseKind::Part],
            ..Credits::default()
        };
        let library = Library::with_discovery(
            vec![song],
            &[],
            HashMap::from([(1, credits)]),
            HashMap::new(),
            None,
            |_| (0, None),
        );
        assert_eq!(library.discovery.releases[0].kind, ReleaseKind::Part);
    }

    #[test]
    fn matching_titles_do_not_merge_live_recordings_or_credited_remixes() {
        let songs = ["Original", "Reissue", "Live", "Club"]
            .into_iter()
            .enumerate()
            .map(|(i, album)| Song {
                id: Some(i as i64 + 1),
                title: "A made-up song".into(),
                artist: "Maker".into(),
                album: album.into(),
                ..Song::default()
            })
            .collect();
        let credits = HashMap::from([
            (
                3,
                Credits {
                    release_types: vec![ReleaseKind::Live],
                    ..Credits::default()
                },
            ),
            (
                4,
                Credits {
                    remixers: vec![ArtistCredit {
                        id: None,
                        name: "Friend".into(),
                    }],
                    ..Credits::default()
                },
            ),
        ]);
        let library =
            Library::with_discovery(songs, &[], credits, HashMap::new(), None, |_| (0, None));
        assert_eq!(library.discovery.versions[0].len(), 2);
        assert_eq!(library.discovery.versions[2].as_ref(), [2]);
        assert_eq!(library.discovery.versions[3].as_ref(), [3]);
    }
}
