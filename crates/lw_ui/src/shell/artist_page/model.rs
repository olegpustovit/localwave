//! What an artist's page and its "Show all" pages hold, and what they play.
//!
//! Lists come from the worker's discovery snapshot. A page keeps index lists for one artist and one view (part, order, filter, on this
//! device); they are made again only when one of those changes, so a warm frame reads them and allocates nothing.
use crate::browse::Query;
use crate::catalog::{Catalog, Collaborations, Route};
use lw_core::context::PlaybackContext;
use lw_core::discovery::ReleaseKind;
use std::cell::{Ref, RefCell};
use std::cmp::Reverse;
use std::fmt::Write;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Songs,
    Albums,
    Eps,
    Parts,
    RemixesBy,
    RemixesOf,
    GuestOn,
    WorksWith,
}
impl Part {
    pub(super) fn songs(self) -> bool {
        matches!(self, Self::Songs | Self::RemixesBy | Self::RemixesOf)
    }
    /// The orders of its "Show all" page, its own first.
    pub(super) fn sorts(self) -> &'static [&'static str] {
        match self {
            Self::WorksWith => &["Songs together", "Name"],
            part if part.songs() => &["Most played", "Newest", "Title"],
            _ => &["Newest", "Title"],
        }
    }
}
/// What a row has opened below it: a song's other versions, or the songs shared with another artist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Opened {
    Versions(i64),
    Shared(usize),
}
/// The section and, for an expanded row, the parent that supplies its queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SongPlace {
    Section(Part),
    Under(Part, Opened),
}
impl SongPlace {
    pub(super) fn part(self) -> Part {
        match self {
            Self::Section(part) | Self::Under(part, _) => part,
        }
    }
}
/// What a menu or key acts on as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Page,
    Album(usize),
    Artist(usize),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Play,
    Shuffle,
    PlayNext,
    Queue,
    KeepOffline,
    AddToList(i64),
}
// Boxing a query would allocate on a keystroke.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArtistAction {
    Show(Part),
    Sort(usize),
    Filter(Query),
    /// The phone's word Filter turns its bar into the field and back.
    Filtering(bool),
    /// Only what is on this device: songs, releases, counts and what plays.
    OnDevice(bool),
    Toggle(Opened),
    Pick(Part, i64),
    Menu(Target, (f32, f32)),
    MenuLists,
    CloseMenu,
    Play(SongPlace, i64),
    Do(Target, Act),
}

/// The part of the page's state that Back brings back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::shell) struct View {
    pub(in crate::shell) part: Option<Part>,
    pub(in crate::shell) sort: usize,
    pub(in crate::shell) query: Query,
    pub(in crate::shell) device: bool,
}
#[derive(Default)]
pub(in crate::shell) struct State {
    pub(in crate::shell) view: View,
    pub(in crate::shell) filtering: bool,
    pub(in crate::shell) picked: Option<(Part, i64)>,
    pub(in crate::shell) menu: Option<(Target, (f32, f32))>,
    pub(super) menu_lists: bool,
    open: Vec<Opened>,
    page: RefCell<Page>,
    /// The page's scroll box key, as it reported last frame.
    pub(in crate::shell) scroller: std::cell::Cell<i64>,
    /// The section a tab jumped to and the scroll place it left; it stays the current one until the page moves.
    pub(in crate::shell) held: std::cell::Cell<Option<(usize, f32)>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Item(usize),
    /// A row of the catalog below item "place".
    Under {
        place: usize,
        row: usize,
    },
}
#[derive(Debug)]
pub(super) struct Section {
    pub(super) part: Part,
    /// Catalog rows, albums or artists.
    pub(super) items: Vec<usize>,
    /// How many there are without the filter.
    pub(super) total: usize,
    pub(super) plates: bool,
    pub(super) lines: Vec<Line>,
}
#[derive(Default)]
pub(super) struct Page {
    pub(super) key: u64,
    pub(super) artist: usize,
    pub(super) sections: Vec<Section>,
    pub(super) facts: String,
    /// The release whose cover stands for the artist.
    pub(super) cover: Option<usize>,
    pub(super) played: bool,
    /// The songs the page plays, in order, each once.
    pub(super) rows: Vec<usize>,
    pub(super) collaborations: Option<Arc<Collaborations>>,
}

/// Rows of a section on the artist's page; the rest is behind "Show all".
pub(super) const SHOWN: usize = 5;
pub(super) const PEOPLE: usize = 6;

pub(super) fn on_device(catalog: &Catalog, row: usize) -> bool {
    catalog.discovery.is_on_device(row)
}
pub(super) fn name(catalog: &Catalog, artist: usize) -> &str {
    match catalog
        .artists
        .get(artist)
        .map(|group| group.title.as_str())
    {
        None | Some("") => "Unknown artist",
        Some(name) => name,
    }
}
pub(super) fn kind(catalog: &Catalog, album: usize) -> ReleaseKind {
    catalog
        .discovery
        .releases
        .get(album)
        .map_or(ReleaseKind::Album, |release| release.kind)
}
/// How often a song was played, all its versions together.
pub(super) fn plays(catalog: &Catalog, row: usize) -> i64 {
    catalog.discovery.song_plays.get(row).copied().unwrap_or(0)
}
pub(super) fn versions(catalog: &Catalog, row: usize) -> &[usize] {
    catalog.discovery.versions.get(row).map_or(&[], |all| all)
}
pub(super) fn credited(catalog: &Catalog, row: usize, artist: usize) -> bool {
    match catalog.discovery.credits.get(row) {
        Some(credits) => credits.artists.contains(&artist) || credits.remixers.contains(&artist),
        None => catalog.artists[artist].rows.contains(&row),
    }
}
pub(super) fn year(catalog: &Catalog, album: usize) -> i64 {
    let rows = &catalog.albums[album].rows;
    rows.iter()
        .find_map(|&row| catalog.row(row).release_year)
        .unwrap_or(0)
}
/// A release's songs that count here: on someone else's release the artist's own, on this device those that are.
pub(super) fn release_rows<'a>(
    catalog: &'a Catalog,
    (artist, part, device): (usize, Part, bool),
    album: usize,
) -> impl Iterator<Item = usize> + 'a {
    let rows = catalog.albums[album].rows.iter().copied();
    rows.filter(move |&row| {
        (part != Part::GuestOn || credited(catalog, row, artist))
            && (!device || on_device(catalog, row))
    })
}
fn cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}
/// Each word of the filter starts a word of the text, or one word is somewhere in it.
fn matches(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    let starts = |word: &String| {
        text.match_indices(word.as_str())
            .any(|(at, _)| !text[..at].ends_with(char::is_alphanumeric))
    };
    words.iter().all(starts) || words.len() == 1 && text.contains(&words[0])
}
pub(super) fn count(out: &mut impl Write, n: usize, one: &str, many: &str) {
    let _ = write!(out, "{n} {}", if n == 1 { one } else { many });
}
pub(super) fn long(out: &mut impl Write, seconds: f64) {
    let minutes = (seconds / 60.0).round() as u64;
    let _ = if minutes < 60 {
        write!(out, "{minutes} min")
    } else {
        write!(out, "{} h {} min", minutes / 60, minutes % 60)
    };
}

impl Page {
    fn make(catalog: &Catalog, artist: usize, view: &View, open: &[Opened]) -> Self {
        let Some(group) = catalog.artists.get(artist) else {
            return Self::default();
        };
        let fallback;
        let lists = match catalog.discovery.artists.get(artist) {
            Some(lists) => lists,
            // a snapshot the worker has not split into credits yet: the plain artist and album lists
            None => {
                fallback = crate::catalog::ArtistDiscovery {
                    top_songs: group.rows.clone(),
                    albums: catalog
                        .artist_albums
                        .get(artist)
                        .cloned()
                        .unwrap_or_default(),
                    ..Default::default()
                };
                &fallback
            }
        };
        let device = view.device;
        let lists = match &lists.on_device_view {
            Some(here) if device => here,
            _ => lists,
        };
        let [own, by, of] =
            [&lists.top_songs, &lists.remixes_by, &lists.remixes_of].map(Vec::clone);
        let albums = lists.albums.clone();
        let eps = lists.eps_and_singles.clone();
        let parts = lists.album_parts.clone();
        let guest = lists.appears_on.clone();
        let mut all = own.clone();
        let mut listed = own
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>();
        all.extend(by.iter().copied().filter(|&row| listed.insert(row)));

        let mut page = Self {
            artist,
            cover: lists.cover_album.or_else(|| {
                let own = albums.iter().chain(&eps).chain(&parts).copied();
                own.into_iter()
                    .find(|&album| catalog.albums[album].artwork_row.is_some())
            }),
            played: lists.plays > 0,
            collaborations: lists.collaborations.clone(),
            ..Self::default()
        };
        page.facts = facts(catalog, (&own, &by), (&albums, &eps, &parts), &all);
        // a release that is one song listed above with its release would only say it twice
        let few = own.len() <= SHOWN;
        let listed = |row: usize| {
            own.iter()
                .any(|&song| song == row || versions(catalog, song).contains(&row))
        };
        let told = |albums: &[usize], part| {
            few && albums.iter().all(|&album| {
                (part == Part::GuestOn || catalog.albums[album].rows.len() == 1)
                    && release_rows(catalog, (artist, part, device), album).all(listed)
            })
        };
        let alone = own.len() + by.len() == 1;
        let lead = by.len() > own.len();
        let (eps_told, parts_told) = (told(&eps, Part::Eps), told(&parts, Part::Parts));
        let guest_told = told(&guest, Part::GuestOn);
        let empty = Vec::new;
        let mut sections = vec![
            (Part::Songs, own),
            (Part::Albums, albums),
            (Part::Eps, if eps_told { empty() } else { eps }),
            (Part::Parts, if parts_told { empty() } else { parts }),
            (Part::RemixesBy, by),
            (Part::RemixesOf, if few { empty() } else { of }),
            (Part::GuestOn, if guest_told { empty() } else { guest }),
            (
                Part::WorksWith,
                if alone {
                    empty()
                } else {
                    page.collaborations
                        .as_ref()
                        .map_or_else(empty, |groups| groups.order.clone())
                },
            ),
        ];
        if lead {
            // more remixes than songs: the remixes lead
            sections[..5].rotate_right(1);
        }
        sections.retain(|(part, items)| {
            !items.is_empty() && view.part.is_none_or(|shown| shown == *part)
        });
        let plates = sections
            .iter()
            .position(|(part, items)| matches!(part, Part::Albums | Part::Eps) && items.len() > 1);
        page.sections = sections
            .into_iter()
            .enumerate()
            .map(|(index, (part, items))| Section {
                part,
                total: items.len(),
                items,
                plates: view.part.is_none() && plates == Some(index),
                lines: Vec::new(),
            })
            .collect();
        if view.part.is_some()
            && let Some(mut section) = page.sections.pop()
        {
            page.arrange(catalog, &mut section, view);
            page.sections.push(section);
        }
        for index in 0..page.sections.len() {
            let section = &page.sections[index];
            let shown = match (view.part, section.part) {
                (Some(_), _) => usize::MAX,
                (_, Part::WorksWith) => PEOPLE,
                _ => SHOWN,
            };
            let mut lines = Vec::new();
            for (place, &item) in section.items.iter().take(shown).enumerate() {
                lines.push(Line::Item(place));
                if section.part.songs() && open.contains(&Opened::Versions(catalog.row(item).id)) {
                    let others = versions(catalog, item)
                        .iter()
                        .filter(|&&row| row != item && (!device || on_device(catalog, row)));
                    lines.extend(others.map(|&row| Line::Under { place, row }));
                } else if section.part == Part::WorksWith
                    && view.part.is_some()
                    && open.contains(&Opened::Shared(item))
                {
                    let rows = page.shared(item);
                    lines.extend(rows.map(|row| Line::Under { place, row }));
                }
            }
            page.sections[index].lines = lines;
        }
        page.rows = page.playable(catalog, view);
        page
    }
    /// The songs of the page that "other" is on too.
    pub(super) fn shared(&self, other: usize) -> impl ExactSizeIterator<Item = usize> + '_ {
        self.collaborations
            .as_ref()
            .and_then(|groups| groups.songs.get(&other))
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .copied()
    }
    /// A "Show all" page's own order and filter.
    fn arrange(&self, catalog: &Catalog, section: &mut Section, view: &View) {
        let (part, items) = (section.part, &mut section.items);
        let title = |item: usize| match part {
            Part::WorksWith => name(catalog, item),
            part if part.songs() => catalog.row(item).title,
            _ => &catalog.albums[item].title,
        };
        // a sort number past this part's orders, and the first, keep the order the lists have
        match (part.sorts().get(view.sort), view.sort) {
            (_, 0) | (None, _) => {}
            (Some(&"Newest"), _) => {
                items.sort_by_key(|&item| {
                    Reverse(if part.songs() {
                        catalog.row(item).release_year.unwrap_or(0)
                    } else {
                        year(catalog, item)
                    })
                });
            }
            _ => items.sort_by(|&a, &b| cmp(title(a), title(b))),
        }
        let words: Vec<_> = view
            .query
            .as_str()
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        if words.is_empty() {
            return;
        }
        items.retain(|&item| {
            let mut text = title(item).to_owned();
            if part.songs() {
                let row = catalog.row(item);
                let _ = write!(text, " {} {}", row.album, row.artist);
                if let Some(credits) = catalog.discovery.credits.get(item) {
                    for &artist in credits.artists.iter().chain(&credits.remixers) {
                        let _ = write!(text, " {}", name(catalog, artist));
                    }
                }
            } else if part != Part::WorksWith {
                let _ = write!(text, " {}", catalog.albums[item].subtitle);
            }
            matches(&text, &words)
        });
    }
    fn playable(&self, catalog: &Catalog, view: &View) -> Vec<usize> {
        let mut rows = Vec::new();
        for section in &self.sections {
            let device = (self.artist, section.part, view.device);
            match section.part {
                part if part.songs() => rows.extend(&section.items),
                _ if view.part.is_none() => {}
                Part::WorksWith => {
                    let people = section.items.iter();
                    rows.extend(people.flat_map(|&other| self.shared(other)));
                }
                _ => {
                    let albums = section.items.iter();
                    rows.extend(albums.flat_map(|&album| release_rows(catalog, device, album)));
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        rows.retain(|row| seen.insert(*row));
        rows
    }
}

/// "8 albums · 69 EPs and singles · 258 songs · 33 remixes · 23 h 44 min · 2003–2022", of what is there.
fn facts(
    catalog: &Catalog,
    (own, by): (&[usize], &[usize]),
    (albums, eps, parts): (&[usize], &[usize], &[usize]),
    all: &[usize],
) -> String {
    let releases = || albums.iter().chain(eps).chain(parts).copied();
    let guest = releases().next().is_none();
    let mut out = String::new();
    let mut fact = |write: &mut dyn FnMut(&mut String)| {
        if !out.is_empty() {
            out.push_str("\u{a0}· ");
        }
        write(&mut out);
    };
    let single = own.len() + by.len() == 1 && releases().nth(1).is_none();
    if !albums.is_empty() && !single {
        fact(&mut |out| count(out, albums.len(), "album", "albums"));
    }
    if !eps.is_empty() && !single {
        let every = |wanted| eps.iter().all(|&album| kind(catalog, album) == wanted);
        let (one, many) = if every(ReleaseKind::Single) {
            ("single", "singles")
        } else if every(ReleaseKind::Ep) {
            ("EP", "EPs")
        } else {
            ("EPs and singles", "EPs and singles")
        };
        fact(&mut |out| count(out, eps.len(), one, many));
    }
    if !own.is_empty() {
        fact(&mut |out| {
            out.push_str(if guest { "Guest on " } else { "" });
            count(out, own.len(), "song", "songs");
        });
    }
    if !by.is_empty() {
        fact(&mut |out| count(out, by.len(), "remix", "remixes"));
    }
    let seconds: f64 = all.iter().filter_map(|&row| catalog.row(row).seconds).sum();
    if seconds > 0.0 {
        fact(&mut |out| long(out, seconds));
    }
    let years = || {
        releases()
            .map(|album| year(catalog, album))
            .filter(|&year| year > 0)
    };
    if let (Some(first), Some(last)) = (years().min(), years().max()) {
        fact(&mut |out| {
            let _ = write!(out, "{first}");
            if last != first {
                let _ = write!(out, "\u{2060}–\u{2060}{last}");
            }
        });
    }
    out
}

impl State {
    /// The page of "artist" in the present view, made again when the library or the view has changed.
    // shortcut: made on the frame after the press, a few hundred songs an artist; move it to the library worker if one has thousands
    pub(super) fn page(&self, catalog: &Catalog, artist: usize) -> Ref<'_, Page> {
        let library = Arc::as_ptr(&catalog.library) as usize;
        let key = {
            let View {
                part,
                sort,
                query,
                device,
            } = &self.view;
            crate::hash((
                library,
                artist,
                part,
                sort,
                query.as_str(),
                device,
                &self.open,
            ))
        };
        if self.page.borrow().key != key {
            let mut page = Page::make(catalog, artist, &self.view, &self.open);
            page.key = key;
            self.page.replace(page);
        }
        self.page.borrow()
    }
    pub(super) fn is_open(&self, what: Opened) -> bool {
        self.open.contains(&what)
    }
    /// Another page: its view starts over, what was opened stays for Back.
    pub(in crate::shell) fn leave(&mut self) {
        self.view = View::default();
        (self.filtering, self.picked, self.menu) = (false, None, None);
        self.held.set(None);
    }
    /// A new library: album and artist places are no longer the same.
    pub(in crate::shell) fn refresh(&mut self) {
        self.menu = None;
        self.open.retain(|open| matches!(open, Opened::Versions(_)));
    }
    /// Whether the action was the page's own; the app plays the others.
    pub(in crate::shell) fn apply(&mut self, action: ArtistAction) -> bool {
        match action {
            ArtistAction::Show(part) => {
                self.leave_part();
                self.view.part = Some(part);
            }
            ArtistAction::Sort(sort) => self.view.sort = sort,
            ArtistAction::Filter(query) => self.view.query = query,
            ArtistAction::Filtering(on) => {
                self.filtering = on;
                if !on {
                    self.view.query = Query::default();
                }
            }
            ArtistAction::OnDevice(on) => (self.view.device, self.menu) = (on, None),
            ArtistAction::Toggle(what) => match self.open.iter().position(|open| *open == what) {
                Some(index) => {
                    self.open.remove(index);
                }
                None => self.open.push(what),
            },
            ArtistAction::Pick(part, song) => self.picked = Some((part, song)),
            ArtistAction::Menu(target, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.menu = Some((target, at));
                    self.menu_lists = false;
                }
            }
            ArtistAction::MenuLists => self.menu_lists = self.menu.is_some(),
            ArtistAction::CloseMenu => self.menu = None,
            ArtistAction::Play(..) | ArtistAction::Do(..) => {
                self.menu = None;
                return false;
            }
        }
        true
    }
    fn leave_part(&mut self) {
        let device = self.view.device;
        self.leave();
        self.view.device = device;
    }
    /// The songs "target" stands for and what playing them is called.
    pub(super) fn songs(
        &self,
        catalog: &Catalog,
        artist: usize,
        target: Target,
    ) -> Option<(Arc<[i64]>, Arc<PlaybackContext>)> {
        let ids = |rows: &[usize]| rows.iter().map(|&row| catalog.row(row).id).collect();
        Some(match target {
            Target::Page => (
                ids(&self.page(catalog, artist).rows),
                catalog.artists.get(artist)?.context.clone(),
            ),
            Target::Album(album) => {
                let group = catalog.albums.get(album)?;
                let here = |row: &usize| !self.view.device || on_device(catalog, *row);
                let rows: Vec<_> = group.rows.iter().copied().filter(here).collect();
                (ids(&rows), group.context.clone())
            }
            Target::Artist(other) => {
                let view = View {
                    device: self.view.device,
                    ..View::default()
                };
                let page = Page::make(catalog, other, &view, &[]);
                (ids(&page.rows), catalog.artists.get(other)?.context.clone())
            }
        })
    }
    /// The list a song plays in, and its place there.
    pub(super) fn play(
        &self,
        catalog: &Catalog,
        artist: usize,
        from: SongPlace,
        song: i64,
    ) -> Option<(Arc<[i64]>, usize, Arc<PlaybackContext>)> {
        let context = catalog.artists.get(artist)?.context.clone();
        let page = self.page(catalog, artist);
        let row = catalog.row_index(song)?;
        let section = page
            .sections
            .iter()
            .find(|section| section.part == from.part())?;
        let mut rows = match from {
            SongPlace::Section(part) if part.songs() && section.items.contains(&row) => {
                section.items.clone()
            }
            SongPlace::Under(part, parent) => {
                let item = match parent {
                    Opened::Shared(other) if part == Part::WorksWith => other,
                    Opened::Versions(id) if part.songs() => catalog.row_index(id)?,
                    _ => return None,
                };
                if !section.lines.iter().any(|line| matches!(line,
                    Line::Under { place, row: child } if *child == row && section.items[*place] == item
                )) {
                    return None;
                }
                match parent {
                    Opened::Shared(other) => page.shared(other).collect(),
                    Opened::Versions(_) => versions(catalog, item).to_vec(),
                }
            }
            _ => return None,
        };
        if self.view.device {
            rows.retain(|&row| on_device(catalog, row));
        }
        let start = rows.iter().position(|&listed| listed == row)?;
        let ids = rows.iter().map(|&row| catalog.row(row).id).collect();
        Some((ids, start, context))
    }
}
impl super::ShellState {
    pub fn artist_songs(
        &self,
        catalog: &Catalog,
        target: Target,
    ) -> Option<(Arc<[i64]>, Arc<PlaybackContext>)> {
        let artist = match (self.route, target) {
            (Route::Artist(artist), _) | (_, Target::Artist(artist)) => artist,
            (_, Target::Album(album)) => {
                let album = catalog.albums.get(album)?;
                return (!album.ids.is_empty()).then(|| (album.ids.clone(), album.context.clone()));
            }
            _ => return None,
        };
        self.artist
            .songs(catalog, artist, target)
            .filter(|(ids, _)| !ids.is_empty())
    }
    pub fn artist_play(
        &self,
        catalog: &Catalog,
        from: SongPlace,
        song: i64,
    ) -> Option<(Arc<[i64]>, usize, Arc<PlaybackContext>)> {
        let Route::Artist(artist) = self.route else {
            return None;
        };
        self.artist.play(catalog, artist, from, song)
    }
}
