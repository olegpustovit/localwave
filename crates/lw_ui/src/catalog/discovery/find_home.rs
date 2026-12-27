//! Bounded discovery suggestions prepared with the worker's library and playback history.
use super::{Discovery, Library};
use crate::browse::Query;
use lw_core::discovery::ReleaseKind;
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Default)]
pub struct FindHome {
    pub added: Vec<usize>,
    pub unplayed: Vec<usize>,
    pub shuffle_ids: Arc<[i64]>,
    pub decades: Vec<FindCell>,
    pub genres: Vec<FindCell>,
    pub genre_caption: String,
}

#[derive(Clone)]
pub struct FindCell {
    pub name: String,
    pub count: String,
    pub query: Query,
}

impl FindHome {
    pub(super) fn prepare(library: &Library, discovery: &Discovery) -> Self {
        let mut newest: Vec<_> = discovery
            .releases
            .iter()
            .enumerate()
            .filter(|(_, release)| {
                release.has_cover
                    && !matches!(
                        release.original_kind,
                        ReleaseKind::Single | ReleaseKind::Part
                    )
            })
            .collect();
        newest.sort_by(|(a_index, a), (b_index, b)| {
            b.added_at
                .unwrap_or(f64::NEG_INFINITY)
                .total_cmp(&a.added_at.unwrap_or(f64::NEG_INFINITY))
                .then_with(|| {
                    library.album_places[0][*b_index].cmp(&library.album_places[0][*a_index])
                })
        });
        let mut added_artists = HashSet::new();
        let added = newest
            .into_iter()
            .filter_map(|(index, release)| {
                added_artists
                    .insert(*release.artists.first()?)
                    .then_some(index)
            })
            .take(5)
            .collect();
        let day = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs() / 86_400)
            .to_string();
        let unplayed = unplayed_releases(library, discovery, &day);
        let mut seen_works = HashSet::new();
        let mut shuffle = unplayed
            .iter()
            .flat_map(|&album| library.albums[album].rows.iter().copied())
            .filter(|&row| seen_works.insert(discovery.versions[row][0]))
            .map(|row| library.row(row).id)
            .collect::<Vec<_>>();
        shuffle.sort_by_cached_key(|id| daily_key(&id.to_string(), &day));
        shuffle.truncate(50);
        let mut counts = BTreeMap::<i64, HashSet<usize>>::new();
        for (row, &release) in discovery.track_to_release.iter().enumerate() {
            if let Some(year) = library
                .row(row)
                .release_year
                .or(discovery.releases[release].year)
                && (1000..=9999).contains(&year)
            {
                counts
                    .entry(year / 10 * 10)
                    .or_default()
                    .insert(discovery.versions[row][0]);
            }
        }
        let decades = counts
            .into_iter()
            .rev()
            .map(|(year, works)| {
                let name = format!("{year}s");
                FindCell {
                    query: Query::new(&name).unwrap(),
                    name,
                    count: works.len().to_string(),
                }
            })
            .collect();
        let mut tagged = 0;
        let mut genres = BTreeMap::<&str, HashSet<usize>>::new();
        for (row, &release) in discovery.track_to_release.iter().enumerate() {
            let tags = &discovery.releases[release].genres;
            tagged += usize::from(!tags.is_empty());
            for tag in tags {
                genres
                    .entry(tag)
                    .or_default()
                    .insert(discovery.versions[row][0]);
            }
        }
        let genres = if tagged > library.len() / 4 {
            let mut genres = genres.into_iter().collect::<Vec<_>>();
            genres.sort_by_key(|(_, works)| std::cmp::Reverse(works.len()));
            genres
                .into_iter()
                .take(8)
                .filter_map(|(name, works)| {
                    if name.contains('"') {
                        return None;
                    }
                    Some(FindCell {
                        query: Query::new(&format!("genre:\"{name}\""))?,
                        name: name.to_owned(),
                        count: works.len().to_string(),
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        Self {
            added,
            unplayed,
            shuffle_ids: shuffle.into(),
            decades,
            genres,
            genre_caption: format!("{tagged} songs have one"),
        }
    }
}

fn daily_key(value: &str, day: &str) -> u32 {
    value
        .chars()
        .chain(day.chars())
        .fold(2166136261, |h, c| (h ^ c as u32).wrapping_mul(16777619))
}

fn unplayed_releases(library: &Library, discovery: &Discovery, day: &str) -> Vec<usize> {
    let mut artists: Vec<_> = discovery
        .artists
        .iter()
        .enumerate()
        .filter(|(index, artist)| {
            artist.plays > 0
                && !artist.own_releases.is_empty()
                && !library.artists[*index]
                    .title
                    .eq_ignore_ascii_case("Various Artists")
        })
        .collect();
    artists.sort_by_key(|(_, artist)| std::cmp::Reverse(artist.plays));
    artists
        .into_iter()
        .filter_map(|(artist, info)| {
            info.own_releases
                .iter()
                .copied()
                .filter(|&index| {
                    let entry = &discovery.releases[index];
                    let album = &library.albums[index];
                    let name = album.title.to_lowercase();
                    entry.artists.first() == Some(&artist)
                        && entry.has_cover
                        && entry.kind != ReleaseKind::Compilation
                        && !["unmastered", "promo", "demo", "instrumental"]
                            .into_iter()
                            .any(|tag| name.contains(tag))
                        && album.rows.len() > 3
                        && album
                            .rows
                            .iter()
                            .all(|&row| discovery.play_counts[row] == 0)
                })
                .min_by_key(|&index| {
                    (
                        discovery.releases[index].original_kind != ReleaseKind::Album,
                        daily_key(&library.albums[index].title, day),
                    )
                })
        })
        .take(10)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recently_added_breaks_equal_dates_by_reverse_album_order() {
        let mut credits = std::collections::HashMap::new();
        let songs = [
            (1, "Zed", "A New EP", 2020, 100.0),
            (2, "Alice", "Today", 2012, 200.0),
            (3, "Zed", "The Older Album", 2018, 100.0),
            (4, "Bella", "Another Album", 2022, 100.0),
        ]
        .into_iter()
        .map(|(id, artist, album, year, created_at)| {
            credits.insert(
                id,
                lw_core::discovery::Credits {
                    release_types: vec![ReleaseKind::Ep],
                    ..Default::default()
                },
            );
            lw_core::Song {
                id: Some(id),
                title: album.into(),
                artist: artist.into(),
                album_artist: artist.into(),
                album: album.into(),
                release_year: Some(year),
                created_at,
                cover_art_path: Some("art".into()),
                ..Default::default()
            }
        })
        .collect();
        let library =
            Library::with_discovery(songs, &[], credits, Default::default(), None, |_| (0, None));
        let titles: Vec<_> = library
            .discovery
            .find_home
            .added
            .iter()
            .map(|&i| library.albums[i].title.as_str())
            .collect();
        assert_eq!(titles, ["Today", "A New EP", "Another Album"]);
    }

    #[test]
    fn listening_shelf_follows_artist_plays_and_excludes_already_played_releases() {
        let mut songs = Vec::new();
        let mut histories = Vec::new();
        for (artist, album, plays) in [
            ("One", "Unheard", 0),
            ("One", "An EP", 0),
            ("Two", "New music", 0),
            ("One", "Heard", 1),
            ("Two", "In rotation", 20),
            ("Two", "Demo", 0),
        ] {
            for track in 1..=4 {
                songs.push(lw_core::Song {
                    id: Some(songs.len() as i64 + 1),
                    title: format!("{album} {track}"),
                    artist: artist.into(),
                    album_artist: artist.into(),
                    album: album.into(),
                    track_number: Some(track),
                    release_year: Some(2011),
                    cover_art_path: Some("art".into()),
                    ..Default::default()
                });
                histories.push((plays, None));
            }
        }
        let credits = songs
            .iter()
            .take(8)
            .map(|song| {
                let (kind, total) = if song.album == "Unheard" {
                    (ReleaseKind::Album, 8)
                } else {
                    (ReleaseKind::Ep, 4)
                };
                (
                    song.id.unwrap(),
                    lw_core::discovery::Credits {
                        release_types: vec![kind],
                        release_track_count: Some(total),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let library =
            Library::with_discovery(songs, &[], credits, Default::default(), None, |id| {
                histories[id as usize - 1]
            });
        assert_eq!(library.discovery.play_counts[15], 1);
        assert_eq!(library.discovery.artists[1].plays, 80);
        let home = &library.discovery.find_home;
        let releases: Vec<_> = home
            .unplayed
            .iter()
            .map(|&index| library.albums[index].title.as_str())
            .collect();
        assert_eq!(releases, ["New music", "Unheard"]);
        assert_eq!(home.shuffle_ids.len(), 8);
        assert_eq!(
            (
                home.decades[0].name.as_str(),
                home.decades[0].count.as_str()
            ),
            ("2010s", "24")
        );
    }
}
