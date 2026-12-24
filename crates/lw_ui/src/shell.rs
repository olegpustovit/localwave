//! Frames borrow worker-prepared catalogs. Use explicit int_key identities (0 and 1 are reserved),
//! scope navigation scroll by route and virtualize sidebar collections. App-authored accessibility
//! semantics build a tree only for tests or a consuming bridge. Clock digits stay on cached glyphs;
//! virtual slots retain accessibility string capacity.
//! PlayerView holds stable data; the separate position only reaches transport/Now clocks and seek.
//! Keep both desktop and compact library revisions independent of those ticks.
//!
//! Icon buttons retain full semantic/hit bounds and scale only the cached visual child to 0.96,
//! restarting animation only when held changes. Host reduced motion overrides theme flags. Wrapped
//! measurement identities include content; natural/constrained identities also differ by width.
//! Passive external-drop overlays paint in the root canvas with accessible instructions without
//! shifting layout, capturing queue drags or forcing idle redraws.
//!
use crate::browse::{Query, Request, Scope, Sort};
use crate::catalog::{Catalog, Route};
use crate::commands::{foreign_key, shortcut_mods};
use crate::{Intent, PlayerView, Selection};
use pxui::theme::ColorToken;
use pxui::ui::*;
use pxui::{KeyCode, Label, Mods};

mod albums;
mod artists;
mod byline;
pub(crate) mod commands;
mod compact;
mod detail;
mod files;
mod find;
mod navigation;
mod onboarding;
mod scroll;
mod settings;
mod songs;

pub struct ShellState {
    /// The compact song row whose swipe actions are showing, so swiping another closes it.
    open_swipe: std::cell::Cell<Option<(usize, pxui::Handle)>>,
    /// The queue sheet's drag-to-dismiss offset from the previous frame.
    /// Bumped by every catalog delivery; a pull to refresh ends when it moves past the value it saw.
    refresh_epoch: u64,
    refresh_wait: std::cell::Cell<Option<(u64, f64)>>,
    refresh_ending: std::cell::Cell<bool>,
    song_window: std::cell::Cell<Option<crate::song_text::Window>>,
    /// A carry was in flight when the last frame ended, so its drop-target views rebuild once more when it ends.
    carried: std::cell::Cell<bool>,
    /// The sidebar's Library and Lists groups, borrowed mutably only for the list call, and the route (`None` in settings) and list
    /// count their rows last showed: a change selects the route's row; a click's own selection holds until the route follows it.
    side_library: std::cell::RefCell<pxui::ListState>,
    side_lists: std::cell::RefCell<pxui::ListState>,
    side_route: std::cell::Cell<Option<(Option<Route>, usize)>>,
    pub route: Route,
    /// The library page the phone's Library tab opens: the last of Albums, Artists and Songs.
    library: Route,
    page_scroll: scroll::PageScroll,
    history: navigation::History,
    pub selected: Option<usize>,
    /// The multi-selection: one flag byte a displayed row (a folder page's rows on Files) and the anchor Shift extends from. The songs
    /// list's widget writes it while it builds (borrowed mutably only for that call); `apply`/`refresh` write it otherwise.
    song_rows: std::cell::RefCell<pxui::ListState>,
    /// the song rows flagged `ListState::LIVE` now, and the rows whose build this frame found live (the playing and copying rows)
    song_live: std::cell::RefCell<(Vec<usize>, Vec<usize>)>,
    /// The songs list's heading: its sort (written from the applied sort before each build) and laid-out widths.
    song_table: std::cell::RefCell<pxui::TableState>,
    /// The desktop folder table's widths and rows (their flags written per files snapshot, cleared by a files request).
    folder_table: std::cell::RefCell<pxui::TableState>,
    /// The folder table's column widths (Swift's `updateColumnMetrics`) and the files revision they were measured for.
    folder_columns: std::cell::Cell<(u64, [f32; 6])>,
    /// The phone folder list's (saved songs, marked saved songs), prepared with its row flags (`files::compact_folder`).
    folder_counts: std::cell::Cell<(usize, usize)>,
    /// The songs list's scroll box key, as it reported last frame (its heading reads the scroll from it).
    song_list: std::cell::Cell<i64>,
    /// The marked rows' count and first index, kept where the flags change (never by scanning per frame).
    song_marks: (usize, Option<usize>),
    /// The flags' re-map buffer, swapped with them on a delivery (kept, so steady state allocates nothing).
    remap_scratch: Vec<u8>,
    /// Phone Select mode: rows show checkboxes and taps toggle marks.
    selecting: bool,
    page_menu: Option<(f32, f32)>,
    page_lists: bool,
    /// A folder row's "…" menu: entry id and anchor.
    folder_menu: Option<(i64, (f32, f32))>,
    files_filter: crate::FilesFilter,
    add_music: bool,
    server_form: Option<crate::files::ServerForm>,
    server_password_revision: i64,
    selection_revision: u64,
    pub panel_visible: bool,
    pub query: Query,
    pub sort: Sort,
    pub ascending: bool,
    pub album_sort: crate::browse::AlbumSort,
    player_expanded: bool,
    queue_visible: bool,
    playlist_editing: bool,
    list_dialog: Option<crate::ListDialog>,
    list_menu: Option<(i64, (f32, f32))>,
    delete_list: Option<i64>,
    metadata: Option<crate::MetadataEdit>,
    metadata_too_long: bool,
    delete_song: Option<i64>,
    playlist_name: Query,
    playlist_name_too_long: bool,
    top_inset: f32,
    query_too_long: bool,
    /// The phone's Find lists every song it found; a new query lists the first eight again.
    pub(crate) find_all: bool,
    find_results: bool,
    query_revision: u64,
    revision: u64,
    entry_revision: u64,
    /// The side the page on screen came from: 1 forward (the right), -1 back.
    entry_side: f32,
    player_revision: u64,
    settings_visible: bool,
    app_version: String,
    privacy_visible: bool,
    settings_menu: Option<(crate::SettingsMenu, (f32, f32))>,
    source_menu: Option<(crate::files::Target, (f32, f32))>,
    song_menu: Option<(usize, i64, u64, (f32, f32))>,
    song_lists: bool,
    explored: bool,
    remove_source: Option<crate::files::Target>,
    commands_visible: bool,
    command_query: Query,
    command_too_long: bool,
    shortcuts_visible: bool,
}
impl Default for ShellState {
    fn default() -> Self {
        Self {
            open_swipe: std::cell::Cell::new(None),
            refresh_epoch: 0,
            refresh_wait: std::cell::Cell::new(None),
            refresh_ending: std::cell::Cell::new(false),
            song_window: std::cell::Cell::new(None),
            carried: std::cell::Cell::new(false),
            side_library: std::cell::RefCell::new(pxui::ListState::new()),
            side_lists: std::cell::RefCell::new(pxui::ListState::new()),
            side_route: std::cell::Cell::new(None),
            route: Route::Songs,
            library: Route::Albums,
            page_scroll: scroll::PageScroll::default(),
            history: navigation::History::default(),
            selected: None,
            song_rows: std::cell::RefCell::new(pxui::ListState::new()),
            song_live: std::cell::RefCell::new((Vec::new(), Vec::new())),
            song_table: std::cell::RefCell::new(pxui::TableState::new()),
            folder_table: std::cell::RefCell::new(pxui::TableState::new()),
            folder_columns: std::cell::Cell::new((u64::MAX, [0.0; 6])),
            folder_counts: std::cell::Cell::new((0, 0)),
            song_list: std::cell::Cell::new(0),
            song_marks: (0, None),
            remap_scratch: Vec::new(),
            selecting: false,
            page_menu: None,
            page_lists: false,
            folder_menu: None,
            files_filter: crate::FilesFilter::All,
            add_music: false,
            server_form: None,
            server_password_revision: 0,
            selection_revision: 0,
            panel_visible: true,
            query: Query::default(),
            sort: Sort::Original,
            ascending: true,
            album_sort: crate::browse::AlbumSort::Artist,
            player_expanded: false,
            queue_visible: false,
            playlist_editing: false,
            list_dialog: None,
            list_menu: None,
            delete_list: None,
            metadata: None,
            metadata_too_long: false,
            delete_song: None,
            playlist_name: Query::default(),
            playlist_name_too_long: false,
            top_inset: 0.0,
            query_too_long: false,
            find_all: false,
            find_results: false,
            query_revision: 0,
            revision: 0,
            entry_revision: 1,
            entry_side: 0.0,
            player_revision: 1,
            settings_visible: false,
            app_version: String::new(),
            privacy_visible: false,
            settings_menu: None,
            source_menu: None,
            song_menu: None,
            song_lists: false,
            explored: false,
            remove_source: None,
            commands_visible: false,
            command_query: Query::default(),
            command_too_long: false,
            shortcuts_visible: false,
        }
    }
}
impl ShellState {
    fn open_list_dialog(&mut self, dialog: crate::ListDialog, name: Query) {
        self.list_dialog = Some(dialog);
        self.playlist_name = name;
        self.playlist_name_too_long = false;
        (self.song_menu, self.list_menu, self.source_menu) = (None, None, None);
        (self.page_menu, self.page_lists) = (None, false);
        self.song_lists = false;
        self.settings_menu = None;
        self.commands_visible = false;
        self.shortcuts_visible = false;
    }
    pub fn song_text_window(&self, catalog: &Catalog) -> Option<crate::song_text::Window> {
        self.song_window.get().filter(|window| {
            !self.settings_visible
                && self.collection(catalog).is_some()
                && window.matches(catalog, self.route)
        })
    }
    /// Song ids of the selected rows in displayed order, borrowed for context-menu actions.
    pub fn selected_song_ids<'a>(&'a self, catalog: &'a Catalog) -> impl Iterator<Item = i64> + 'a {
        let ids = self.collection(catalog).map_or(&[][..], |c| &c.ids[..]);
        self.marked_rows().filter_map(move |i| ids.get(i).copied())
    }
    /// The marked rows' positions in order (action time, not frame time: it walks the flags).
    fn marked_rows(&self) -> impl Iterator<Item = usize> + '_ {
        let list = self.song_rows.borrow();
        (0..list.rows.len()).filter(move |&i| list.rows[i] & pxui::ListState::SELECTED != 0)
    }
    /// Saved songs of the marked rows of a folder page, in row order.
    pub fn selected_folder_songs(&self, directory: &crate::files::Directory) -> Vec<i64> {
        self.marked_rows()
            .filter_map(|index| directory.entry(self.files_filter, index)?.song)
            .collect()
    }
    pub fn selecting(&self) -> bool {
        self.selecting
    }
    /// Swift leaves selection mode once a bar action ran; the controller calls this after taking its targets.
    pub fn finish_selecting(&mut self) {
        if self.selecting {
            self.selecting = false;
            self.clear_selection();
            self.selection_revision = self.selection_revision.wrapping_add(1);
        }
    }
    /// How many rows are marked.
    fn marked_count(&self) -> usize {
        self.song_marks.0
    }
    /// The first marked row.
    fn first_marked(&self) -> Option<usize> {
        self.song_marks.1
    }
    /// `song_marks` from the flags, one pass where they changed.
    fn count_marks(&mut self) {
        let rows = &self.song_rows.get_mut().rows;
        let mut marks = (0, None);
        for (i, f) in rows.iter().enumerate() {
            if f & pxui::ListState::SELECTED != 0 {
                marks = (marks.0 + 1, marks.1.or(Some(i)));
            }
        }
        self.song_marks = marks;
    }
    fn clear_selection(&mut self) {
        self.selected = None;
        let list = self.song_rows.get_mut();
        list.rows.fill(0);
        list.anchor = None;
        self.song_marks = (0, None);
    }
    fn select(&mut self, selection: Selection) {
        use pxui::ListState as L;
        let list = self.song_rows.get_mut();
        let fit = |rows: &mut Vec<u8>, len: usize| {
            if rows.len() < len {
                rows.resize(len, 0)
            }
        };
        match selection {
            Selection::Toggle(i) => {
                fit(&mut list.rows, i + 1);
                list.rows[i] ^= L::SELECTED;
                self.selected = (list.rows[i] & L::SELECTED != 0).then_some(i);
                list.anchor = Some(i);
            }
            Selection::All(len) => {
                list.rows.clear();
                list.rows.resize(len, L::SELECTED);
            }
            Selection::Clear => self.clear_selection(),
        }
        self.count_marks();
        self.selection_revision = self.selection_revision.wrapping_add(1);
    }
    /// Whether a source menu, the Add music sheet or the server form is open: they show the files worker's state.
    pub fn source_menu_open(&self) -> bool {
        self.source_menu.is_some() || self.add_music || self.server_form.is_some()
    }

    pub fn files_visible(&self) -> bool {
        self.route == Route::Files && !self.settings_visible
    }
    pub fn set_app_version(&mut self, version: String) {
        self.app_version = crate::clip_owned(version);
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn set_window_inset(&mut self, top: f32) {
        if top.is_finite() && top >= 0.0 && self.top_inset != top {
            self.top_inset = top;
            self.revision = self.revision.wrapping_add(1);
        }
    }
    /// Saves the page's settled scroll after layout, before the frame's intent is applied.
    pub fn capture_scroll(&self, ui: &Ui) {
        self.page_scroll.capture(ui);
    }

    fn shortcuts_available(&self) -> bool {
        !self.commands_visible
            && !self.shortcuts_visible
            && !self.queue_visible
            && !self.playlist_editing
            && self.list_dialog.is_none()
            && self.list_menu.is_none()
            && self.delete_list.is_none()
            && self.metadata.is_none()
            && self.delete_song.is_none()
            && self.song_menu.is_none()
            && self.source_menu.is_none()
            && self.remove_source.is_none()
            && self.server_form.is_none()
    }

    #[cfg(target_os = "ios")]
    pub fn ios_back(&self, ui: &Ui, files: &crate::files::Snapshot) -> Option<Intent> {
        if !self.shortcuts_available() || ui.text_input_focused() {
            return None;
        }
        back_intent(ui, Some(files), self)
    }

    #[cfg(target_os = "ios")]
    pub fn can_scroll_to_top(&self, ui: &Ui) -> bool {
        self.shortcuts_available()
            && !self.settings_visible
            && self.page_menu.is_none()
            && self.folder_menu.is_none()
            && !self.add_music
            && !(self.player_expanded && ui.view_size().width < compact::BREAKPOINT)
            && self.page_scroll.scrollable_page(ui).is_some()
    }

    #[cfg(target_os = "ios")]
    pub fn cancel_scroll_to_top(&mut self) {
        self.page_scroll.cancel_top();
    }

    #[cfg(target_os = "ios")]
    pub fn scrolling_to_top(&self) -> bool {
        self.page_scroll.animating_top()
    }

    #[cfg(target_os = "ios")]
    pub fn scroll_to_top(
        &mut self,
        ui: &mut Ui,
        now: f64,
        requested: bool,
        reduced_motion: bool,
    ) -> bool {
        if !requested && !self.scrolling_to_top() {
            return false;
        }
        if !self.can_scroll_to_top(ui) {
            self.cancel_scroll_to_top();
            return false;
        }
        self.page_scroll
            .scroll_to_top(ui, now, requested, reduced_motion)
    }
    pub fn collection<'a>(&self, catalog: &'a Catalog) -> Option<&'a crate::catalog::Collection> {
        if self.route == Route::Find {
            catalog
                .view
                .as_ref()
                .filter(|view| {
                    view.request.scope == Scope::Find && view.request.query == self.query
                })
                .map(|view| &view.collection)
        } else {
            catalog.collection(self.route)
        }
    }
    pub fn request(&self, catalog: &Catalog) -> Option<Request> {
        Some(Request {
            commands: self.commands_visible.then_some(self.command_query),
            scope: catalog
                .scope(self.route)
                .or_else(|| self.commands_visible.then_some(Scope::Overview))?,
            query: if self.route == Route::Find {
                self.query
            } else {
                Query::default()
            },
            sort: self.sort,
            ascending: self.ascending,
        })
    }

    fn back_route(&self) -> Option<Route> {
        let parent = navigation::parent(self.route)?;
        Some(self.history.last().map_or(parent, |origin| origin.route))
    }

    pub fn refresh(&mut self, previous: &Catalog, next: &Catalog) {
        self.refresh_epoch = self.refresh_epoch.wrapping_add(1);
        let same_commands = match (&previous.commands, &next.commands) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same_commands {
            self.revision = self.revision.wrapping_add(1);
        }
        if previous.same_page(next) {
            return;
        }
        let remap = next.remap.as_ref().expect("worker-prepared catalog remap");
        assert!(
            remap.matches(previous, next),
            "catalog remap must match both pages"
        );
        self.song_menu = None;
        let old = self.route;
        (self.route, self.selected) = remap.resolve(old, self.selected, self.query);
        if navigation::parent(old).is_some() && navigation::parent(self.route).is_none() {
            self.history.clear();
            self.page_scroll.restore(Default::default());
        } else if !std::sync::Arc::ptr_eq(&previous.library, &next.library) {
            self.history.remap(remap);
        }
        // read what the map needs before borrowing the flags: `song_rows` and `remap_scratch` are then disjoint fields
        let (query, len) = (
            self.query,
            self.collection(next).map_or(0, |c| c.rows.len()),
        );
        let map = |i: usize| remap.resolve(old, Some(i), query).1;
        let list = self.song_rows.get_mut();
        if self.route != Route::Files && (list.anchor.is_some() || self.song_marks.0 > 0) {
            let mut moved = std::mem::take(&mut self.remap_scratch);
            moved.clear();
            moved.resize(len, 0);
            for (i, f) in list.rows.iter().enumerate() {
                if f & pxui::ListState::SELECTED != 0
                    && let Some(j) = map(i).filter(|&j| j < moved.len())
                {
                    moved[j] = pxui::ListState::SELECTED;
                }
            }
            self.remap_scratch = std::mem::replace(&mut list.rows, moved);
            list.anchor = list.anchor.and_then(map);
            self.count_marks();
            self.selection_revision = self.selection_revision.wrapping_add(1);
        }
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn apply(&mut self, intent: Intent) -> bool {
        let mut origin = None;
        let intent = match intent {
            Intent::Back => {
                let Some(route) = self.back_route() else {
                    return true;
                };
                origin = self.history.pop();
                Intent::Navigate(route)
            }
            Intent::Navigate(route) => {
                if navigation::parent(route).is_none() {
                    self.history.clear();
                } else if self.route != route {
                    let from = navigation::Origin::capture(self);
                    self.history.push(from);
                }
                intent
            }
            _ => intent,
        };
        // Selection changes rebuild only affected rows, so they skip the shared revision.
        match intent {
            // the widget already wrote the flags and the anchor
            Intent::Selected(index) => {
                self.count_marks();
                // the list's report names the row it acted on; Escape leaves none selected
                self.selected = (self.song_marks.0 > 0).then_some(index);
                self.selection_revision = self.selection_revision.wrapping_add(1);
                return true;
            }
            Intent::Select(selection) => {
                self.select(selection);
                return true;
            }
            Intent::SelectMode(on) => {
                self.selecting = on;
                self.clear_selection();
                self.selection_revision = self.selection_revision.wrapping_add(1);
                self.revision = self.revision.wrapping_add(1);
                return true;
            }
            _ => {}
        }
        if matches!(intent, Intent::Navigate(_) | Intent::Files(_)) {
            self.files_filter = crate::FilesFilter::All;
            self.folder_menu = None;
            // the folder that opened (or a request's next snapshot) starts unselected; the flags are written again
            self.folder_table.get_mut().selection = pxui::ListState::new();
        }
        // Marks index the folder's rows, which another folder replaces.
        if matches!(intent, Intent::Files(_) | Intent::FilesFilter(_))
            && self.selecting
            && self.route == Route::Files
        {
            self.selecting = false;
            self.clear_selection();
            self.selection_revision = self.selection_revision.wrapping_add(1);
        }
        if matches!(
            intent,
            Intent::Navigate(_)
                | Intent::ShowSettings
                | Intent::CloseSettings
                | Intent::ShowPrivacy
                | Intent::ClosePrivacy
        ) {
            self.entry_revision = self.entry_revision.wrapping_add(1);
            self.entry_side = match intent {
                Intent::Navigate(_) if origin.is_some() => -1.0,
                Intent::Navigate(route) => navigation::side(self.route, route),
                Intent::ShowSettings | Intent::ShowPrivacy => 1.0,
                _ => -1.0,
            };
        }
        if matches!(intent, Intent::TogglePlayer) {
            self.player_revision = self.player_revision.wrapping_add(1);
        }
        if matches!(
            intent,
            Intent::Navigate(_)
                | Intent::ShowSettings
                | Intent::ShowQueue
                | Intent::Search(_)
                | Intent::SearchResults(_)
                | Intent::SortBy(_)
        ) {
            self.song_menu = None;
        }
        match intent {
            Intent::ShowCommands => {
                self.commands_visible = true;
                self.command_query = Query::default();
                self.command_too_long = false;
                self.shortcuts_visible = false;
                self.queue_visible = false;
                self.settings_menu = None;
                self.source_menu = None;
                self.song_menu = None;
                self.remove_source = None;
            }
            Intent::CloseCommands => self.commands_visible = false,
            Intent::CommandQuery(query) => {
                self.command_query = query;
                self.command_too_long = false;
            }
            Intent::CommandTooLong => self.command_too_long = true,
            Intent::ShowShortcuts => {
                self.commands_visible = false;
                self.shortcuts_visible = true;
                self.queue_visible = false;
                self.settings_menu = None;
                self.source_menu = None;
                self.song_menu = None;
                self.remove_source = None;
            }
            Intent::CloseShortcuts => self.shortcuts_visible = false,
            Intent::SongMenu(index, id, key, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.song_menu = Some((index, id, key, at));
                    self.song_lists = false;
                    self.settings_menu = None;
                    self.source_menu = None;
                }
            }
            Intent::SongMenuLists => self.song_lists = self.song_menu.is_some(),
            Intent::SelectionLists(index, id, key, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.song_menu = Some((index, id, key, at));
                    self.song_lists = true;
                    (self.settings_menu, self.source_menu) = (None, None);
                }
            }
            Intent::PageMenu(at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.page_menu = Some(at);
                    self.page_lists = false;
                    (self.song_menu, self.list_menu, self.source_menu) = (None, None, None);
                    self.settings_menu = None;
                }
            }
            Intent::PageLists => self.page_lists = self.page_menu.is_some(),
            Intent::PageListChoices(at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.page_menu = Some(at);
                    self.page_lists = true;
                    (self.song_menu, self.list_menu, self.source_menu) = (None, None, None);
                    self.settings_menu = None;
                }
            }
            Intent::NewPageList => {
                self.open_list_dialog(crate::ListDialog::NewPage, Query::default());
            }
            Intent::FolderMenu(entry, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.folder_menu = Some((entry, at));
                    (self.song_menu, self.source_menu) = (None, None);
                }
            }
            Intent::CloseFolderMenu => self.folder_menu = None,
            Intent::ClosePageMenu => {
                self.page_menu = None;
                self.page_lists = false;
            }
            Intent::Page(_) => {
                self.page_menu = None;
                self.page_lists = false;
                self.revision = self.revision.wrapping_add(1);
                return false;
            }
            Intent::FilesFilter(filter) => {
                self.files_filter = filter;
                self.revision = self.revision.wrapping_add(1);
                return true;
            }
            Intent::ShowAddMusic => {
                self.add_music = true;
                self.source_menu = None;
            }
            Intent::ShowAddServer => {
                self.add_music = false;
                self.server_form = Some(Default::default());
                self.server_password_revision = self.server_password_revision.wrapping_add(1);
            }
            Intent::EditServer(form) => {
                self.source_menu = None;
                self.server_form = Some(form);
                self.server_password_revision = self.server_password_revision.wrapping_add(1);
            }
            Intent::EditServerForm(form) => {
                if self.server_form.is_some() {
                    self.server_form = Some(form);
                }
            }
            // The form keeps what was typed until the server accepts it.
            Intent::AddServer(form) => {
                if self.server_form.is_some() {
                    self.server_form = Some(form);
                }
            }
            Intent::CloseSongMenu => {
                self.song_menu = None;
                self.song_lists = false;
            }
            Intent::Navigate(route) => {
                if origin.is_none() && self.route != route {
                    self.page_scroll.restore(Default::default());
                }
                self.explored = true;
                self.commands_visible = false;
                self.shortcuts_visible = false;
                self.source_menu = None;
                self.remove_source = None;
                self.server_form = None;
                self.settings_visible = false;
                self.privacy_visible = false;
                self.settings_menu = None;
                self.player_expanded = false;
                self.route = route;
                let page = navigation::parent(route).unwrap_or(route);
                if matches!(page, Route::Albums | Route::Artists | Route::Songs) {
                    self.library = page;
                }
                self.find_results = false;
                (self.selecting, self.page_menu) = (false, None);
                self.clear_selection();
                self.selection_revision = self.selection_revision.wrapping_add(1);
                self.sort = Sort::Original;
                self.ascending = true;
                if let Some(origin) = origin {
                    origin.restore(self);
                }
            }
            Intent::SortAlbums(sort) => self.album_sort = sort,
            Intent::TogglePanel => self.panel_visible = !self.panel_visible,
            Intent::TogglePlayer => self.player_expanded = !self.player_expanded,
            Intent::ShowQueue => {
                self.source_menu = None;
                self.remove_source = None;
                self.queue_visible = true;
                self.settings_menu = None;
            }
            Intent::CloseQueue => {
                self.queue_visible = false;
                self.playlist_editing = false;
            }
            Intent::NamePlaylist => self.playlist_editing = true,
            Intent::NewList(song) => {
                self.open_list_dialog(crate::ListDialog::New(song), Query::default())
            }
            Intent::RenameListDialog(list, name) => {
                self.open_list_dialog(crate::ListDialog::Rename(list), name)
            }
            Intent::ListMenu(list, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.list_menu = Some((list, at));
                    self.song_menu = None;
                    self.source_menu = None;
                    self.settings_menu = None;
                }
            }
            Intent::CloseListMenu => self.list_menu = None,
            Intent::ConfirmDeleteList(list) => {
                self.delete_list = Some(list);
                (self.list_menu, self.page_menu) = (None, None);
            }
            Intent::CloseDeleteList => self.delete_list = None,
            Intent::OpenMetadata(edit) => {
                self.metadata = Some(edit);
                self.metadata_too_long = false;
                self.song_menu = None;
                self.song_lists = false;
            }
            Intent::MetadataField(index, value) => {
                if let Some(field) = self
                    .metadata
                    .as_mut()
                    .and_then(|edit| edit.field_mut(index))
                {
                    *field = value;
                }
                self.metadata_too_long = false;
                // typing reaches only its dialog (built every frame, in no view): the page behind it stays kept
                return true;
            }
            Intent::MetadataTooLong => {
                self.metadata_too_long = true;
                return true;
            }
            Intent::CloseMetadata => self.metadata = None,
            Intent::ConfirmDeleteSong(song) => {
                self.delete_song = Some(song);
                self.song_menu = None;
                self.song_lists = false;
            }
            Intent::CloseDeleteSong => self.delete_song = None,
            Intent::EditPlaylistName(name) => {
                self.playlist_name = name;
                self.playlist_name_too_long = false;
                return true;
            }
            Intent::PlaylistNameTooLong => {
                self.playlist_name_too_long = true;
                return true;
            }
            Intent::CancelPlaylistName => {
                self.playlist_editing = false;
                self.list_dialog = None;
            }
            Intent::FindShowAll => self.find_all = true,
            Intent::Search(query) => {
                self.page_scroll.restore(Default::default());
                self.find_all = false;
                self.query = query;
                self.clear_selection();
                self.selection_revision = self.selection_revision.wrapping_add(1);
                self.query_too_long = false;
                self.query_revision = self.query_revision.wrapping_add(1);
            }
            Intent::SearchResults(query) => {
                self.apply(Intent::Search(query));
                self.find_results = true;
            }
            Intent::SearchTooLong => {
                self.query_too_long = true;
                self.query_revision = self.query_revision.wrapping_add(1);
            }
            Intent::SortBy(by) => {
                (self.sort, self.ascending) = by.unwrap_or((Sort::Original, true))
            }
            Intent::ShowSettings => {
                self.player_expanded = false;
                self.source_menu = None;
                self.remove_source = None;
                self.settings_visible = true;
                self.privacy_visible = false;
                self.queue_visible = false;
                self.settings_menu = None;
            }
            Intent::CloseSettings => {
                self.settings_visible = false;
                self.privacy_visible = false;
                self.settings_menu = None;
            }
            Intent::ShowPrivacy => {
                self.privacy_visible = true;
                self.settings_menu = None;
            }
            Intent::ClosePrivacy => self.privacy_visible = false,
            Intent::SettingsMenu(menu, at) => {
                self.song_menu = None;
                if at.0.is_finite() && at.1.is_finite() {
                    self.settings_menu = Some((menu, at));
                }
            }
            Intent::CloseSettingsMenu => self.settings_menu = None,
            Intent::SourceMenu(target, at) => {
                self.song_menu = None;
                if at.0.is_finite() && at.1.is_finite() {
                    self.source_menu = Some((target, at));
                    self.settings_menu = None;
                }
            }
            Intent::CloseSourceMenu => {
                self.source_menu = None;
                self.add_music = false;
                self.server_form = None;
            }
            Intent::ConfirmRemoveSource(target) => {
                self.remove_source = Some(target);
                self.source_menu = None;
            }
            Intent::CloseRemoveSource => self.remove_source = None,
            Intent::Setting(_) => {
                self.settings_menu = None;
                self.revision = self.revision.wrapping_add(1);
                return false;
            }
            _ => return false,
        }
        self.revision = self.revision.wrapping_add(1);
        true
    }
}

fn library_revision(player: &PlayerView<'_>, catalog: &Catalog, state: &ShellState) -> u64 {
    crate::hash((
        state.revision,
        (
            state.selection_revision,
            // A held pull to refresh must see the delivery that ends it even when the library is unchanged.
            state.refresh_wait.get().map_or(0, |_| state.refresh_epoch),
        ),
        (
            std::sync::Arc::as_ptr(&catalog.library) as usize,
            catalog.all.is_some(),
        ),
        player.revision,
        (player.current_id, player.playing),
        player.artwork.map_or(0, crate::artwork::Images::revision),
        player.settings,
        (
            player.cache_usage.as_ptr() as usize,
            player.cache_usage.len(),
        ),
        (
            player.settings_message.as_ptr() as usize,
            player.settings_message.len(),
        ),
        (player.message.as_ptr() as usize, player.message.len()),
        if state.files_visible() {
            player.files.map_or(0, |files| files.revision)
        } else {
            0
        },
    ))
}

/// Swift's global shortcuts. Raw scalar queries: routed key vectors allocate.
fn global_shortcut(
    ui: &Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    position: f64,
) -> Option<Intent> {
    use crate::commands::Command;
    // Extra modifiers held at the end of the frame select a different shortcut.
    let command = shortcut_mods(ui);
    let pressed = |key: KeyCode, mods: Mods| {
        let mods = if mods == Mods::META { command } else { mods };
        let exact = [
            (KeyCode::Meta, Mods::META),
            (KeyCode::Alt, Mods::ALT),
            (KeyCode::Shift, Mods::SHIFT),
            (KeyCode::Ctrl, Mods::CTRL),
        ]
        .into_iter()
        .all(|(key, modifier)| modifier == mods || !ui.key_down(key));
        exact
            && (ui.key_pressed(key, mods)
                || mods != Mods::ANY
                    && matches!(key, KeyCode::Char(c) if ui.key_pressed(KeyCode::Char(c.to_ascii_uppercase()), mods)))
    };
    // ⇧⌘O is Add Files. Shift uses the held state, and Command uses the press.
    if ui.key_down(KeyCode::Shift)
        && !ui.key_down(KeyCode::Alt)
        && !ui.key_down(foreign_key(ui))
        && (ui.key_pressed(KeyCode::Char('o'), command)
            || ui.key_pressed(KeyCode::Char('O'), command))
    {
        return Some(Intent::ChooseAudio);
    }
    for action in [
        Command::PlayPause,
        Command::Shuffle,
        Command::Repeat,
        Command::AddMusic,
        Command::Panel,
        Command::Favorite,
    ] {
        let (key, modifier) = action.key()?;
        if pressed(key, modifier) {
            if action == Command::Favorite {
                // No current song: the key is consumed by nothing.
                let id = player.current_id?;
                let on = catalog
                    .row_index(id)
                    .is_some_and(|i| catalog.row(i).favorite);
                return Some(Intent::SetFavorite { song: id, on: !on });
            }
            return Some(match action {
                Command::PlayPause if player.playing => Intent::Pause,
                Command::PlayPause => Intent::Play,
                Command::Shuffle => Intent::Shuffle,
                Command::Repeat => Intent::Repeat,
                // Swift's Command-O is "Add Folder…".
                Command::AddMusic => Intent::ChooseFolder,
                _ => Intent::TogglePanel,
            });
        }
    }
    for (key, intent) in [
        ('f', Intent::Navigate(Route::Find)),
        ('n', Intent::NewList(None)),
        ('1', Intent::Navigate(Route::Albums)),
        ('2', Intent::Navigate(Route::Artists)),
        ('3', Intent::Navigate(Route::Songs)),
    ] {
        if pressed(KeyCode::Char(key), Mods::META) {
            return Some(intent);
        }
    }
    for (key, modifier, intent) in [
        (KeyCode::ArrowLeft, Mods::META, Intent::Previous),
        (KeyCode::ArrowRight, Mods::META, Intent::Next),
        (KeyCode::ArrowLeft, Mods::SHIFT, Intent::Previous),
        (KeyCode::ArrowRight, Mods::SHIFT, Intent::Next),
        (
            KeyCode::ArrowUp,
            Mods::META,
            Intent::Volume((player.volume + 1.0 / 12.0).min(1.0)),
        ),
        (
            KeyCode::ArrowDown,
            Mods::META,
            Intent::Volume((player.volume - 1.0 / 12.0).max(0.0)),
        ),
    ] {
        if pressed(key, modifier) {
            return Some(intent);
        }
    }
    if player.duration > 0.0 {
        for (key, modifier, seconds) in [
            (KeyCode::ArrowLeft, Mods::ANY, -5.0),
            (KeyCode::ArrowRight, Mods::ANY, 5.0),
            (KeyCode::ArrowLeft, Mods::ALT, -30.0),
            (KeyCode::ArrowRight, Mods::ALT, 30.0),
        ] {
            if pressed(key, modifier) {
                let to = ((position + seconds) / player.duration).clamp(0.0, 1.0);
                return Some(Intent::SeekFraction(to));
            }
        }
    }
    None
}

fn back_pressed(ui: &Ui) -> bool {
    ui.key_pressed(KeyCode::Char('['), shortcut_mods(ui))
        && ![KeyCode::Shift, KeyCode::Alt, foreign_key(ui)]
            .into_iter()
            .any(|key| ui.key_down(key))
}

fn back_intent(
    ui: &Ui,
    files: Option<&crate::files::Snapshot>,
    state: &ShellState,
) -> Option<Intent> {
    if state.settings_visible {
        return state
            .settings_menu
            .is_none()
            .then_some(if state.privacy_visible {
                Intent::ClosePrivacy
            } else {
                Intent::CloseSettings
            });
    }
    if state.page_menu.is_some()
        || state.folder_menu.is_some()
        || state.add_music
        || (state.player_expanded && ui.view_size().width < compact::BREAKPOINT)
    {
        return None;
    }
    if state.route == Route::Files {
        Some(files::up(files?.directory.as_ref()?))
    } else {
        state.back_route().map(|_| Intent::Back)
    }
}

/// ⇧⌘N and Delete over the song selection; the songs list itself owns its keys (arrows, Shift ranges, ⌘A, Esc).
fn selection_shortcut(ui: &Ui, catalog: &Catalog, state: &ShellState) -> Option<Intent> {
    if state.marked_count() == 0 {
        return None;
    }
    let down = |key| ui.key_down(key);
    // ⇧⌘N: New List from Selection (the name dialog carries the selected songs).
    if down(KeyCode::Shift)
        && !down(KeyCode::Alt)
        && !down(foreign_key(ui))
        && (ui.key_pressed(KeyCode::Char('n'), shortcut_mods(ui))
            || ui.key_pressed(KeyCode::Char('N'), shortcut_mods(ui)))
    {
        return state
            .selected_song_ids(catalog)
            .next()
            .map(|song| Intent::NewList(Some(song)));
    }
    if ui.key_pressed(KeyCode::Backspace, Mods::ANY)
        && ![KeyCode::Meta, KeyCode::Shift, KeyCode::Alt, KeyCode::Ctrl]
            .into_iter()
            .any(down)
        && let Some(lw_core::context::PlaybackContext::Playlist { id, .. }) =
            state.collection(catalog).map(|c| &*c.context)
    {
        return state
            .selected_song_ids(catalog)
            .next()
            .map(|song| Intent::RemoveFromList { song, list: *id });
    }
    None
}

/// App-wide passive indexing/import banner (Swift's `LWImportStatusBanner`): 36 pt tall,
/// 14 pt horizontal padding, 10 pt gap, paper mono 12 text on ink fill, hit-test passive.
const IMPORT_BANNER_HEIGHT: f32 = 36.0;
const IMPORT_BANNER_NODE: Node = Node::row()
    .w(Size::Fit)
    .h_px(IMPORT_BANNER_HEIGHT)
    .pad_x(14.0)
    .gap(10.0)
    .align(Align::Center)
    .flags(Flags::CLIP)
    .role(Role::Progress)
    .look(INK_FILL);
const IMPORT_BANNER_MARK: Node = Node::column().w_px(6.0).h_px(6.0).look(PAPER_FILL);
const IMPORT_BANNER_LABEL: Label = MONO_12.color(PAPER).role(Role::Unknown);

fn import_banner(ui: &mut Ui, text: &str, top_inset: f32, compact: bool, onboarding: bool) {
    let content = ui.content_rect();
    let max_w = (content.w - 32.0).max(0.0);
    if max_w <= 0.0 {
        return;
    }
    // Swift's `LWImportStatusBanner`: 16 pt from left safe edge, 64 + 16 pt above bottom safe edge
    // (clearing the 72 pt desktop transport by 8 pt); compact clears mini player (63) + divider (1) + nav (54) + 16.
    let bottom_clearance = if compact && !onboarding {
        63.0 + 1.0 + 54.0 + 16.0
    } else {
        64.0 + 16.0
    };
    let x = content.x + 16.0;
    let y = (content.y + content.h - bottom_clearance - IMPORT_BANNER_HEIGHT)
        .max(content.y.max(top_inset));
    let banner = ui.node(
        "import-status-banner",
        IMPORT_BANNER_NODE.max_w(max_w).at(x, y),
    );
    ui.a11y_name(&banner, text);
    ui.within(&banner, &mut |ui| {
        ui.node("mark", IMPORT_BANNER_MARK);
        ui.label(text, IMPORT_BANNER_LABEL);
    });
}

pub fn shell(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    position: f64,
    catalog: &Catalog,
    state: &ShellState,
    intent: &mut Option<Intent>,
) {
    let input_was_focused = ui.text_input_focused();
    // Escape cancels a carry (a list row lifted by its grip puts itself back; a plain held press leaves Escape to the app)
    if ui.key_pressed(KeyCode::Escape, Mods::ANY) {
        ui.cancel_carry();
    }
    if state.commands_visible {
        commands::palette_view(ui, player, catalog, state, intent);
    } else if state.shortcuts_visible {
        commands::shortcuts(
            ui,
            state.top_inset.max(ui.environment().safe_area[0]),
            intent,
        );
    }
    // a later modal is the one on top: over the phone's full-screen player (a modal of the page) its queue sheet and track menu
    // come after the page
    let over_player = state.player_expanded && ui.view_size().width < compact::BREAKPOINT;
    if state.queue_visible && !over_player {
        queue_sheet(ui, player, catalog, state, intent);
    }
    if let Some((menu, at)) = state.settings_menu {
        settings::popup(ui, player, menu, at, intent);
    }
    if let Some((target, at)) = state.source_menu {
        files::popup(ui, player, target, at, intent);
    }
    if let Some((index, id, key, at)) = state.song_menu.filter(|_| !over_player) {
        songs::popup(
            ui,
            catalog,
            state,
            (index, id, key),
            at,
            player.sharing,
            intent,
        );
    }
    if let Some(target) = state.remove_source {
        files::confirm_remove(ui, player, target, intent);
    }
    if let Some(at) = state.page_menu {
        compact::page::menu(ui, catalog, state, at, intent);
    }
    if let Some((entry, at)) = state.folder_menu {
        files::folder_menu(ui, player, entry, at, intent);
    }
    if state.add_music {
        files::add_music(ui, player, intent);
    }
    if let Some(form) = state.server_form {
        files::server_form(ui, player, form, state.server_password_revision, intent);
    }
    if let Some((list, at)) = state.list_menu {
        lists::menu(ui, catalog, list, at, intent);
    }
    if let Some(list) = state.delete_list {
        lists::confirm_delete(ui, catalog, list, intent);
    }
    if let Some(dialog) = state.list_dialog {
        lists::name_dialog(ui, state, dialog, intent);
    }
    if let Some(edit) = state.metadata {
        metadata::editor(ui, state, edit, intent);
    }
    if let Some(song) = state.delete_song {
        metadata::confirm_delete(ui, catalog, song, intent);
    }
    if intent.is_none() && onboarding::needs_start_flag(catalog, player.settings.did_start) {
        *intent = Some(Intent::Setting(lw_core::preferences::Change::DidStart));
    }
    let onboarding = onboarding::wanted(catalog, state, player.settings.did_start);
    let compact = ui.view_size().width < compact::BREAKPOINT;
    let root = if onboarding {
        onboarding::view(
            ui,
            state.top_inset.max(ui.environment().safe_area[0]),
            intent,
        )
    } else if compact {
        state.song_window.set(None);
        compact::view(ui, player, position, catalog, state, intent)
    } else {
        desktop(ui, player, position, catalog, state, intent)
    };
    if let Some(text) = player.files.and_then(crate::files::Snapshot::banner_text) {
        ui.within(&root, &mut |ui| {
            import_banner(ui, text, state.top_inset, compact, onboarding);
        });
    }
    if state.queue_visible && over_player {
        queue_sheet(ui, player, catalog, state, intent);
    }
    if let Some((index, id, key, at)) = state.song_menu.filter(|_| over_player) {
        songs::popup(
            ui,
            catalog,
            state,
            (index, id, key),
            at,
            player.sharing,
            intent,
        );
    }
    if player.file_dragging {
        const TITLE: pxui::Label = pxui::Label::BODY.size(40.0).color(INK);
        const NOTE: pxui::Label = pxui::Label::BODY.size(14.0).color(SECONDARY);
        ui.canvas_over(&root, move |paint, rect| {
            let (x, y, w, h) = (
                rect.x + 12.0,
                rect.y + 12.0,
                (rect.w - 24.0).max(0.0),
                (rect.h - 24.0).max(0.0),
            );
            paint.fill(
                Rect::new(x, y, w, h),
                Fill::new(Rgba::token(PAPER).alpha(240)),
            );
            // Swift's drop border uses six-point dashes and gaps.
            for vertical in [false, true] {
                let length = if vertical { h } else { w };
                for offset in (0..length.ceil() as usize).step_by(12) {
                    let dash = 6.0f32.min(length - offset as f32);
                    if vertical {
                        paint.fill(
                            Rect::new(x, y + offset as f32, 2.0, dash),
                            Fill::new(Rgba::token(INK)),
                        );
                        paint.fill(
                            Rect::new(x + w - 2.0, y + offset as f32, 2.0, dash),
                            Fill::new(Rgba::token(INK)),
                        );
                    } else {
                        paint.fill(
                            Rect::new(x + offset as f32, y, dash, 2.0),
                            Fill::new(Rgba::token(INK)),
                        );
                        paint.fill(
                            Rect::new(x + offset as f32, y + h - 2.0, dash, 2.0),
                            Fill::new(Rgba::token(INK)),
                        );
                    }
                }
            }
            // the first baselines where Swift puts them: 7 pt under the centre (the 40 pt title) and 36.3 pt under it (the note);
            // `text` places the layout top, which the painter's own measure in the drawn style puts `baseline` above them
            for (text, baseline, style) in [
                ("Drop to play", rect.y + rect.h * 0.5 + 7.0, TITLE),
                (
                    "Folders are indexed. Audio files join Added Files.",
                    rect.y + rect.h * 0.5 + 36.3,
                    NOTE,
                ),
            ] {
                let Ok(m) = paint.text_service().measure(text, style, None) else {
                    continue;
                };
                paint.text(
                    pxui::Point::new(rect.x + (rect.w - m.width) * 0.5, baseline - m.baseline),
                    style,
                    0.0,
                    text,
                );
            }
        });
    }
    let settings_shortcut = ui.key_pressed(KeyCode::Char(','), shortcut_mods(ui));
    if !state.commands_visible && !state.shortcuts_visible && settings_shortcut {
        *intent = Some(Intent::ShowSettings);
    }
    if intent.is_none()
        && !input_was_focused
        && !ui.text_input_focused()
        && state.shortcuts_available()
    {
        *intent = if state.settings_visible {
            // Swift's settings page: ⌘[ goes back, to the settings list from privacy.
            back_pressed(ui)
                .then(|| back_intent(ui, player.files, state))
                .flatten()
        } else {
            global_shortcut(ui, player, catalog, position)
                .or_else(|| selection_shortcut(ui, catalog, state))
                .or_else(|| {
                    back_pressed(ui)
                        .then(|| back_intent(ui, player.files, state))
                        .flatten()
                })
        };
    }
    if !state.commands_visible && !state.shortcuts_visible && !state.queue_visible {
        if ui.key_pressed(KeyCode::Char('k'), shortcut_mods(ui))
            || ui.key_pressed(KeyCode::Char('K'), shortcut_mods(ui))
            || (!ui.text_input_focused() && ui.key_pressed(KeyCode::Char('/'), Mods::ANY))
        {
            *intent = Some(Intent::ShowCommands);
        } else if !ui.text_input_focused() && ui.key_pressed(KeyCode::Char('?'), Mods::ANY) {
            *intent = Some(Intent::ShowShortcuts);
        }
    }
    if !state.commands_visible
        && !state.shortcuts_visible
        && state.settings_visible
        && !state.queue_visible
        && ui.key_pressed(KeyCode::Escape, Mods::ANY)
    {
        *intent = Some(if state.settings_menu.is_some() {
            Intent::CloseSettingsMenu
        } else if state.privacy_visible {
            Intent::ClosePrivacy
        } else {
            Intent::CloseSettings
        });
    }
}
mod kit;
#[cfg(test)]
pub(crate) use kit::TIGHT_3;
pub use kit::apply_palette;

/// Whether this window gets the phone's layout.
pub fn compact(ui: &Ui) -> bool {
    ui.view_size().width < compact::BREAKPOINT
}
use kit::*;
pub(crate) use theme::register_bodies;
pub use transport::{next_tick, progress_ticks};
mod theme;
use theme::*;
mod sidebar;
use sidebar::*;
mod header;
mod lists;
mod metadata;
use header::*;
mod now;
use now::*;
mod queue_sheet;
use queue_sheet::*;
mod clock;
pub(crate) use clock::stack_fmt;
use clock::*;
mod transport;
use transport::*;
