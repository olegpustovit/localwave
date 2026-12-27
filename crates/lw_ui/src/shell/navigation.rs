//! Detail pages remember their actual origin; explicit navigation to a top-level page starts fresh.
use super::{Route, ShellState, Sort, scroll::Position};
use crate::{FilesFilter, catalog::Remap};

// shortcut: keep the most recent 16 origins inline, revisit if browsing needs deeper history.
const HISTORY_DEPTH: usize = 16;

pub(super) fn parent(route: Route) -> Option<Route> {
    Some(match route {
        Route::Album(_) => Route::Albums,
        Route::Artist(_) => Route::Artists,
        Route::Collection(_) => Route::Lists,
        _ => return None,
    })
}

/// Which side `to` lies on from `from`: pages run left to right in their tabs' order, a child is past its parent.
pub(super) fn side(from: Route, to: Route) -> f32 {
    let place = |route| match route {
        Route::Albums => 0,
        Route::Artists => 1,
        Route::Songs => 2,
        Route::Files => 3,
        Route::Lists => 4,
        Route::Find => 5,
        _ => 0,
    };
    let root = |route| parent(route).unwrap_or(route);
    if parent(to).is_some() {
        1.0
    } else if parent(from) == Some(to) || place(to) < place(root(from)) {
        -1.0
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Origin {
    pub(super) route: Route,
    sort: Sort,
    ascending: bool,
    find_results: bool,
    find_all: bool,
    find_group: Option<crate::browse::FindGroup>,
    files_filter: FilesFilter,
    scroll: Position,
    artist: super::artist_page::View,
}

impl Origin {
    pub(super) fn capture(state: &ShellState) -> Self {
        Self {
            route: state.route,
            sort: state.sort,
            ascending: state.ascending,
            find_results: state.find_results,
            find_all: state.find_all,
            find_group: state.find_group,
            files_filter: state.files_filter,
            scroll: state.page_scroll.position(),
            artist: state.artist.view,
        }
    }

    pub(super) fn restore(self, state: &mut ShellState) {
        state.sort = self.sort;
        state.ascending = self.ascending;
        if self.route == Route::Find {
            state.find_results = self.find_results;
            state.find_all = self.find_all;
            state.find_group = self.find_group;
        }
        if self.route == Route::Files {
            state.files_filter = self.files_filter;
        }
        state.artist.view = self.artist;
        state.artist.filtering = !self.artist.query.as_str().is_empty();
        state.page_scroll.restore(self.scroll);
    }
}

#[derive(Default)]
pub(super) struct History {
    entries: [Origin; HISTORY_DEPTH],
    len: usize,
}

impl History {
    pub(super) fn clear(&mut self) {
        self.len = 0;
    }

    pub(super) fn first(&self) -> Option<&Origin> {
        self.entries[..self.len].first()
    }

    pub(super) fn last(&self) -> Option<&Origin> {
        self.entries[..self.len].last()
    }

    pub(super) fn push(&mut self, origin: Origin) {
        if self.len == self.entries.len() {
            self.entries.copy_within(1.., 0);
            self.len -= 1;
        }
        self.entries[self.len] = origin;
        self.len += 1;
    }

    pub(super) fn pop(&mut self) -> Option<Origin> {
        self.len = self.len.checked_sub(1)?;
        Some(self.entries[self.len])
    }

    pub(super) fn remap(&mut self, remap: &Remap) {
        let len = self.len;
        self.len = 0;
        for index in 0..len {
            let mut entry = self.entries[index];
            let old = entry.route;
            if parent(old).is_some() {
                let next = remap.resolve(old, None, Default::default()).0;
                if parent(next).is_none() {
                    continue;
                }
                entry.route = next;
            }
            self.entries[self.len] = entry;
            self.len += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Intent, browse::Query, catalog::Catalog};
    use lw_core::Song;

    #[test]
    fn back_pops_nested_details_and_restores_the_origin_view_without_allocating() {
        let mut state = ShellState::default();
        let query = Query::new("track").unwrap();
        mem_sys::local_reset();

        state.apply(Intent::SortBy(Some((Sort::Duration, false))));
        state.apply(Intent::Navigate(Route::Artist(0)));
        state.apply(Intent::Navigate(Route::Album(0)));
        state.apply(Intent::Navigate(Route::Album(0)));
        state.apply(Intent::Back);
        assert_eq!(state.route, Route::Artist(0));
        state.apply(Intent::Back);
        assert_eq!(
            (state.route, state.sort, state.ascending),
            (Route::Songs, Sort::Duration, false)
        );
        state.apply(Intent::Back);
        assert_eq!(state.route, Route::Songs);

        state.apply(Intent::Navigate(Route::Find));
        state.apply(Intent::SearchResults(query));
        state.apply(Intent::FindShowAll);
        state.apply(Intent::Navigate(Route::Album(0)));
        state.apply(Intent::Back);
        assert_eq!((state.route, state.query), (Route::Find, query));
        assert!(state.find_results && state.find_all);
        assert_eq!(mem_sys::local_alloc_count(), 0);
    }

    #[test]
    fn reselecting_a_tab_replaces_detail_history() {
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Artist(0)));
        state.apply(Intent::Navigate(Route::Album(0)));
        state.apply(Intent::Navigate(Route::Albums));
        assert!(state.history.last().is_none());
        state.apply(Intent::Navigate(Route::Album(0)));
        state.apply(Intent::Back);
        assert_eq!(state.route, Route::Albums);
    }

    #[test]
    fn catalog_adoption_remaps_a_detail_origin_or_skips_it_if_removed() {
        fn track(id: i64, artist: &str, album: &str) -> Song {
            Song {
                id: Some(id),
                artist: artist.into(),
                album: album.into(),
                ..Default::default()
            }
        }

        let a = track(1, "A", "A album");
        let b = track(2, "B", "B album");
        let c = track(3, "C", "C album");
        let before = Catalog::new(vec![b.clone(), c.clone()]);
        for (songs, expected) in [
            (vec![a.clone(), b, c.clone()], Route::Artist(1)),
            (vec![a, c], Route::Songs),
        ] {
            let mut after = Catalog::new(songs);
            after.prepare_remap(&before);
            let mut state = ShellState::default();
            state.apply(Intent::Navigate(Route::Artist(0)));
            state.apply(Intent::Navigate(Route::Album(1)));
            mem_sys::local_reset();
            state.refresh(&before, &after);
            assert_eq!(state.route, after.byline_routes(3).unwrap()[1]);
            state.apply(Intent::Back);
            assert_eq!(state.route, expected);
            state.apply(Intent::Back);
            assert_eq!(state.route, Route::Songs);
            assert_eq!(mem_sys::local_alloc_count(), 0);
        }
    }
}
