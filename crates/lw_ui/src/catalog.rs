//! Owned once by the library worker; frame construction only borrows these labels and orders.
//! Prepare adoption remaps against the displayed page before publication; UI repair only indexes
//! their fixed route/occurrence arrays. Byline routes are prepared by song ID with the label arena.
use lw_core::context::PlaybackContext;
use lw_core::{
    FileAvailability, FileState, Song,
    discovery::{Credits, Lyrics, complete_credits},
};
pub(crate) mod artist_index;
pub(crate) mod credit_line;
mod discovery;
pub use artist_index::{ArtistIndex as ArtistTable, ArtistIndexRow as ArtistRow, ArtistSort};
mod remap;
pub use discovery::*;
mod song_table;
pub use remap::Remap;
pub use song_table::{Column as SongColumn, SongTable};
use std::collections::{BTreeMap, HashMap};
use std::ops::{Deref, Range};
use std::sync::Arc;

/// The table text styles the catalog worker measures with (`Catalog::prepare_tables`): each `Label` is defined once here and resolved
/// on the UI thread (`resolve`, at setup), then moved to the worker, so its widths match what the UI draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableStyles {
    /// Column headings: 12 points, medium.
    pub heading: pxui::TextStyle,
    /// Titles, artists and albums: 14 points, regular.
    pub body: pxui::TextStyle,
    /// The playing row's titles: 14 points, medium.
    pub body_medium: pxui::TextStyle,
    /// Counts, formats and times: the mono face at 12 points.
    pub mono: pxui::TextStyle,
    /// Track numbers in the UI face: 13 points, tabular.
    pub number: pxui::TextStyle,
    /// Track numbers in the mono face: 13 points.
    pub mono_number: pxui::TextStyle,
}

impl TableStyles {
    pub const HEADING: pxui::Label = pxui::Label::BODY.size(12.0).weight(500);
    pub const BODY: pxui::Label = pxui::Label::BODY;
    pub const BODY_MEDIUM: pxui::Label = pxui::Label::BODY.weight(500);
    pub const MONO: pxui::Label = pxui::Label::BODY.font(1).size(12.0);
    pub const NUMBER: pxui::Label = pxui::Label::MONO.size(13.0);
    pub const MONO_NUMBER: pxui::Label = pxui::Label::BODY.font(1).size(13.0);

    /// The styles resolved against `ui`'s theme; on the UI thread.
    pub fn resolve(ui: &pxui::Ui) -> Self {
        Self {
            heading: ui.resolve(&Self::HEADING),
            body: ui.resolve(&Self::BODY),
            body_medium: ui.resolve(&Self::BODY_MEDIUM),
            mono: ui.resolve(&Self::MONO),
            number: ui.resolve(&Self::NUMBER),
            mono_number: ui.resolve(&Self::MONO_NUMBER),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Route {
    #[default]
    Songs,
    Albums,
    Artists,
    Find,
    Files,
    Lists,
    Album(usize),
    Artist(usize),
    Collection(usize),
}

#[derive(Clone, Copy)]
pub struct Row<'a> {
    pub id: i64,
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub album_artist: &'a str,
    pub format: &'a str,
    pub(crate) table_format: &'a str,
    pub track_number: Option<i64>,
    pub track_label: &'a str,
    pub source_id: Option<i64>,
    pub availability: Option<FileAvailability>,
    pub pinned: bool,
    pub actions_label: &'a str,
    /// Swift's compact second line, "Artist · Album".
    pub subtitle: &'a str,
    /// A compact album row's size and where the file is, when the album already gives its credit.
    pub file_detail: &'a str,
    pub duration: &'a str,
    pub seconds: Option<f64>,
    pub release_year: Option<i64>,
    pub year_label: &'a str,
    pub has_format: bool,
    pub cover_art_path: Option<&'a str>,
    pub cover_art_id: usize,
    pub favorite: bool,
    pub state: FileState,
    /// Its source needs reconnecting (Swift's "blocked" state: a reachable copy is not on this device).
    pub blocked: bool,
}
impl Row<'_> {
    /// Whether the song's file is worth a mark on a phone, where no heading explains one: on its way, failed or out of reach.
    pub(crate) fn marked(&self) -> bool {
        self.blocked || matches!(self.state, FileState::CopyPending | FileState::Failed)
    }
}

#[derive(Clone)]
struct StoredRow {
    id: i64,
    labels: [Range<usize>; 12],
    favorite: bool,
    track_number: Option<i64>,
    source_id: Option<i64>,
    availability: Option<FileAvailability>,
    pinned: bool,
    state: FileState,
    blocked: bool,
    seconds: Option<f64>,
    release_year: Option<i64>,
    has_format: bool,
    cover_art: usize,
    file_size: u64,
    bitrate_kbps: Option<u64>,
}

/// One source of the current account as the sidebar shows it; the count is Swift's `totalPaths`.
#[derive(Clone)]
pub struct SourceRow {
    /// The source's root path id (its menu target).
    pub root: i64,
    pub location: crate::files::Location,
    pub name: String,
    pub count: String,
    pub reconnect: bool,
}

#[derive(Clone)]
pub struct AlbumFolder {
    /// "iCloud Drive / Halden Marsh/Field Recordings 04".
    pub label: String,
    pub location: crate::files::Location,
}

#[derive(Clone)]
pub struct Collection {
    pub key: u64,
    pub title: String,
    pub subtitle: String,
    pub count: String,
    /// Swift's album/artist detail line, prepared with the collection; empty elsewhere.
    pub summary: String,
    /// Albums: the source folder of the first track, prepared on the library worker.
    pub folder: Option<AlbumFolder>,
    pub rows: Vec<usize>,
    pub row_keys: Vec<i64>,
    pub ids: Arc<[i64]>,
    pub context: Arc<PlaybackContext>,
    /// A representative row with artwork, prepared once with the collection.
    pub artwork_row: Option<usize>,
    pub song_table: Option<Arc<SongTable>>,
    /// Each distinct initial letter in row order (Swift's compact A-Z index) and, beside it, its first position.
    pub letters: Vec<&'static str>,
    pub starts: Vec<usize>,
}

const LETTERS: [&str; 27] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z", "#",
];

fn section_index<'a>(titles: impl IntoIterator<Item = &'a str>) -> (Vec<&'static str>, Vec<usize>) {
    let (mut letters, mut starts) = (Vec::new(), Vec::new());
    let mut seen = 0u32;
    for (position, title) in titles.into_iter().enumerate() {
        let letter = match title.chars().next().map(|c| c.to_ascii_uppercase()) {
            Some(c @ 'A'..='Z') => (c as u8 - b'A') as usize,
            _ => 26,
        };
        if seen & (1 << letter) == 0 {
            seen |= 1 << letter;
            letters.push(LETTERS[letter]);
            starts.push(position);
        }
    }
    (letters, starts)
}

fn artist_sort_name(name: &str) -> &str {
    name.strip_prefix("The ")
        .or_else(|| name.strip_prefix("the "))
        .unwrap_or(name)
}

#[derive(Clone, Default)]
pub struct Library {
    labels: String,
    covers: Vec<Range<usize>>,
    /// Each cover's image id, from its path: the same across library reloads, so cached artwork survives them.
    cover_ids: Vec<usize>,
    rows: Vec<StoredRow>,
    by_id: HashMap<i64, usize>,
    byline_routes: Vec<[Route; 2]>,
    pub all: Option<Collection>,
    pub albums: Vec<Collection>,
    pub album_orders: [Vec<usize>; 4],
    /// Each album's place in `album_orders`.
    pub(crate) album_places: [Vec<usize>; 3],
    pub size_label: String,
    pub library_subtitle: String,
    /// Known only once the worker has read the sources; onboarding needs a real zero.
    pub sources: Option<usize>,
    pub artists: Vec<Collection>,
    pub(crate) artist_index: (Vec<&'static str>, Vec<usize>),
    pub collections: Vec<Collection>,
    /// Swift's sidebar Sources group, prepared by the catalog worker.
    pub source_rows: Vec<SourceRow>,
    /// Sidebar footer "1.4 / 8 GB" and the filled fraction of its meter.
    pub offline_usage: String,
    pub offline_fraction: f32,
    pub discovery: Arc<Discovery>,
    pub album_count: String,
    pub artist_count: String,
    /// Compact Library header captions, prepared with the totals.
    pub(crate) album_total: String,
    pub(crate) source_total: String,
    /// Library album indices per artist (same order as `artists`), for the compact artist page.
    pub artist_albums: Vec<Vec<usize>>,
    pub artist_table: Option<Arc<ArtistTable>>,
    pub(crate) song_credit_lines: Arc<[credit_line::CreditLine]>,
    pub(crate) album_credit_lines: Arc<[credit_line::CreditLine]>,
    song_metrics: Option<Arc<song_table::Metrics>>,
    pub song_count: String,
}

impl Library {
    pub fn new(songs: Vec<Song>) -> Self {
        Self::with_blocked(songs, &[])
    }
    /// The library of `songs`; those of the `blocked` sources (id and name: a source that needs reconnecting) not on this device
    /// marked so, their compact line "<name> needs reconnecting" (Swift's `waveBlockedSourceName`).
    pub fn with_blocked(songs: Vec<Song>, blocked: &[(i64, String)]) -> Self {
        Self::with_discovery(songs, blocked, HashMap::new(), HashMap::new(), None, |_| {
            (0, None)
        })
    }

    pub fn with_discovery(
        songs: Vec<Song>,
        blocked: &[(i64, String)],
        mut credits: HashMap<i64, Credits>,
        lyrics: HashMap<i64, Arc<Lyrics>>,
        on_device: Option<&std::collections::HashSet<i64>>,
        history: impl FnMut(i64) -> (i64, Option<f64>),
    ) -> Self {
        complete_credits(&songs, &mut credits);
        let mut albums = BTreeMap::<(String, String), Vec<usize>>::new();
        let megabytes = songs
            .iter()
            .filter(|song| song.id.is_some())
            .map(|song| i128::from(song.file_size.unwrap_or(0).max(0)))
            .sum::<i128>() as f64
            / 1_048_576.0;
        let size_label = if megabytes >= 1024.0 {
            format!("{:.1} GB", megabytes / 1024.0)
        } else {
            format!("{megabytes:.1} MB")
        };
        let mut out = Self {
            size_label,
            labels: String::with_capacity(
                songs
                    .iter()
                    .map(|song| {
                        song.title.len()
                            + song.artist.len()
                            + song.album.len()
                            + song.album_artist.len()
                            + song.file_extension.as_ref().map_or(0, String::len)
                            + 32
                    })
                    .sum(),
            ),
            ..Self::default()
        };
        out.rows.reserve_exact(songs.len());
        let mut tracks = Vec::with_capacity(songs.len());
        let mut added = Vec::with_capacity(songs.len());
        let mut covers = HashMap::new();
        let mut facts = Vec::with_capacity(songs.len());
        for mut song in songs {
            let Some(id) = song.id else { continue };
            // a finished copy is on this device wherever its source keeps the original
            if song.file_state == FileState::Copied {
                song.source_availability = Some(FileAvailability::OnDevice);
            }
            let index = out.rows.len();
            added.push(if song.created_at.is_finite() {
                song.created_at
            } else {
                f64::NEG_INFINITY
            });
            let artist = if song.album_artist.is_empty() {
                &song.artist
            } else {
                &song.album_artist
            };
            albums
                .entry((artist.clone(), song.album.clone()))
                .or_default()
                .push(index);
            let credit = credits.remove(&id).unwrap_or_default();
            let is_here = on_device.map_or_else(
                || song.source_availability == Some(FileAvailability::OnDevice),
                |ids| ids.contains(&id),
            );
            facts.push(discovery::TrackFacts {
                credit,
                added: added[index],
                on_device: is_here,
            });
            let seconds_value = song
                .duration
                .filter(|value| value.is_finite() && *value >= 0.0);
            let seconds = seconds_value
                .filter(|value| *value < i64::MAX as f64)
                .map(|value| value as u64);
            let has_format = song.file_extension.is_some();
            let format = song.file_extension.unwrap_or_default().to_lowercase();
            let track = song
                .track_number
                .map_or_else(String::new, |number| number.to_string());
            let actions_label = format!("Actions for {}", song.title);
            let duration = seconds.map_or_else(
                || "—".into(),
                |seconds| format!("{}:{:02}", seconds / 60, seconds % 60),
            );
            let blocked_by = song
                .source_id
                .and_then(|source| blocked.iter().find(|(id, _)| *id == source))
                .filter(|_| song.source_availability != Some(FileAvailability::OnDevice));
            let subtitle = match blocked_by {
                Some((_, name)) => format!("{name} needs reconnecting"),
                None => format!("{} · {}", song.artist, song.album),
            };
            let mut file_detail = song.file_size.filter(|&bytes| bytes > 0).map_or_else(
                || "Size unknown".into(),
                |bytes| format!("{:.1} MB", bytes as f64 / 1_048_576.0),
            );
            if song.source_availability == Some(FileAvailability::InCloud) {
                file_detail.push_str(" · in cloud");
            }
            let year = song
                .release_year
                .map_or_else(String::new, |year| year.to_string());
            let labels = [
                &song.title,
                &facts[index].credit.display_artist,
                &song.album,
                &format,
                &duration,
                &song.album_artist,
                &track,
                &actions_label,
                &subtitle,
                &file_detail,
                &year,
                &format.to_uppercase(),
            ]
            .map(|text| {
                let start = out.labels.len();
                out.labels.push_str(crate::clip(text));
                start..out.labels.len()
            });
            let cover_art = song
                .cover_art_path
                .take()
                .filter(|path| !path.is_empty())
                .map_or(0, |path| {
                    *covers.entry(path).or_insert_with_key(|path| {
                        let start = out.labels.len();
                        out.labels.push_str(path);
                        out.covers.push(start..out.labels.len());
                        // 0 means no artwork
                        out.cover_ids.push((pxui::hash_of(path) as usize).max(1));
                        out.covers.len()
                    })
                });
            tracks.push((
                song.disc_number.unwrap_or(1),
                song.track_number.unwrap_or(i64::MAX),
            ));
            out.rows.push(StoredRow {
                id,
                labels,
                favorite: song.is_favorite != 0,
                track_number: song.track_number,
                source_id: song.source_id,
                availability: song.source_availability,
                pinned: false,
                state: song.file_state,
                blocked: blocked_by.is_some(),
                seconds: seconds_value,
                release_year: song.release_year,
                has_format,
                cover_art,
                file_size: song.file_size.unwrap_or(0).max(0) as u64,
                bitrate_kbps: song
                    .bitrate_kbps
                    .filter(|&value| value > 0)
                    .map(|value| value as u64)
                    .or_else(|| {
                        let bytes = song.file_size.filter(|&bytes| bytes > 0)?;
                        let seconds = seconds_value.filter(|&seconds| seconds > 0.0)?;
                        Some((bytes as f64 * 8.0 / seconds / 1000.0).round() as u64)
                    }),
            });
        }
        out.by_id = out
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| (row.id, index))
            .collect();
        for ((artist, name), mut rows) in albums {
            rows.sort_unstable_by(|a, b| {
                tracks[*a]
                    .cmp(&tracks[*b])
                    .then_with(|| out.row(*a).title.cmp(out.row(*b).title))
            });
            let caption = rows
                .first()
                .and_then(|index| out.rows[*index].release_year)
                .map_or_else(|| artist.clone(), |year| format!("{artist} · {year}"));
            out.albums.push(out.make_collection(
                &name,
                &caption,
                rows,
                PlaybackContext::Album {
                    name: name.clone(),
                    artist: artist.clone(),
                },
            ));
        }
        out.album_orders = std::array::from_fn(|_| (0..out.albums.len()).collect());
        let artist_keys: Vec<_> = out
            .albums
            .iter()
            .map(|album| match album.context.as_ref() {
                PlaybackContext::Album { artist, .. } => {
                    lw_core::discovery::alphabetical_key(artist)
                }
                _ => unreachable!("album context"),
            })
            .collect();
        let titles: Vec<_> = out
            .albums
            .iter()
            .map(|album| lw_core::discovery::alphabetical_key(&album.title))
            .collect();
        let year = |index: usize| {
            out.albums[index]
                .rows
                .first()
                .and_then(|index| out.rows[*index].release_year)
                .unwrap_or(0)
        };
        let bytes: Vec<u128> = out
            .albums
            .iter()
            .map(|album| {
                album
                    .rows
                    .iter()
                    .map(|row| u128::from(out.rows[*row].file_size))
                    .sum()
            })
            .collect();
        out.album_orders[0]
            .sort_by_key(|&index| (&artist_keys[index], year(index), &titles[index]));
        out.album_orders[1].sort_by_key(|&index| (std::cmp::Reverse(year(index)), &titles[index]));
        out.album_orders[2].sort_by_key(|&index| std::cmp::Reverse(bytes[index]));
        let newest: Vec<_> = out
            .albums
            .iter()
            .map(|album| {
                album
                    .rows
                    .iter()
                    .map(|&row| added[row])
                    .fold(f64::NEG_INFINITY, f64::max)
            })
            .collect();
        out.album_orders[3].sort_by(|&a, &b| newest[b].total_cmp(&newest[a]));
        out.album_places = std::array::from_fn(|sort| {
            let mut places = vec![0; out.albums.len()];
            for (place, &album) in out.album_orders[sort].iter().enumerate() {
                places[album] = place;
            }
            places
        });
        out.byline_routes = vec![[Route::Artists, Route::Albums]; out.rows.len()];
        for (index, group) in out.albums.iter().enumerate() {
            for row in &group.rows {
                out.byline_routes[*row][1] = Route::Album(index);
            }
        }
        out.prepare_discovery(facts, lyrics, history);
        out.artist_index = section_index(
            out.artists
                .iter()
                .map(|artist| artist_sort_name(&artist.title)),
        );
        out.artist_albums = out
            .artists
            .iter()
            .map(|artist| {
                let mut albums: Vec<usize> = artist
                    .rows
                    .iter()
                    .filter_map(|row| match out.byline_routes[*row][1] {
                        Route::Album(index) => Some(index),
                        _ => None,
                    })
                    .collect();
                albums.sort_unstable();
                albums.dedup();
                albums
            })
            .collect();
        out.song_count = out.rows.len().to_string();
        out.album_count = out.albums.len().to_string();
        out.album_total = format!("{} albums · {}", out.album_count, out.size_label);
        out.set_source_count(0);
        out.sources = None;
        out.artist_count = out.discovery.main_artists.len().to_string();
        out.all = Some(out.make_collection(
            "Songs",
            "Your music library",
            (0..out.rows.len()).collect(),
            PlaybackContext::Library,
        ));
        let favorites = out
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| row.favorite.then_some(index))
            .collect();
        out.add_collection(
            "Favorites",
            favorites,
            PlaybackContext::Automatic("Favorites".into()),
        );
        // Swift's `waveRecentlyAddedSongs`: the 24 latest by date added (rows are in insertion order)
        let mut recent: Vec<usize> = (0..out.rows.len()).collect();
        recent.sort_by(|a, b| added[*b].total_cmp(&added[*a]));
        recent.truncate(24);
        out.add_collection(
            "Recently added",
            recent,
            PlaybackContext::Automatic("Recently Added".into()),
        );
        // Swift's list order; membership comes from preferences and availability in `prepare_smart_lists`.
        for (title, name) in [
            ("Most played", "Most Played"),
            ("Kept offline", "Kept Offline"),
            ("On this device now", "Offline"),
            ("Never played", "Never Played"),
        ] {
            out.add_collection(title, Vec::new(), PlaybackContext::Automatic(name.into()));
        }
        out
    }
    /// Worker-prepared labels include empty sources as in the Swift library model.
    pub fn set_source_count(&mut self, count: usize) {
        self.sources = Some(count);
        let source = if count == 1 { "source" } else { "sources" };
        self.source_total = format!("from {count} {source}");
        self.library_subtitle = format!(
            "{} songs across {count} {source} · {}",
            self.song_count, self.size_label
        );
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
    pub(crate) fn song_body_width(
        &self,
        index: usize,
        column: SongColumn,
        number: usize,
        numbered: bool,
    ) -> f32 {
        self.song_metrics
            .as_ref()
            .expect("prepared song table")
            .body_width(index, column, number, numbered)
    }
    pub(crate) fn song_heading_width(&self, column: SongColumn, ascending: Option<bool>) -> f32 {
        self.song_metrics
            .as_ref()
            .expect("prepared song table")
            .heading_width(column, ascending)
    }
    pub(crate) fn file_size(&self, index: usize) -> u64 {
        self.rows[index].file_size
    }

    pub(crate) fn bitrate_kbps(&self, index: usize) -> Option<u64> {
        self.rows[index].bitrate_kbps
    }

    pub fn row(&self, index: usize) -> Row<'_> {
        let row = &self.rows[index];
        let [
            title,
            artist,
            album,
            format,
            duration,
            album_artist,
            track_label,
            actions_label,
            subtitle,
            file_detail,
            year_label,
            table_format,
        ] = row
            .labels
            .each_ref()
            .map(|range| &self.labels[range.clone()]);
        Row {
            id: row.id,
            title,
            artist,
            album,
            album_artist,
            format,
            table_format,
            track_number: row.track_number,
            track_label,
            actions_label,
            subtitle,
            file_detail,
            source_id: row.source_id,
            availability: row.availability,
            pinned: row.pinned,
            duration,
            favorite: row.favorite,
            state: row.state,
            blocked: row.blocked,
            seconds: row.seconds,
            release_year: row.release_year,
            year_label,
            has_format: row.has_format,
            cover_art_id: row
                .cover_art
                .checked_sub(1)
                .map_or(0, |index| self.cover_ids[index]),
            cover_art_path: row
                .cover_art
                .checked_sub(1)
                .map(|index| &self.labels[self.covers[index].clone()]),
        }
    }
    pub fn add_collection(&mut self, name: &str, rows: Vec<usize>, context: PlaybackContext) {
        let collection = self.make_collection(name, "Collection", rows, context);
        self.collections.push(collection);
    }
    fn make_collection(
        &self,
        title: &str,
        subtitle: &str,
        rows: Vec<usize>,
        context: PlaybackContext,
    ) -> Collection {
        let key = match &context {
            PlaybackContext::Playlist { id, .. } => crate::hash((true, id)),
            context => crate::hash((false, context)),
        };
        let mut occurrences = HashMap::new();
        let row_keys = rows
            .iter()
            .map(|index| {
                let id = self.rows[*index].id;
                let occurrence = occurrences.entry(id).or_insert(0i64);
                let key = pxui::ui::int_key(id, *occurrence);
                *occurrence += 1;
                key
            })
            .collect();
        let minutes = || {
            let seconds = rows
                .iter()
                .filter_map(|index| self.rows[*index].seconds)
                .sum::<f64>();
            (seconds / 60.0).round() as u64
        };
        let summary = match &context {
            PlaybackContext::Album { .. } => format!(
                "{}{} · {} min",
                rows.first()
                    .and_then(|index| self.rows[*index].release_year)
                    .map_or_else(String::new, |year| format!("{year} · ")),
                songs(rows.len()),
                minutes()
            ),
            PlaybackContext::Artist(_) => {
                let albums: std::collections::HashSet<_> = rows
                    .iter()
                    .map(|index| {
                        let row = self.row(*index);
                        let artist = if row.album_artist.is_empty() {
                            row.artist
                        } else {
                            row.album_artist
                        };
                        (artist, row.album)
                    })
                    .collect();
                format!(
                    "{} album{} · {}",
                    albums.len(),
                    if albums.len() == 1 { "" } else { "s" },
                    songs(rows.len())
                )
            }
            PlaybackContext::Automatic(_) => format!("{} · updates itself", songs(rows.len())),
            PlaybackContext::Playlist { .. } => {
                format!("{} · {} min", songs(rows.len()), minutes())
            }
            _ => String::new(),
        };
        // Swift's desktop list heading line (`waveMinutesLabel`): its minutes
        let subtitle = match &context {
            PlaybackContext::Automatic(_) => format!("{} min · updates itself", minutes()),
            PlaybackContext::Playlist { .. } => format!("{} min", minutes()),
            _ => subtitle.to_owned(),
        };
        let (letters, starts) = section_index(rows.iter().map(|&index| self.row(index).title));
        Collection {
            key,
            summary,
            folder: None,
            letters,
            starts,
            row_keys,
            title: crate::clip(title).into(),
            subtitle: crate::clip(&subtitle).into(),
            count: rows.len().to_string(),
            ids: rows.iter().map(|index| self.rows[*index].id).collect(),
            artwork_row: rows
                .iter()
                .copied()
                .find(|index| self.rows[*index].cover_art != 0),
            song_table: self
                .song_metrics
                .as_ref()
                .map(|metrics| Arc::new(SongTable::prepare(self, &rows, metrics))),
            rows,
            context: Arc::new(context),
        }
    }
    pub fn collection(&self, route: Route) -> Option<&Collection> {
        match route {
            Route::Songs => self.all.as_ref(),
            Route::Album(index) => self.albums.get(index),
            Route::Artist(index) => self.artists.get(index),
            Route::Collection(index) => self.collections.get(index),
            Route::Albums | Route::Artists | Route::Find | Route::Files | Route::Lists => None,
        }
    }
}

// Each prepared view shares the library's arena and collection data.
#[derive(Clone, Default)]
pub struct Catalog {
    pub library: Arc<Library>,
    pub view: Option<Arc<View>>,
    /// Last completed Find projection, while a different page owns the active view.
    pub last_find: Option<Arc<View>>,
    pub commands: Option<Arc<crate::commands::Results>>,
    pub source_version: Option<i64>,
    pub source_identity: Option<i64>,
    pub queue: Option<Arc<crate::queue::Snapshot>>,
    pub remap: Option<Arc<Remap>>,
    pub resumed: [Option<lw_core::discovery::ResumePosition>; 4],
}
#[derive(Clone)]
pub struct FindSummary {
    pub title: String,
    pub summary: String,
    /// Phone section label ("Songs 30").
    pub label: String,
    pub eligible: Arc<[i64]>,
    pub pinned: bool,
    pub discovery: DiscoverySearch,
    pub actions: Arc<[crate::commands::Item]>,
    pub closest: Arc<[SearchSuggestion]>,
    pub result_count: String,
}
impl FindSummary {
    pub fn new(
        raw: &str,
        count: usize,
        albums: usize,
        folders: usize,
        eligible: Arc<[i64]>,
        pinned: bool,
    ) -> Self {
        let mut summary = songs(count);
        if albums > 0 {
            summary.push_str(&format!(" · {albums} albums"));
        }
        if folders > 0 {
            summary.push_str(&format!(" · {folders} folders"));
        }
        Self {
            title: format!("“{}”", crate::clip(raw)),
            summary,
            label: format!("Songs {count}"),
            eligible,
            pinned,
            discovery: DiscoverySearch::default(),
            actions: Arc::from([]),
            closest: Arc::from([]),
            result_count: String::new(),
        }
    }
}
pub struct SearchSuggestion {
    pub query: crate::browse::Query,
    pub title: String,
    pub count: String,
}

#[derive(Clone)]
pub struct View {
    pub request: crate::browse::Request,
    pub collection: Collection,
    pub find: Option<FindSummary>,
}
impl Deref for Catalog {
    type Target = Library;
    fn deref(&self) -> &Library {
        &self.library
    }
}
/// "1 song", "2 songs".
pub fn songs(count: usize) -> String {
    format!("{count} song{}", if count == 1 { "" } else { "s" })
}

impl Catalog {
    /// A named playlist by its persistent id, independently of the visible route.
    pub fn playlist(&self, list: i64) -> Option<&Collection> {
        self.collections.iter().find(|collection| {
            matches!(&*collection.context, PlaybackContext::Playlist { id, .. } if *id == list)
        })
    }

    pub fn new(songs: Vec<Song>) -> Self {
        Self::with_blocked(songs, &[])
    }
    /// `Catalog::new`, the `blocked` sources' songs marked (`Library::with_blocked`).
    pub fn with_blocked(songs: Vec<Song>, blocked: &[(i64, String)]) -> Self {
        Self::with_library(Library::with_blocked(songs, blocked))
    }
    pub fn with_library(library: Library) -> Self {
        Self {
            library: Arc::new(library),
            view: None,
            last_find: None,
            commands: None,
            source_version: None,
            source_identity: None,
            queue: None,
            remap: None,
            resumed: [None; 4],
        }
    }
    pub fn prepare_discovery_history(&mut self, history: impl FnMut(i64) -> (i64, Option<f64>)) {
        let mut history = history;
        let records = self
            .library
            .rows
            .iter()
            .map(|row| history(row.id))
            .collect::<Vec<_>>();
        if self.library.discovery.history_matches(&records) {
            return;
        }
        let library = Arc::make_mut(&mut self.library);
        library.prepare_discovery_history(records);
        if library.artist_table.is_some() {
            library.artist_table = Some(Arc::new(ArtistTable::prepare(library)));
        }
    }
    /// Called with one native history snapshot on the catalog worker.
    pub fn prepare_most_played(&mut self, plays: &mut dyn FnMut(i64) -> i64) {
        let mut ranked = self
            .all
            .iter()
            .flat_map(|all| &all.rows)
            .filter_map(|index| {
                let count = plays(self.row(*index).id);
                (count > 0).then_some((*index, count))
            })
            .collect::<Vec<_>>();
        let order = |a: &(usize, i64), b: &(usize, i64)| b.1.cmp(&a.1).then(a.0.cmp(&b.0));
        if ranked.len() > 24 {
            ranked.select_nth_unstable_by(24, order);
            ranked.truncate(24);
        }
        ranked.sort_unstable_by(order);
        let rows = ranked
            .into_iter()
            .take(24)
            .map(|row| row.0)
            .collect::<Vec<_>>();
        self.set_automatic("Most played", "Most Played", rows);
    }
    /// Replace one automatic list's rows; unchanged membership keeps the published page.
    fn set_automatic(&mut self, title: &str, name: &str, rows: Vec<usize>) {
        let Some(index) = self.collections.iter().position(
            |group| matches!(&*group.context, PlaybackContext::Automatic(value) if value == name),
        ) else {
            return;
        };
        if self.collections[index].rows == rows {
            return;
        }
        let group = self.library.make_collection(
            title,
            "Collection",
            rows,
            PlaybackContext::Automatic(name.into()),
        );
        Arc::make_mut(&mut self.library).collections[index] = group;
        self.view = None;
    }
    /// Swift's Kept offline, On this device now and Never played lists plus the Offline meter,
    /// from one preferences and availability snapshot on the catalog worker.
    pub fn prepare_smart_lists(
        &mut self,
        plays: &mut dyn FnMut(i64) -> i64,
        pinned: &mut dyn FnMut(i64) -> bool,
        limit_gb: u64,
    ) {
        let (mut kept, mut device, mut never, mut bytes) =
            (Vec::new(), Vec::new(), Vec::new(), 0u64);
        for (index, row) in self.rows.iter().enumerate() {
            if pinned(row.id) {
                kept.push(index);
            }
            if row.availability == Some(FileAvailability::OnDevice) {
                device.push(index);
                bytes += row.file_size;
            }
            if plays(row.id) == 0 {
                never.push(index);
            }
        }
        self.set_automatic("Kept offline", "Kept Offline", kept);
        self.set_automatic("On this device now", "Offline", device);
        self.set_automatic("Never played", "Never Played", never);
        const GIB: f64 = 1_073_741_824.0;
        let limit_gb = if limit_gb == 0 { 8 } else { limit_gb };
        let usage = format!("{:.1} / {limit_gb} GB", bytes as f64 / GIB);
        if self.offline_usage != usage {
            let library = Arc::make_mut(&mut self.library);
            library.offline_fraction = (bytes as f64 / (limit_gb as f64 * GIB)).min(1.0) as f32;
            library.offline_usage = usage;
        }
    }
    /// A consistent preferences snapshot, applied before preparing table projections.
    pub fn prepare_pins(&mut self, pinned: &mut dyn FnMut(i64) -> bool) {
        let library = Arc::make_mut(&mut self.library);
        for row in &mut library.rows {
            row.pinned = pinned(row.id);
        }
        library.song_metrics = None;
        library.artist_table = None;
        library.song_credit_lines = Arc::default();
        library.album_credit_lines = Arc::default();
        for collection in library
            .all
            .iter_mut()
            .chain(library.albums.iter_mut())
            .chain(library.artists.iter_mut())
            .chain(library.collections.iter_mut())
        {
            collection.song_table = None;
        }
        if let Some(view) = &mut self.view {
            Arc::make_mut(view).collection.song_table = None;
        }
    }
    /// Called on the catalog worker: frames only select and scale prepared table measurements. `styles` were resolved on the UI
    /// thread (`TableStyles::resolve`).
    pub fn prepare_tables(&mut self, styles: &TableStyles) -> Result<(), String> {
        let mut text = crate::fonts::measuring()
            .map_err(|code| format!("Unable to create library text metrics ({code})"))?;
        let mut width = |value: &str, style: &pxui::TextStyle| {
            text.width(value, style, 0.0)
                .map_err(|code| format!("Library text measurement failed ({code})"))
        };
        let songs = Arc::new(song_table::Metrics::prepare(self, styles, &mut width)?);
        let tables = self
            .all
            .iter()
            .chain(self.albums.iter())
            .chain(self.artists.iter())
            .chain(self.collections.iter())
            .map(|collection| Arc::new(SongTable::prepare(self, &collection.rows, &songs)))
            .collect::<Vec<_>>();
        let library = Arc::make_mut(&mut self.library);
        library.artist_table = Some(Arc::new(ArtistTable::prepare(library)));
        library.song_credit_lines = (0..library.rows.len())
            .map(|i| credit_line::CreditLine::prepare(library, i))
            .collect();
        library.album_credit_lines = (0..library.albums.len())
            .map(|album| credit_line::CreditLine::album(library, album))
            .collect();
        library.song_metrics = Some(songs.clone());
        for (collection, table) in library
            .all
            .iter_mut()
            .chain(library.albums.iter_mut())
            .chain(library.artists.iter_mut())
            .chain(library.collections.iter_mut())
            .zip(tables)
        {
            collection.song_table = Some(table);
        }
        if let Some(view) = &mut self.view {
            let table = Arc::new(SongTable::prepare(library, &view.collection.rows, &songs));
            Arc::make_mut(view).collection.song_table = Some(table);
        }
        Ok(())
    }

    pub fn add_collection(&mut self, name: &str, rows: Vec<usize>, context: PlaybackContext) {
        Arc::make_mut(&mut self.library).add_collection(name, rows, context);
    }
    pub fn row_index(&self, id: i64) -> Option<usize> {
        self.library.by_id.get(&id).copied()
    }
    pub fn byline_routes(&self, id: i64) -> Option<[Route; 2]> {
        self.row_index(id)
            .and_then(|index| self.byline_routes_at(index))
    }
    pub(crate) fn byline_routes_at(&self, index: usize) -> Option<[Route; 2]> {
        self.library.byline_routes.get(index).copied()
    }
    pub fn same_page(&self, next: &Self) -> bool {
        Arc::ptr_eq(&self.library, &next.library)
            && match (&self.view, &next.view) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
    }
    /// Worker-only preparation before publishing an immutable catalog.
    pub fn prepare_remap(&mut self, previous: &Self) {
        self.remap = (!previous.same_page(self)).then(|| Arc::new(Remap::new(previous, self)));
    }
    pub fn base_collection(&self, key: u64) -> Option<&Collection> {
        self.all
            .iter()
            .chain(self.albums.iter())
            .chain(self.artists.iter())
            .chain(self.collections.iter())
            .find(|group| group.key == key)
    }
    pub fn scope(&self, route: Route) -> Option<crate::browse::Scope> {
        if route == Route::Find {
            Some(crate::browse::Scope::Find)
        } else if matches!(route, Route::Albums | Route::Artists | Route::Lists) {
            Some(crate::browse::Scope::Overview)
        } else {
            self.library
                .collection(route)
                .map(|group| crate::browse::Scope::Collection(group.key))
        }
    }
    pub fn collection(&self, route: Route) -> Option<&Collection> {
        let scope = self.scope(route)?;
        if let Some(view) = self
            .view
            .as_ref()
            .filter(|view| view.request.scope == scope)
        {
            return Some(&view.collection);
        }
        self.library.collection(route)
    }
    pub fn project(&mut self, request: crate::browse::Request, rows: Vec<usize>) {
        let mut collection = match request.scope {
            crate::browse::Scope::Overview => {
                self.view = None;
                return;
            }
            crate::browse::Scope::Find => self.library.make_collection(
                "Songs",
                "Find results",
                rows,
                PlaybackContext::Selection("Find results".into()),
            ),
            crate::browse::Scope::Collection(key) => {
                let Some(base) = self.base_collection(key) else {
                    self.view = None;
                    return;
                };
                self.library.make_collection(
                    &base.title,
                    &base.subtitle,
                    rows,
                    (*base.context).clone(),
                )
            }
        };
        if request.sort == crate::browse::Sort::AlphabeticalTitle {
            let keys: Vec<_> = collection
                .rows
                .iter()
                .map(|&i| lw_core::discovery::alphabetical_key(self.row(i).title))
                .collect();
            (collection.letters, collection.starts) =
                section_index(keys.iter().map(String::as_str));
        }
        let find = (request.scope == crate::browse::Scope::Find).then(|| {
            FindSummary::new(
                request.query.as_str(),
                collection.rows.len(),
                0,
                0,
                collection.ids.clone(),
                !collection.rows.is_empty()
                    && collection.rows.iter().all(|index| self.row(*index).pinned),
            )
        });
        self.view = Some(Arc::new(View {
            request,
            collection,
            find,
        }));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn supplied_bitrate_takes_priority_over_file_size() {
        let song = Song {
            id: Some(1),
            duration: Some(60.0),
            file_size: Some(2_457_600),
            bitrate_kbps: Some(320),
            ..Song::default()
        };
        assert_eq!(
            super::Library::new(vec![song.clone()]).bitrate_kbps(0),
            Some(320)
        );
        let estimate = Song {
            bitrate_kbps: None,
            ..song
        };
        assert_eq!(
            super::Library::new(vec![estimate]).bitrate_kbps(0),
            Some(328)
        );
    }

    #[test]
    fn albums_order_by_artist_then_year_by_year_and_by_size() {
        let mut library = super::Library::new(vec![
            Song {
                id: Some(1),
                artist: "Alice".into(),
                album: "B".into(),
                release_year: Some(2019),
                track_number: Some(1),
                created_at: 100.0,
                file_size: Some(1_073_741_824),
                ..Default::default()
            },
            Song {
                id: Some(2),
                artist: "The Bee".into(),
                album: "A".into(),
                release_year: Some(2022),
                created_at: 200.0,
                ..Default::default()
            },
            Song {
                id: Some(3),
                artist: "Cedar".into(),
                album: "C".into(),
                created_at: 300.0,
                file_size: Some(1),
                ..Default::default()
            },
            Song {
                id: Some(4),
                artist: "Alice".into(),
                album: "B".into(),
                release_year: Some(2030),
                track_number: Some(2),
                created_at: 400.0,
                ..Default::default()
            },
        ]);
        let names = |order: usize| {
            library.album_orders[order]
                .iter()
                .map(|index| library.albums[*index].title.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), ["B", "A", "C"]);
        assert_eq!(names(1), ["A", "B", "C"]);
        assert_eq!(names(2), ["B", "C", "A"]);
        assert_eq!(names(3), ["B", "C", "A"]);
        library.set_source_count(3);
        assert_eq!(library.size_label, "1.0 GB");
        assert_eq!(library.album_total, "3 albums · 1.0 GB");
        assert_eq!(library.source_total, "from 3 sources");
        assert_eq!(
            library.library_subtitle,
            "4 songs across 3 sources · 1.0 GB"
        );
        let titles = |rows: &[usize]| {
            rows.iter()
                .map(|index| library.rows[*index].id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(&library.all.as_ref().unwrap().rows),
            [1, 2, 3, 4],
            "the library keeps insertion order (Swift)"
        );
        let recent = library
            .collections
            .iter()
            .find(|group| group.title == "Recently added")
            .unwrap();
        assert_eq!(
            titles(&recent.rows),
            [4, 3, 2, 1],
            "Recently added is newest first"
        );
        let empty = super::Library::new(Vec::new());
        assert_eq!(empty.library_subtitle, "0 songs across 0 sources · 0.0 MB");
        assert!(empty.album_orders.iter().all(Vec::is_empty));
    }
    #[test]
    fn artist_songs_follow_swift_id_order() {
        let song = |id, title: &str, created_at| Song {
            id: Some(id),
            title: title.into(),
            artist: "A".into(),
            created_at,
            ..Default::default()
        };
        let library = super::Library::new(vec![
            song(3, "c", 9.0),
            song(1, "a", 1.0),
            song(2, "b", 5.0),
        ]);
        let ids: Vec<_> = library.artists[0]
            .rows
            .iter()
            .map(|row| library.rows[*row].id)
            .collect();
        assert_eq!(ids, [1, 2, 3]);
    }
    #[test]
    fn counts_agree_with_their_noun() {
        assert_eq!(
            [0, 1, 2].map(super::songs),
            ["0 songs", "1 song", "2 songs"]
        );
    }
    #[test]
    fn table_font_widths_match_coretext_reference_faces_and_weights() {
        let mut text = pxui::Text::new(&[crate::FONT, crate::MONO]).unwrap();
        let ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT, crate::MONO]);
        // CTLineGetTypographicBounds with the bundled named faces, captured on macOS.
        for (label, font, size, weight, expected) in [
            ("Name", 0, 12.0, 500, 32.424),
            ("Albums", 0, 12.0, 500, 40.98),
            ("Songs", 0, 12.0, 500, 34.224),
            ("Time", 0, 12.0, 500, 27.06),
            ("Björk", 0, 14.0, 400, 32.074),
            ("The National", 0, 14.0, 400, 80.192),
            ("High Violet, Trouble Will Find Me", 0, 14.0, 400, 205.59),
            ("0 min", 1, 12.0, 400, 35.99945),
            ("92", 1, 12.0, 400, 14.39978),
        ] {
            let width = text
                .width(
                    label,
                    &ui.resolve(&pxui::Label::BODY.font(font).size(size).weight(weight)),
                    0.0,
                )
                .unwrap();
            assert!(
                (width - expected).abs() < 0.01,
                "{label} / weight {weight}: pxui {width}, CoreText {expected}"
            );
        }
    }

    #[test]
    fn artist_table_prepares_release_names_normalized_artist_keys_and_shared_orders() {
        let mut catalog = Catalog::new(vec![
            Song {
                id: Some(1),
                artist: "The National".into(),
                album: "High Violet".into(),
                duration: Some(29.0),
                ..Default::default()
            },
            Song {
                id: Some(2),
                artist: "The National".into(),
                album: "High Violet".into(),
                duration: Some(31.0),
                ..Default::default()
            },
            Song {
                id: Some(3),
                artist: "The National".into(),
                album: "Trouble Will Find Me".into(),
                duration: Some(30.0),
                ..Default::default()
            },
            Song {
                id: Some(4),
                artist: "Björk".into(),
                album: "Vespertine".into(),
                duration: None,
                ..Default::default()
            },
            Song {
                id: Some(5),
                artist: "Blank album".into(),
                album: "".into(),
                duration: Some(f64::MAX),
                ..Default::default()
            },
            Song {
                id: Some(6),
                artist: "Blank album".into(),
                album: "Later".into(),
                duration: Some(f64::MAX),
                ..Default::default()
            },
        ]);
        let unchanged = catalog.library.clone();
        catalog.prepare_tables(&crate::test_table_styles()).unwrap();
        assert!(unchanged.artist_table.is_none());
        let table = catalog.artist_table.as_ref().unwrap();
        assert_eq!(table.rows.len(), catalog.artists.len());
        let national = catalog
            .artists
            .iter()
            .position(|artist| artist.title == "The National")
            .unwrap();
        assert_eq!(
            table.rows[national].titles,
            "High Violet, Trouble Will Find Me"
        );
        assert_eq!(table.rows[national].numbers[0], "2");
        assert_eq!(table.rows[national].initials, "N");
        let bjork = catalog
            .artists
            .iter()
            .position(|artist| artist.title == "Björk")
            .unwrap();
        assert_eq!(table.rows[bjork].name_key, "bjork");
        let blank = catalog
            .artists
            .iter()
            .position(|artist| artist.title == "Blank album")
            .unwrap();
        assert!(!table.rows[blank].titles.is_empty());
        assert_eq!(
            table.order(ArtistSort::Name, true),
            &[bjork, blank, national]
        );
        let clone = catalog.clone();
        assert!(Arc::ptr_eq(clone.artist_table.as_ref().unwrap(), table));
    }

    #[test]
    fn cover_paths_share_storage_and_collections_keep_a_representative_row() {
        let catalog = super::Catalog::new(vec![
            lw_core::Song {
                id: Some(1),
                title: "A".into(),
                album: "Album".into(),
                track_number: Some(1),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(2),
                title: "B".into(),
                album: "Album".into(),
                track_number: Some(2),
                cover_art_path: Some("CoverArt/shared.png".into()),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(3),
                title: "C".into(),
                album: "Other".into(),
                cover_art_path: Some("CoverArt/shared.png".into()),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(4),
                title: "D".into(),
                album: "Empty".into(),
                cover_art_path: Some(String::new()),
                ..Default::default()
            },
        ]);
        assert_eq!(catalog.library.covers.len(), 1);
        assert!(catalog.row(0).cover_art_path.is_none());
        assert!(catalog.row(3).cover_art_path.is_none());
        assert_eq!(
            catalog
                .albums
                .iter()
                .find(|album| album.title == "Album")
                .unwrap()
                .artwork_row,
            Some(1)
        );
        let first = catalog.row(1).cover_art_path.unwrap();
        let second = catalog.row(2).cover_art_path.unwrap();
        assert_eq!(first, "CoverArt/shared.png");
        assert_eq!(first.as_ptr(), second.as_ptr());
        let id = catalog.row(1).cover_art_id;
        assert!(id != 0 && catalog.row(2).cover_art_id == id);
        assert_eq!(catalog.row(0).cover_art_id, 0, "no artwork");
        let reloaded = super::Catalog::new(vec![
            lw_core::Song {
                id: Some(9),
                title: "Z".into(),
                cover_art_path: Some("CoverArt/other.png".into()),
                ..Default::default()
            },
            lw_core::Song {
                id: Some(2),
                title: "B".into(),
                cover_art_path: Some("CoverArt/shared.png".into()),
                ..Default::default()
            },
        ]);
        assert_eq!(
            reloaded.row(1).cover_art_id,
            id,
            "a reload that shifts cover positions keeps each cover's image id"
        );
        mem_sys::local_reset();
        for _ in 0..1000 {
            assert_eq!(
                catalog.row(2).cover_art_path.unwrap().as_ptr(),
                first.as_ptr()
            );
        }
        assert_eq!(mem_sys::local_alloc_count(), 0);
    }
    use super::*;
    #[test]
    fn catalog_prepares_real_labels_groups_and_queue_orders_once() {
        let songs = (0..10000)
            .map(|index| Song {
                id: Some(index),
                title: format!("Track {index}"),
                artist: format!("Artist {}", index % 10),
                album: format!("Album {}", index % 100),
                duration: Some(90.0),
                is_favorite: index % 2,
                ..Song::default()
            })
            .collect();
        let catalog = Catalog::new(songs);
        assert_eq!(catalog.rows.len(), 10000);
        assert_eq!(catalog.albums.len(), 100);
        assert_eq!(catalog.artists.len(), 10);
        assert_eq!(catalog.row(0).duration, "1:30");
        assert_eq!(catalog.collections[0].ids.len(), 5000);
        assert_eq!(catalog.collections[1].ids.len(), 24);
        for group in catalog
            .albums
            .iter()
            .chain(&catalog.artists)
            .chain(&catalog.collections)
        {
            assert_eq!(group.ids.len(), group.rows.len());
            assert!(
                group
                    .rows
                    .iter()
                    .zip(group.ids.iter())
                    .all(|(index, id)| catalog.rows[*index].id == *id)
            );
        }
        mem_sys::local_reset();
        for _ in 0..100 {
            assert_eq!(catalog.collection(Route::Songs).unwrap().ids.len(), 10000);
            assert_eq!(
                catalog.collection(Route::Album(0)).unwrap().context.title(),
                catalog.albums[0].title
            );
        }
        assert_eq!(mem_sys::local_alloc_count(), 0);
    }
    #[test]
    fn song_visual_keys_follow_identity_and_distinguish_repeated_occurrences() {
        let catalog = Catalog::new(vec![
            Song {
                id: Some(1),
                title: "First".into(),
                ..Default::default()
            },
            Song {
                id: Some(2),
                title: "Second".into(),
                ..Default::default()
            },
        ]);
        let original = catalog.all.as_ref().unwrap();
        let reordered = catalog.library.make_collection(
            "Reordered",
            "",
            vec![1, 0, 0],
            PlaybackContext::Library,
        );
        assert_eq!(reordered.row_keys[0], original.row_keys[1]);
        assert_eq!(reordered.row_keys[1], original.row_keys[0]);
        assert_ne!(reordered.row_keys[1], reordered.row_keys[2]);
        assert!(reordered.row_keys.iter().all(|key| !matches!(*key, 0 | 1)));
    }
}
