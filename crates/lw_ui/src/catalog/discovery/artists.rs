use super::{ArtistDiscovery, Collaborations, Discovery, Library, ReleaseKind, unique};
use lw_core::discovery::normalize;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Default)]
struct Membership {
    own: Vec<usize>,
    songs: Vec<usize>,
    remixes: Vec<usize>,
}

impl Discovery {
    pub(super) fn calculate_artists(&mut self, library: &Library) {
        self.play_counts = self.histories.iter().map(|record| record.0).collect();
        let mut membership: Vec<_> = (0..library.artists.len())
            .map(|_| Membership::default())
            .collect();
        for (row, credit) in self.credits.iter().enumerate() {
            for artist in &credit.artists {
                membership[*artist].songs.push(row);
            }
            for artist in &credit.remixers {
                membership[*artist].remixes.push(row);
            }
        }
        for (album, release) in self.releases.iter().enumerate() {
            for artist in &release.artists {
                membership[*artist].own.push(album);
            }
        }
        let release_years: Vec<_> = library
            .albums
            .iter()
            .map(|album| {
                album
                    .rows
                    .iter()
                    .find_map(|row| library.row(*row).release_year)
                    .unwrap_or(0)
            })
            .collect();
        let release_names: Vec<_> = library
            .albums
            .iter()
            .map(|album| normalize(&album.title))
            .collect();
        let mut work_plays = vec![0i64; library.len()];
        for (row, versions) in self.versions.iter().enumerate() {
            if versions.first() == Some(&row) {
                let total = versions
                    .iter()
                    .map(|row| self.play_counts[*row])
                    .fold(0i64, i64::saturating_add);
                for version in versions.iter() {
                    work_plays[*version] = total;
                }
            }
        }
        self.song_plays = work_plays;
        let artist_names: Vec<_> = library
            .artists
            .iter()
            .map(|artist| normalize(&artist.title))
            .collect();
        let context = ArtistViews {
            catalog: library,
            data: self,
            release_years: &release_years,
            release_names: &release_names,
            artist_names: &artist_names,
        };
        self.artists = membership
            .iter()
            .enumerate()
            .map(|(artist, index)| {
                let mut view = context.make(artist, index, false);
                let offline = context.make(artist, index, true);
                view.on_device = offline.playable_ids.len();
                view.on_device_ids = offline.playable_ids.clone();
                view.on_device_view = Some(Arc::new(offline));
                view
            })
            .collect();
    }
}

struct ArtistViews<'a> {
    catalog: &'a Library,
    data: &'a Discovery,
    release_years: &'a [i64],
    release_names: &'a [String],
    artist_names: &'a [String],
}

impl ArtistViews<'_> {
    fn once(&self, rows: &[usize]) -> Vec<usize> {
        let included: HashSet<_> = rows.iter().copied().collect();
        let mut seen = HashSet::new();
        rows.iter()
            .filter_map(|row| {
                let group = &self.data.versions[*row];
                if !seen.insert(group[0]) {
                    return None;
                }
                let first = *group.iter().find(|row| included.contains(row))?;
                let album = self.data.track_to_release[first];
                group
                    .iter()
                    .copied()
                    .find(|row| {
                        included.contains(row)
                            && self.data.track_to_release[*row] == album
                            && !self.catalog.row(*row).title.contains(['(', '['])
                    })
                    .or(Some(first))
            })
            .collect()
    }

    fn collaborations(&self, artist: usize, rows: impl Iterator<Item = usize>) -> Collaborations {
        let mut songs: HashMap<usize, Vec<usize>> = HashMap::new();
        for row in rows {
            let credit = &self.data.credits[row];
            for &peer in credit.artists.iter().chain(&credit.remixers) {
                if peer == artist || super::various(&self.catalog.artists[peer].title) {
                    continue;
                }
                let shared = songs.entry(peer).or_default();
                // A collaborator can be credited as both an artist and a remixer.
                if shared.last() != Some(&row) {
                    shared.push(row);
                }
            }
        }
        let mut order: Vec<_> = songs.keys().copied().collect();
        order.sort_unstable_by_key(|&peer| {
            let name = &self.artist_names[peer];
            (
                std::cmp::Reverse(songs[&peer].len()),
                name.strip_prefix("the ").unwrap_or(name),
                peer,
            )
        });
        Collaborations { order, songs }
    }

    fn make(&self, artist: usize, membership: &Membership, offline: bool) -> ArtistDiscovery {
        let d = self.data;
        let allowed = |row: &usize| !offline || d.on_device[*row];
        let mut own: Vec<_> = membership
            .own
            .iter()
            .copied()
            .filter(|album| !offline || d.releases[*album].on_device != 0)
            .collect();
        let is_own: HashSet<_> = own.iter().copied().collect();
        let sort_releases = |albums: &mut Vec<usize>| {
            albums.sort_by(|a, b| {
                self.release_years[*b]
                    .cmp(&self.release_years[*a])
                    .then_with(|| self.release_names[*a].cmp(&self.release_names[*b]))
                    .then(a.cmp(b))
            })
        };
        sort_releases(&mut own);
        let mut mentioned = membership.songs.clone();
        if mentioned.is_empty() && membership.remixes.is_empty() {
            mentioned.extend(
                membership
                    .own
                    .iter()
                    .flat_map(|album| self.catalog.albums[*album].rows.iter().copied()),
            );
        }
        mentioned.retain(allowed);
        let mut top = self.once(&mentioned);
        let is_remixed = |row: usize| {
            d.credits[row]
                .remixers
                .iter()
                .any(|remixer| *remixer != artist)
        };
        let is_guest = |row: usize| d.credits[row].artists.first().copied() != Some(artist);
        let date = |row| {
            let album = d.track_to_release[row];
            let data = self.catalog.row(row);
            (
                std::cmp::Reverse(data.release_year.unwrap_or(self.release_years[album])),
                album,
                data.track_number,
                row,
            )
        };
        top.sort_by_cached_key(|row| {
            (
                std::cmp::Reverse(d.song_plays[*row]),
                is_guest(*row),
                is_remixed(*row),
                date(*row),
            )
        });
        let mut remixes_by = membership
            .remixes
            .iter()
            .copied()
            .filter(allowed)
            .collect::<Vec<_>>();
        let order = |row: &usize| (std::cmp::Reverse(d.song_plays[*row]), date(*row));
        remixes_by.sort_by_cached_key(order);
        let mut remixes_of: Vec<_> = top.iter().copied().filter(|row| is_remixed(*row)).collect();
        remixes_of.sort_by_cached_key(order);
        let on_album = |row: usize| d.track_to_release[row];
        let mut appears_on = unique(
            membership
                .songs
                .iter()
                .copied()
                .filter(allowed)
                .map(on_album)
                .filter(|album| !is_own.contains(album)),
        );
        sort_releases(&mut appears_on);
        let history_rows = unique(top.iter().chain(&remixes_by).copied());
        let play_order = if remixes_by.len() > top.len() {
            [&remixes_by, &top]
        } else {
            [&top, &remixes_by]
        };
        let playable = unique(play_order.into_iter().flatten().copied());
        let on_device_ids = playable
            .iter()
            .filter(|row| d.on_device[**row])
            .map(|row| self.catalog.row(*row).id)
            .collect::<Arc<[i64]>>();
        let collaborations = self.collaborations(artist, history_rows.iter().copied());
        let mut search_lead_facts = String::from("Artist");
        use std::fmt::Write;
        for (total, one, plural) in [
            (own.len(), "release", "releases"),
            (top.len(), "song", "songs"),
            (remixes_by.len(), "remix", "remixes"),
        ] {
            if total != 0 {
                let _ = write!(
                    search_lead_facts,
                    " · {total} {}",
                    if total == 1 { one } else { plural }
                );
            }
        }
        let search_remixes_title = if remixes_by.is_empty() {
            String::new()
        } else {
            format!("Remixes by {}", self.catalog.artists[artist].title)
        };
        let mut view = ArtistDiscovery {
            search_lead_facts,
            search_remixes_title,
            added_at: own
                .iter()
                .chain(&appears_on)
                .filter_map(|album| d.releases[*album].added_at)
                .max_by(f64::total_cmp),
            own_releases: own,
            appears_on,
            top_songs: top,
            remixes_by,
            remixes_of,
            collaborations: (!collaborations.order.is_empty()).then(|| Arc::new(collaborations)),
            plays: history_rows
                .iter()
                .map(|row| d.song_plays[*row])
                .fold(0i64, i64::saturating_add),
            last_played: history_rows
                .iter()
                .flat_map(|row| d.versions[*row].iter())
                .filter_map(|row| d.histories[*row].1)
                .max_by(f64::total_cmp),
            seconds: history_rows
                .iter()
                .filter_map(|row| self.catalog.row(*row).seconds)
                .sum(),
            on_device: on_device_ids.len(),
            playable_ids: playable
                .iter()
                .map(|row| self.catalog.row(*row).id)
                .collect(),
            on_device_ids,
            ..ArtistDiscovery::default()
        };
        for album in &view.own_releases {
            match d.releases[*album].kind {
                ReleaseKind::Ep | ReleaseKind::Single => view.eps_and_singles.push(*album),
                ReleaseKind::Part => view.album_parts.push(*album),
                _ => view.albums.push(*album),
            }
        }
        view.cover_album = view
            .albums
            .iter()
            .chain(&view.eps_and_singles)
            .chain(&view.album_parts)
            .copied()
            .find(|album| d.releases[*album].has_cover);
        view
    }
}
