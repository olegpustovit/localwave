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
pub(crate) mod artist_page;
mod artists;
mod byline;
pub(crate) mod commands;
mod compact;
mod compact_player;
mod detail;
mod files;
mod files_motion;
mod find;
pub use find::SearchPlayback;
mod action_menu;
mod library_rows;
mod library_tow;
mod lyrics;
mod page_stack;
pub use lyrics::{LyricsAction, NowTab};
mod drag_song;
mod navigation;
mod offline;
mod onboarding;
mod scroll;
mod settings;
mod songs;
mod toast;

pub struct ShellState {
    /// The compact song row whose swipe actions are showing, so swiping another closes it.
    open_swipe: std::cell::Cell<Option<(usize, pxui::Handle)>>,
    swipe_release: std::cell::Cell<Option<compact::list::SwipeRelease>>,
    /// The queue sheet's drag-to-dismiss offset from the previous frame.
    /// Bumped by every catalog delivery; a pull to refresh ends when it moves past the value it saw.
    refresh_epoch: u64,
    refresh_wait: std::cell::Cell<Option<(u64, f64)>>,
    refresh_ending: std::cell::Cell<bool>,
    song_window: std::cell::Cell<Option<crate::song_text::Window>>,
    cover_priority: std::cell::Cell<crate::catalog::CoverPriority>,
    /// A carry was in flight when the last frame ended, so its drop-target views rebuild once more when it ends.
    carried: std::cell::Cell<bool>,
    carry_song: std::cell::Cell<Option<drag_song::Carry>>,
    /// The sidebar's Library and Lists groups, borrowed mutably only for the list call, and the route (`None` in settings) and list
    /// count their rows last showed: a change selects the route's row; a click's own selection holds until the route follows it.
    side_library: std::cell::RefCell<pxui::ListState>,
    side_lists: std::cell::RefCell<pxui::ListState>,
    side_route: std::cell::Cell<Option<(Option<Route>, usize)>>,
    side_groups: std::cell::Cell<[i64; 6]>,
    side_overlay: std::cell::Cell<bool>,
    side_motion: std::cell::Cell<Option<sidebar::Motion>>,
    pinned_shelf: std::cell::Cell<Option<Handle>>,
    side_grid: std::cell::Cell<Option<albums::Grid>>,
    side_grid_slide: std::cell::Cell<Option<albums::GridSlide>>,
    side_grid_views: std::cell::RefCell<albums::ShelfViews>,
    sidebar_pending: std::cell::Cell<Option<(u64, bool)>>,
    sheet_backing: std::cell::Cell<Option<(bool, f64, crate::motion::Glide)>>,
    toast_started: std::cell::Cell<Option<(u64, f64)>>,
    toast_undo_seen: std::cell::Cell<Option<(u64, Query)>>,
    toast_undo_exit: std::cell::Cell<Option<toast::UndoExit>>,
    local_notice: std::cell::Cell<Option<toast::Local>>,
    album_keep: std::cell::Cell<Option<detail::KeepPress>>,
    network_recovery_pressed: std::cell::Cell<bool>,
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
    song_deal: std::cell::RefCell<songs::Deal>,
    /// The songs list's heading: its sort (written from the applied sort before each build) and laid-out widths.
    song_table: std::cell::RefCell<pxui::TableState>,
    song_sort_keys: std::cell::Cell<[i64; 8]>,
    /// The desktop folder table's widths and rows (their flags written per files snapshot, cleared by a files request).
    folder_table: std::cell::RefCell<pxui::TableState>,
    /// The folder table's column widths (Swift's `updateColumnMetrics`) and the files revision they were measured for.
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
    select_motion: std::cell::Cell<(Route, bool, f64)>,
    page_menu: Option<(f32, f32)>,
    page_lists: bool,
    /// Folder options: optional child entry, anchor and whether it is showing list choices.
    folder_menu: Option<(Option<i64>, (f32, f32), bool)>,
    files_filter: crate::FilesFilter,
    add_music: bool,
    add_music_form: std::cell::Cell<Option<bool>>,
    server_form: Option<crate::files::ServerForm>,
    server_password_revision: i64,
    selection_revision: u64,
    pub panel_visible: bool,
    pub query: Query,
    pub sort: Sort,
    pub ascending: bool,
    pub album_sort: crate::browse::AlbumSort,
    artist_controls: artists::Controls,
    artist_filter_focus: std::cell::Cell<bool>,
    artist_sort_sheet: bool,
    artist_projection: std::cell::RefCell<artists::Projection>,
    library_tow: library_tow::Tow,
    pages: page_stack::Pages,
    artist: artist_page::State,
    player_expanded: bool,
    playback: lyrics::Playback,
    queue_visible: bool,
    queue_menu: Option<(i32, i32)>,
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
    find_group: Option<crate::browse::FindGroup>,
    find_results: bool,
    query_revision: u64,
    find_draft: find::Draft,
    find_back_label: Query,
    revision: u64,
    entry_revision: u64,
    /// The side the page on screen came from: 1 forward (the right), -1 back.
    entry_side: f32,
    compact_back_committed: std::cell::Cell<bool>,
    library_inner: bool,
    skip_compact_entry: bool,
    back_folder_origin: bool,
    compact_folder_pending: std::cell::Cell<Option<u64>>,
    player_revision: u64,
    settings_visible: bool,
    first_start_preview: bool,
    first_start_surface: std::cell::Cell<Option<(Handle, Option<f64>)>>,
    app_version: String,
    privacy_visible: bool,
    settings_offset: std::cell::Cell<f32>,
    settings_menu: Option<(crate::SettingsMenu, (f32, f32))>,
    popup_pressed: std::cell::Cell<Option<Rect>>,
    popup_origin: Option<Rect>,
    source_menu: Option<(crate::files::Target, (f32, f32))>,
    song_menu: Option<(usize, i64, u64, (f32, f32))>,
    artist_song_place: Option<crate::SongPlace>,
    song_lists: bool,
    song_menu_step_y: f32,
    track_info: Option<i64>,
    versions_menu: Option<(i64, (f32, f32))>,
    search_versions: Option<i64>,
    explored: bool,
    remove_source: Option<crate::files::Target>,
    commands_visible: bool,
    search_plate: find::SearchPlate,
    command_replies: find::ReplyMotion,
    find_replies: find::ReplyMotion,
    shortcuts_key: std::cell::Cell<Option<Handle>>,
    command_query: Query,
    command_draft: find::Draft,
    command_too_long: bool,
    command_editor_active: std::cell::Cell<bool>,
    command_shelf_cursor: std::cell::Cell<usize>,
    recent_searches: crate::browse::RecentSearches,
    recent_searches_changed: bool,
    listening: find::ResumeHistory,
    find_focus: u64,
    shortcuts_visible: bool,
}
impl Default for ShellState {
    fn default() -> Self {
        Self {
            open_swipe: std::cell::Cell::new(None),
            swipe_release: std::cell::Cell::new(None),
            refresh_epoch: 0,
            refresh_wait: std::cell::Cell::new(None),
            refresh_ending: std::cell::Cell::new(false),
            song_window: std::cell::Cell::new(None),
            cover_priority: Default::default(),
            carried: std::cell::Cell::new(false),
            carry_song: std::cell::Cell::new(None),
            side_library: std::cell::RefCell::new(pxui::ListState::new()),
            side_lists: std::cell::RefCell::new(pxui::ListState::new()),
            side_route: std::cell::Cell::new(None),
            side_groups: std::cell::Cell::new([0; 6]),
            side_overlay: std::cell::Cell::new(false),
            side_motion: std::cell::Cell::new(None),
            pinned_shelf: std::cell::Cell::new(None),
            side_grid: std::cell::Cell::new(None),
            side_grid_slide: std::cell::Cell::new(None),
            side_grid_views: std::cell::RefCell::new(albums::ShelfViews::default()),
            sidebar_pending: std::cell::Cell::new(None),
            sheet_backing: std::cell::Cell::new(None),
            toast_started: std::cell::Cell::new(None),
            toast_undo_seen: std::cell::Cell::new(None),
            toast_undo_exit: std::cell::Cell::new(None),
            local_notice: std::cell::Cell::new(None),
            album_keep: std::cell::Cell::new(None),
            network_recovery_pressed: std::cell::Cell::new(false),
            route: Route::Songs,
            library: Route::Albums,
            page_scroll: scroll::PageScroll::default(),
            history: navigation::History::default(),
            selected: None,
            song_rows: std::cell::RefCell::new(pxui::ListState::new()),
            song_live: std::cell::RefCell::new((Vec::new(), Vec::new())),
            song_table: std::cell::RefCell::new(pxui::TableState::new()),
            song_sort_keys: std::cell::Cell::new([0; 8]),
            song_deal: std::cell::RefCell::default(),
            folder_table: std::cell::RefCell::new(pxui::TableState::new()),
            folder_counts: std::cell::Cell::new((0, 0)),
            song_list: std::cell::Cell::new(0),
            song_marks: (0, None),
            remap_scratch: Vec::new(),
            selecting: false,
            select_motion: std::cell::Cell::new((Route::Albums, false, f64::NEG_INFINITY)),
            page_menu: None,
            page_lists: false,
            folder_menu: None,
            files_filter: crate::FilesFilter::All,
            add_music: false,
            add_music_form: Default::default(),
            server_form: None,
            server_password_revision: 0,
            selection_revision: 0,
            panel_visible: true,
            query: Query::default(),
            sort: Sort::Original,
            ascending: true,
            album_sort: crate::browse::AlbumSort::Artist,
            artist_controls: artists::Controls::default(),
            artist_filter_focus: Default::default(),
            artist_sort_sheet: false,
            artist_projection: std::cell::RefCell::default(),
            library_tow: library_tow::Tow::default(),
            pages: page_stack::Pages::default(),
            artist: artist_page::State::default(),
            player_expanded: false,
            playback: lyrics::Playback::default(),
            queue_visible: false,
            queue_menu: None,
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
            find_group: None,
            find_results: false,
            query_revision: 0,
            find_draft: Default::default(),
            find_back_label: Default::default(),
            revision: 0,
            entry_revision: 1,
            entry_side: 0.0,
            compact_back_committed: std::cell::Cell::new(false),
            skip_compact_entry: false,
            library_inner: false,
            back_folder_origin: false,
            compact_folder_pending: std::cell::Cell::new(None),
            player_revision: 1,
            settings_visible: false,
            first_start_preview: false,
            first_start_surface: Default::default(),
            app_version: String::new(),
            privacy_visible: false,
            settings_offset: Default::default(),
            settings_menu: None,
            popup_pressed: std::cell::Cell::new(None),
            popup_origin: None,
            source_menu: None,
            song_menu: None,
            artist_song_place: None,
            song_lists: false,
            song_menu_step_y: 0.0,
            track_info: None,
            versions_menu: None,
            search_versions: None,
            explored: false,
            remove_source: None,
            commands_visible: false,
            search_plate: Default::default(),
            command_replies: Default::default(),
            find_replies: Default::default(),
            shortcuts_key: Default::default(),
            command_query: Query::default(),
            command_draft: Default::default(),
            command_too_long: false,
            command_editor_active: std::cell::Cell::new(false),
            command_shelf_cursor: Default::default(),
            recent_searches: Default::default(),
            recent_searches_changed: false,
            listening: Default::default(),
            find_focus: 0,
            shortcuts_visible: false,
        }
    }
}
impl ShellState {
    /// Begin the sidebar travel as soon as the settings worker accepts the toggle.
    pub fn preview_sidebar(&self, command: u64, now: f64, saved_hidden: bool) {
        let hidden = !self
            .sidebar_pending
            .get()
            .map_or(saved_hidden, |(_, hidden)| hidden);
        self.sidebar_pending.set(Some((command, hidden)));
        if !self.playback.only_lyrics
            && let Some(motion) = self.side_motion.get().filter(|motion| !motion.narrow)
        {
            self.side_motion.set(Some(motion.toward(!hidden, now)));
        }
    }

    pub fn confirm_sidebar(&self, command: u64) {
        if self
            .sidebar_pending
            .get()
            .is_some_and(|(pending, _)| pending <= command)
        {
            self.sidebar_pending.set(None);
        }
    }

    /// A successful skip can move its art immediately using the immutable queue snapshot.
    pub fn preview_skip(
        &self,
        catalog: &Catalog,
        current: Option<lw_core::queue::Entry>,
        repeat: lw_core::queue::RepeatMode,
        previous: bool,
        accepted: (u64, f64),
    ) {
        let mut track = self.playback.track_turn.get();
        track.skip(catalog, current, repeat, previous, accepted);
        self.playback.track_turn.set(track);
    }

    /// Reconcile the visual preview when the controller has handled the skip.
    pub fn confirm_skip(&self, command: u64, current: Option<lw_core::queue::Entry>) {
        let mut track = self.playback.track_turn.get();
        track.confirm(command, current);
        self.playback.track_turn.set(track);
    }

    fn open_list_dialog(&mut self, dialog: crate::ListDialog, name: Query) {
        self.list_dialog = Some(dialog);
        self.playlist_name = name;
        self.playlist_name_too_long = false;
        (self.song_menu, self.list_menu, self.source_menu) = (None, None, None);
        (self.page_menu, self.page_lists) = (None, false);
        self.folder_menu = None;
        self.song_lists = false;
        self.settings_menu = None;
        self.commands_visible = false;
        self.shortcuts_visible = false;
    }
    pub fn begin_cover_frame(&self, catalog: &Catalog, song: Option<i64>) {
        self.cover_priority.set(Default::default());
        if let Some(album) = song
            .and_then(|id| catalog.row_index(id))
            .and_then(|row| catalog.discovery.track_to_release.get(row))
        {
            self.prioritize_album_cover(catalog, *album);
        }
        if self.settings_visible {
            return;
        }
        match self.route {
            Route::Album(album) => self.prioritize_album_cover(catalog, album),
            Route::Artist(artist) => {
                if let Some(artist) = catalog.discovery.artists.get(artist) {
                    for album in artist
                        .own_releases
                        .iter()
                        .chain(&artist.appears_on)
                        .take(16)
                    {
                        self.prioritize_album_cover(catalog, *album);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn cover_priority(&self, catalog: &Catalog) -> crate::catalog::CoverPriority {
        if let Some(window) = self.song_text_window(catalog)
            && let Some(group) = catalog.collection(window.route())
        {
            for row in window
                .visible_rows()
                .filter_map(|index| group.rows.get(index))
                .take(24)
            {
                if let Some(album) = catalog.discovery.track_to_release.get(*row) {
                    self.prioritize_album_cover(catalog, *album);
                }
            }
        }
        self.cover_priority.get()
    }

    fn prioritize_album_cover(&self, catalog: &Catalog, album: usize) {
        if let Some(release) = catalog.discovery.releases.get(album)
            && !release.has_cover
            && let Some(candidate) = release.remote_cover_song
        {
            let mut queue = self.cover_priority.get();
            if !queue.contains(&Some(candidate))
                && let Some(slot) = queue.iter_mut().find(|item| item.is_none())
            {
                *slot = Some(candidate);
                self.cover_priority.set(queue);
            }
        }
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

    /// The current view needs lyrics, including the status shown in Info.
    pub fn lyrics_visible(&self, width: f32, height: f32) -> bool {
        !self.settings_visible
            && if compact_width(width) {
                self.player_expanded
                    && (matches!(self.playback.phone, NowTab::Lyrics | NowTab::Info)
                        || self.playback.phone_tab_drag.borrow().previews_details())
            } else {
                self.playback.full
                    || (self.panel_visible
                        && lyrics::panel_fits(width, height - self.top_inset - 72.0)
                        && matches!(self.playback.panel, NowTab::Lyrics | NowTab::Info))
            }
    }

    /// Whether a navigation transition still holds the previous page for painting.
    #[doc(hidden)]
    pub fn retains_outgoing_page(&self) -> bool {
        self.pages.travelling()
    }

    #[doc(hidden)]
    pub fn moving_song_columns(&self, now: f64) -> bool {
        self.playback
            .panel_slide
            .get()
            .and_then(|slide| slide.columns(now))
            .is_some()
    }

    #[doc(hidden)]
    pub fn followed_lyric(&self) -> Option<usize> {
        self.playback.followed_line()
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
    /// Sample native touch timestamps for the phone player's release projection.
    pub fn phone_player_input(&mut self, events: &[input::Event], width: f32) {
        if self.player_expanded && compact_width(width) {
            self.playback.phone_tab_drag.get_mut().observe(events);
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
            && self.artist.menu.is_none()
    }

    #[cfg(target_os = "ios")]
    pub fn ios_back(&self, ui: &Ui, files: &crate::files::Snapshot) -> Option<Intent> {
        if !self.shortcuts_available() || ui.text_input_focused() {
            return None;
        }
        back_intent(ui, Some(files), self)
    }

    /// Whether the compact page can supply both sides of the interactive back gesture.
    #[cfg(target_os = "ios")]
    pub fn ios_interactive_back(&self, ui: &Ui, files: &crate::files::Snapshot) -> bool {
        ui.view_size().width < compact::BREAKPOINT
            && compact::back::target(ui, self, Some(files)).is_some()
    }

    /// Drops the folder preview when its browse request could not be accepted.
    #[cfg(target_os = "ios")]
    pub fn cancel_compact_folder_back(&self) {
        self.compact_folder_pending.set(None);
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
    pub fn find_view<'a>(&self, catalog: &'a Catalog) -> Option<&'a crate::catalog::View> {
        if self.route != Route::Find {
            return None;
        }
        catalog
            .view
            .as_deref()
            .filter(|view| view.request.scope == Scope::Find)
            .or_else(|| {
                catalog.last_find.as_deref().filter(|view| {
                    view.request.sort == self.sort && view.request.ascending == self.ascending
                })
            })
            .filter(|view| view.request.query == self.query)
    }

    pub fn collection<'a>(&self, catalog: &'a Catalog) -> Option<&'a crate::catalog::Collection> {
        if self.route == Route::Find {
            self.find_view(catalog).map(|view| &view.collection)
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
        if previous.source_identity != next.source_identity {
            for resume in next.resumed.into_iter().rev().flatten() {
                self.remember_listening(
                    resume.song,
                    resume.position,
                    resume.duration,
                    resume.age_days,
                );
            }
        }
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
        self.artist.refresh();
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

    fn restoring_library_page(&self) -> bool {
        self.skip_compact_entry && self.entry_side <= 0.0
    }

    pub fn apply(&mut self, intent: Intent) -> bool {
        let pressed = self.popup_pressed.take();
        match intent {
            Intent::SongMenu(..)
            | Intent::ArtistSongMenu(..)
            | Intent::SelectionLists(..)
            | Intent::PageMenu(..)
            | Intent::PageListChoices(..)
            | Intent::FolderMenu(..)
            | Intent::ListMenu(..)
            | Intent::SourceMenu(..)
            | Intent::ShowShortcuts
            | Intent::ShowAddMusic => {
                self.popup_origin = pressed;
            }
            Intent::PageLists
            | Intent::FolderLists
            | Intent::NewList(..)
            | Intent::RenameListDialog(..)
            | Intent::ConfirmDeleteList(..)
            | Intent::ConfirmRemoveSource(..)
            | Intent::OpenMetadata(..)
            | Intent::ConfirmDeleteSong(..)
            | Intent::ShowAddServer
            | Intent::EditServer(..) => {
                self.popup_origin = pressed.or(self.popup_origin);
            }
            _ => {}
        }
        let interactive_back = self.compact_back_committed.replace(false)
            && matches!(
                intent,
                Intent::Back | Intent::CloseSettings | Intent::ClosePrivacy
            );
        if let Intent::ShowTrackInfo(song) = intent {
            self.track_info = Some(song);
            self.song_menu = None;
            self.song_lists = false;
            self.entry_revision = self.entry_revision.wrapping_add(1);
            self.revision = self.revision.wrapping_add(1);
            return true;
        }
        if intent == Intent::Back && self.track_info.take().is_some() {
            self.skip_compact_entry = interactive_back;
            self.entry_side = -1.0;
            self.page_scroll.restore(self.page_scroll.position());
            self.entry_revision = self.entry_revision.wrapping_add(1);
            self.revision = self.revision.wrapping_add(1);
            return true;
        }
        if matches!(intent, Intent::Navigate(_) | Intent::ShowSettings) {
            self.track_info = None;
        }
        let mut origin = None;
        let intent = match intent {
            Intent::Back if self.route == Route::Find && self.find_group.is_some() => {
                Intent::FindGroup(None)
            }
            Intent::Back => {
                let Some(route) = self.back_route() else {
                    return true;
                };
                origin = self.history.pop();
                if !interactive_back {
                    self.library_tow.back(self.route);
                }
                Intent::Navigate(route)
            }
            Intent::Navigate(route) => {
                if self.route == Route::Find && navigation::parent(route).is_some() {
                    self.remember_search(self.query);
                }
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
        if let Intent::Lyrics(action) = intent {
            self.song_menu = None;
            self.queue_menu = None;
            self.song_lists = false;
            self.playback
                .apply(action, &mut self.panel_visible, &mut self.player_expanded);
            self.player_revision = self.player_revision.wrapping_add(1);
            return true;
        }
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
            self.artist_sort_sheet = false;
            self.artist_filter_focus.set(false);
            self.entry_revision = self.entry_revision.wrapping_add(1);
            let back =
                origin.is_some() || matches!(intent, Intent::CloseSettings | Intent::ClosePrivacy);
            self.pages.navigate(back, interactive_back);
            self.skip_compact_entry = interactive_back
                || match intent {
                    Intent::Navigate(route) => {
                        navigation::parent(if back { self.route } else { route }).is_some()
                    }
                    _ => false,
                };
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
                self.search_plate.reopen();
                self.commands_visible = true;
                self.command_query = Query::default();
                self.search_versions = None;
                self.command_draft = Default::default();
                self.command_too_long = false;
                self.shortcuts_visible = false;
                self.queue_visible = false;
                self.settings_menu = None;
                self.source_menu = None;
                self.song_menu = None;
                self.remove_source = None;
            }
            Intent::CloseCommands => {
                self.commands_visible = false;
                self.command_editor_active.set(false);
                self.command_shelf_cursor.set(0);
            }
            Intent::CommandQuery(query) => {
                self.command_query = query;
                self.search_versions = None;
                self.command_draft = find::Draft::from_query(query);
                self.command_too_long = false;
                self.versions_menu = None;
            }
            Intent::EditFind { palette, .. } | Intent::DropFindFilter { palette } => {
                let draft = if palette {
                    self.command_draft
                } else {
                    self.find_draft
                };
                let update = match intent {
                    Intent::EditFind { text, .. } => draft.edit(text),
                    _ => draft.remove_last(),
                };
                if let Some((draft, query)) = update {
                    if palette {
                        self.apply(Intent::CommandQuery(query));
                        self.command_draft = draft;
                    } else {
                        self.apply(Intent::Search(query));
                        self.find_draft = draft;
                        self.update_find_back_label();
                    }
                } else if matches!(intent, Intent::EditFind { .. }) {
                    self.apply(if palette {
                        Intent::CommandTooLong
                    } else {
                        Intent::SearchTooLong
                    });
                }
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
            Intent::SongMenu(index, id, _, at) | Intent::ArtistSongMenu(index, id, _, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    let (key, place) = match intent {
                        Intent::SongMenu(_, _, key, _) => (key, None),
                        Intent::ArtistSongMenu(_, _, from, _) => {
                            (artist_page::SONG_MENU, Some(from))
                        }
                        _ => unreachable!(),
                    };
                    self.song_menu = Some((index, id, key, at));
                    self.song_menu_step_y = at.1;
                    self.artist_song_place = place;
                    self.song_lists = false;
                    self.settings_menu = None;
                    self.source_menu = None;
                }
            }
            Intent::SongMenuLists => {
                self.song_lists = self.song_menu.is_some();
                if let Some(row) = pressed {
                    self.song_menu_step_y = row.y;
                }
            }
            Intent::SelectionLists(index, id, key, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.song_menu = Some((index, id, key, at));
                    self.song_menu_step_y = at.1;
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
            Intent::NewAlbumList(song) => {
                self.artist.apply(artist_page::ArtistAction::CloseMenu);
                self.open_list_dialog(crate::ListDialog::NewAlbum(song), Query::default());
            }
            Intent::FolderMenu(entry, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.folder_menu = Some((entry, at, false));
                    (self.song_menu, self.source_menu) = (None, None);
                }
            }
            Intent::FolderLists => {
                if let Some((_, _, lists)) = &mut self.folder_menu {
                    *lists = true;
                }
            }
            Intent::NewFolderList(entry) => {
                self.open_list_dialog(crate::ListDialog::NewFolder(entry), Query::default());
            }
            Intent::CloseFolderMenu => self.folder_menu = None,
            Intent::ClosePageMenu => {
                self.page_menu = None;
                self.page_lists = false;
            }
            Intent::PlayRow(_) | Intent::ShuffleCollection if self.page_menu.is_some() => {
                self.page_menu = None;
                self.page_lists = false;
                self.revision = self.revision.wrapping_add(1);
                return false;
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
                self.server_form = None;
                self.source_menu = None;
            }
            Intent::ShowAddServer => {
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
            Intent::ShowVersions(song, at) => {
                if at.0.is_finite() && at.1.is_finite() {
                    self.versions_menu = Some((song, at));
                    self.song_menu = None;
                    self.song_lists = false;
                }
            }
            Intent::CloseVersions => self.versions_menu = None,
            Intent::ExpandSearchVersions(song) => {
                self.search_versions = (self.search_versions != Some(song)).then_some(song);
            }
            Intent::CloseSongMenu => {
                self.song_menu = None;
                self.song_lists = false;
            }
            Intent::Navigate(route) => {
                self.versions_menu = None;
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
                let library_mode =
                    |route| matches!(route, Route::Albums | Route::Artists | Route::Songs);
                self.library_inner =
                    origin.is_none() && library_mode(self.route) && library_mode(route);
                self.playback.close(&mut self.panel_visible);
                self.route = route;
                let page = navigation::parent(route).unwrap_or(route);
                if matches!(page, Route::Albums | Route::Artists | Route::Songs) {
                    self.library = page;
                }
                self.find_results = false;
                (self.selecting, self.page_menu) = (false, None);
                self.clear_selection();
                self.selection_revision = self.selection_revision.wrapping_add(1);
                self.artist.leave();
                self.sort = Sort::Original;
                self.ascending = true;
                if let Some(origin) = origin {
                    origin.restore(self);
                }
            }
            Intent::Artist(action) => {
                use artist_page::ArtistAction as On;
                if let On::Filtering(show) = action {
                    self.artist_filter_focus.set(show);
                }
                self.song_menu = None;
                if let On::Show(_) = action {
                    self.artist_filter_focus.set(false);
                    let from = navigation::Origin::capture(self);
                    self.history.push(from);
                    self.entry_revision = self.entry_revision.wrapping_add(1);
                    self.entry_side = 1.0;
                }
                if matches!(
                    action,
                    On::Show(_)
                        | On::Sort(_)
                        | On::Filter(_)
                        | On::Filtering(false)
                        | On::OnDevice(_)
                ) {
                    self.page_scroll.restore(Default::default());
                }
                if !self.artist.apply(action) {
                    self.revision = self.revision.wrapping_add(1);
                    return false;
                }
            }
            Intent::SortAlbums(sort) => self.album_sort = sort,
            Intent::ArtistEveryone(all) => {
                self.artist_controls.all = all;
                self.page_scroll.restore(Default::default());
            }
            Intent::ArtistSortSheet(open) => self.artist_sort_sheet = open,
            Intent::ArtistSort(sort, toggle) => {
                self.artist_sort_sheet = false;
                self.artist_controls.reverse = if toggle && self.artist_controls.sort == sort {
                    !self.artist_controls.reverse
                } else {
                    sort != crate::catalog::ArtistSort::Name
                };
                self.artist_controls.sort = sort;
                self.page_scroll.restore(Default::default());
            }
            Intent::ArtistQuery(query) => {
                self.artist_controls.query = query;
                self.page_scroll.restore(Default::default());
            }
            Intent::ArtistFilter(show) => {
                self.artist_filter_focus.set(show);
                self.artist_controls.filter = show;
                if !show && !self.artist_controls.query.as_str().is_empty() {
                    self.artist_controls.query = Query::default();
                    self.page_scroll.restore(Default::default());
                }
            }
            Intent::TogglePanel => {
                self.panel_visible = !self.panel_visible;
                if self.panel_visible {
                    self.playback.panel_reopened();
                }
                self.queue_menu = None;
            }
            Intent::QueueMenu(at) => self.queue_menu = at,
            Intent::SidebarOverlay(open) => {
                self.side_overlay.set(open);
                return true;
            }
            Intent::TogglePlayer => {
                self.player_expanded = !self.player_expanded;
                if !self.player_expanded {
                    self.playback.player_lifted.set(false);
                }
                self.playback.cover();
            }
            Intent::ShowQueue => {
                self.queue_menu = None;
                self.source_menu = None;
                self.remove_source = None;
                self.queue_visible = true;
                self.settings_menu = None;
            }
            Intent::CloseQueue => {
                self.queue_visible = false;
                self.playlist_editing = false;
            }
            Intent::NamePlaylist => {
                self.queue_menu = None;
                self.playlist_editing = true;
            }
            Intent::ClearQueue => {
                self.queue_menu = None;
                return false;
            }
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
            Intent::ListAction(..) => {
                self.list_menu = None;
                self.revision = self.revision.wrapping_add(1);
                return false;
            }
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
            Intent::SearchNavigate(route) => {
                self.search_plate.navigate(route);
                self.remember_search(self.command_query);
                self.apply(Intent::CloseCommands);
                self.apply(Intent::Navigate(route));
            }
            Intent::OpenFindGroup(query, group) => {
                self.apply(Intent::CloseCommands);
                self.apply(Intent::Navigate(Route::Find));
                self.apply(Intent::SearchResults(query));
                self.apply(Intent::FindGroup(Some(group)));
            }
            Intent::FindGroup(group) => {
                self.remember_search(self.query);
                self.find_group = group;
                self.page_scroll.restore(Default::default());
            }
            Intent::FindShowAll => {
                self.remember_search(self.query);
                self.find_all = true;
            }
            Intent::FocusFind => {
                if self.route != Route::Find {
                    self.apply(Intent::Navigate(Route::Find));
                }
                self.find_focus = self.find_focus.wrapping_add(1);
            }
            Intent::ForgetSearches => {
                self.recent_searches.fill(Query::default());
                self.recent_searches_changed = true;
            }
            Intent::RememberSearch(query) => self.remember_search(query),
            Intent::Search(query) => {
                self.page_scroll.restore(Default::default());
                self.find_all = false;
                self.find_group = None;
                self.versions_menu = None;
                self.query = query;
                self.search_versions = None;
                self.find_draft = find::Draft::from_query(query);
                self.update_find_back_label();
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
                self.settings_offset.set(0.0);
                self.first_start_preview = false;
                self.player_expanded = false;
                self.source_menu = None;
                self.remove_source = None;
                self.settings_visible = true;
                self.privacy_visible = false;
                self.queue_visible = false;
                self.settings_menu = None;
            }
            Intent::CloseSettings => {
                self.first_start_preview = false;
                self.settings_visible = false;
                self.privacy_visible = false;
                self.settings_menu = None;
            }
            Intent::ShowFirstStart => self.first_start_preview = self.settings_visible,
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
            state.album_keep.get().map(|press| press.until.to_bits()),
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
        if state.files_visible() || state.settings_visible {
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
        || state.artist.menu.is_some()
        || state.folder_menu.is_some()
        || state.add_music
        || (state.player_expanded && ui.view_size().width < compact::BREAKPOINT)
    {
        return None;
    }
    if state.track_info.is_some() {
        return Some(Intent::Back);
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
    state
        .listening
        .observe(player.current_id, position, player.duration);
    detail::settle_keep(ui, state, catalog);
    let input_was_focused = ui.text_input_focused();
    let phone_find = compact(ui)
        && state.route == Route::Find
        && !state.settings_visible
        && !state.player_expanded
        && !state.selecting;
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
            state.shortcuts_key.get(),
            intent,
        );
    }
    // a later modal is the one on top: over the phone's full-screen player (a modal of the page) its queue sheet and track menu
    // come after the page
    let over_player = state.player_expanded && ui.view_size().width < compact::BREAKPOINT;
    if state.queue_visible && !over_player {
        queue_sheet(ui, player, catalog, state, intent);
    }
    if let Some(at) = state
        .queue_menu
        .filter(|_| state.panel_visible && state.playback.panel == NowTab::Queue && !compact(ui))
    {
        queue_sheet::panel_menu(ui, catalog, at, intent);
    }
    if state.playlist_editing && !state.queue_visible {
        queue_sheet::save_dialog(ui, catalog, state, intent);
    }
    if let Some((menu, at)) = state.settings_menu {
        settings::popup(ui, player, menu, at, intent);
    }
    if let Some((target, at)) = state.source_menu {
        files::popup(ui, player, state, target, at, intent);
    }
    if let Some((index, id, key, at)) = state.song_menu.filter(|_| !over_player) {
        songs::popup(ui, catalog, state, (index, id, key), at, player, intent);
    }
    if let Some((song, at)) = state.versions_menu {
        find::versions(ui, catalog, song, at, intent);
    }
    if let Some(target) = state.remove_source {
        action_menu::form_dialog_plate(ui, state.popup_origin);
        files::confirm_remove(ui, player, target, intent);
    }
    if let Some(at) = state.page_menu {
        compact::page::menu(ui, catalog, state, at, intent);
    }
    artist_page::menu(ui, catalog, state, player, intent);
    if let Some((entry, at, lists)) = state.folder_menu {
        files::folder_menu(ui, catalog, player, entry, at, lists, intent);
    }
    if !state.add_music {
        state.add_music_form.set(None);
    } else if state.server_form.is_none() {
        files::add_music(ui, player, state, intent);
    }
    if let Some(form) = state.server_form {
        if !state.add_music {
            action_menu::card_plate(ui, state.popup_origin, false);
        }
        files::server_form(ui, player, state, form, intent);
    }
    if let Some((list, at)) = state.list_menu {
        lists::menu(ui, catalog, state, list, at, intent);
    }
    if let Some(list) = state.delete_list {
        action_menu::form_dialog_plate(ui, state.popup_origin);
        lists::confirm_delete(ui, catalog, list, intent);
    }
    if let Some(dialog) = state.list_dialog {
        action_menu::form_dialog_plate(ui, state.popup_origin);
        lists::name_dialog(ui, state, dialog, intent);
    }
    if let Some(edit) = state.metadata {
        action_menu::card_plate(ui, state.popup_origin, true);
        metadata::editor(ui, state, edit, intent);
    }
    if let Some(song) = state.delete_song {
        action_menu::card_plate(ui, state.popup_origin, true);
        metadata::confirm_delete(ui, catalog, song, intent);
    }
    if intent.is_none() && onboarding::needs_start_flag(catalog, player.settings.did_start) {
        *intent = Some(Intent::Setting(lw_core::preferences::Change::DidStart));
    }
    let onboarding =
        state.first_start_preview || onboarding::wanted(catalog, state, player.settings.did_start);
    let compact = ui.view_size().width < compact::BREAKPOINT;
    let root = if onboarding {
        onboarding::view(
            ui,
            state.top_inset.max(ui.environment().safe_area[0]),
            state,
            intent,
        )
    } else if compact {
        state.song_window.set(None);
        state.side_overlay.set(false);
        state.side_motion.set(None);
        compact::view(ui, player, position, catalog, state, intent)
    } else {
        desktop(ui, player, position, catalog, state, intent)
    };
    if !onboarding {
        onboarding::leave(ui, state);
    }
    state.search_plate.arrival_paper(ui, &root);
    state
        .library_tow
        .tick(ui, state, &root, catalog, player, intent);
    if compact && state.artist_sort_sheet {
        artists::sort_sheet(ui, state.artist_controls.sort, intent);
    }
    if let Some(text) = player.files.and_then(crate::files::Snapshot::banner_text) {
        ui.within(&root, &mut |ui| {
            import_banner(ui, text, state.top_inset, compact, onboarding);
        });
    }
    if state.queue_visible && over_player {
        queue_sheet(ui, player, catalog, state, intent);
    }
    if let Some((index, id, key, at)) = state.song_menu.filter(|_| over_player) {
        songs::popup(ui, catalog, state, (index, id, key), at, player, intent);
    }
    let recover = state.network_recovery_pressed.replace(false);
    let text = if matches!(intent, Some(Intent::Support | Intent::PrivacyPolicy)) {
        Some((u64::MAX, "Opening a web page"))
    } else if matches!(
        intent,
        Some(Intent::PlayNext(_) | Intent::Page(crate::PageAction::PlayNext))
    ) {
        Some((u64::MAX - 2, "Plays next"))
    } else if recover
        && matches!(
            intent,
            Some(Intent::Setting(
                lw_core::preferences::Change::ToggleNoNetwork
            ))
        )
        && player
            .files
            .is_none_or(|files| files.unreachable_server.is_none())
    {
        Some((u64::MAX - 1, "Online again"))
    } else {
        None
    };
    let keep = if matches!(intent, Some(Intent::Page(crate::PageAction::KeepOffline))) {
        detail::keep_pressed(ui, state, catalog, player).map(|text| (u64::MAX - 3, text))
    } else {
        None
    };
    let notice =
        keep.or_else(|| text.and_then(|(id, text)| Query::new(text).map(|text| (id, text))));
    if let Some((id, text)) = notice {
        state.local_notice.set(Some(toast::Local {
            id,
            text,
            began: ui.now(),
            previous: player.toast.map(|toast| toast.0),
        }));
        state.toast_started.set(None);
    }
    let local = state.local_notice.get();
    let notice = match local.as_ref() {
        Some(local)
            if player.toast.is_none_or(|(id, message, undo)| {
                Some(id) == local.previous || (!undo && message == local.text.as_str())
            }) =>
        {
            (ui.now() - local.began < 2.5).then_some((local.id, local.text.as_str(), false))
        }
        _ => {
            state.local_notice.set(None);
            player.toast
        }
    };
    ui.within(&root, &mut |ui| {
        toast::view(ui, state, notice, compact, intent)
    });
    state.search_plate.shade(
        ui,
        &root,
        if ui.tokens().is_dark() {
            SCRIM_DARK
        } else {
            SCRIM_LIGHT
        },
    );
    if !state.commands_visible || *intent == Some(Intent::CloseCommands) {
        state
            .search_plate
            .leave(ui, &root, Some(state.command_draft.text));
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
    if state.first_start_preview
        && state.shortcuts_available()
        && (ui.key_pressed(KeyCode::Escape, Mods::ANY) || back_pressed(ui))
    {
        *intent = Some(Intent::ShowSettings);
    }
    if !state.commands_visible && !state.shortcuts_visible && settings_shortcut {
        *intent = Some(Intent::ShowSettings);
    }
    if intent.is_none() && state.shortcuts_available() && !state.settings_visible {
        *intent = lyrics::shortcut(ui, player, catalog, state);
    }
    if intent.is_none()
        && !input_was_focused
        && !ui.text_input_focused()
        && !phone_find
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
    let search_chord = [Mods::META, Mods::CTRL].into_iter().any(|mods| {
        ui.key_pressed(KeyCode::Char('k'), mods) || ui.key_pressed(KeyCode::Char('K'), mods)
    });
    if search_chord && state.commands_visible {
        *intent = Some(Intent::CloseCommands);
    } else if !state.commands_visible && !state.shortcuts_visible && !state.queue_visible {
        if search_chord
            || (!phone_find
                && !ui.text_input_focused()
                && ui.key_pressed(KeyCode::Char('/'), Mods::ANY))
        {
            *intent = Some(if compact {
                Intent::FocusFind
            } else {
                Intent::ShowCommands
            });
        } else if !phone_find
            && !ui.text_input_focused()
            && ui.key_pressed(KeyCode::Char('?'), Mods::ANY)
        {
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
    compact_width(ui.view_size().width)
}

/// Whether a window width uses the phone layout, including for host chrome.
pub fn compact_width(width: f32) -> bool {
    width < compact::BREAKPOINT
}
use kit::*;
pub(crate) use theme::register_bodies;
pub use transport::{next_tick, progress_ticks};
mod theme;
use theme::*;
mod header;
mod lists;
mod metadata;
mod sidebar;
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
