//! LocalWave's pxui views. Application state changes are returned as intents.
pub mod artwork;
pub mod browse;
pub mod catalog;
pub mod commands;
pub mod files;
pub mod fonts;
mod icons;
pub mod motion;
pub mod queue;
mod shell;
pub mod song_text;
#[doc(hidden)]
pub mod testing;

/// Longest display string, in bytes, that LocalWave hands to pxui labels and accessible names.
/// User metadata (tags up to 16 MiB, folder names, list names) is clipped to this once, where the
/// worker-built snapshots are made (never per frame, never in the database), at a UTF-8 character
/// boundary and without an ellipsis. pxui itself caps a display string at 64 KiB.
pub const DISPLAY_LIMIT: usize = 1024;

/// `text` clipped to [`DISPLAY_LIMIT`] bytes at a character boundary; borrows, never allocates.
#[inline]
pub fn clip(text: &str) -> &str {
    if text.len() <= DISPLAY_LIMIT {
        return text;
    }
    let mut end = DISPLAY_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `text` clipped in place, for strings a worker owns.
pub fn clip_owned(mut text: String) -> String {
    let end = clip(&text).len();
    text.truncate(end);
    text
}

/// Songs being downloaded for offline use, with each one's steps of `STEPS`. No bytes yet reads 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Downloads(pub [(i64, u8); 8]);
impl Downloads {
    pub const STEPS: u8 = 20;
    /// The song's downloaded steps; `None` while it waits its turn.
    pub fn step(&self, song: i64) -> Option<u8> {
        self.0.iter().find(|(id, _)| *id == song).map(|slot| slot.1)
    }
}

/// pxui's deterministic fast hash of one value (a revision or identity key; not a DoS-resistant map hash).
#[inline]
pub(crate) fn hash<T: std::hash::Hash>(value: T) -> u64 {
    pxui::hash_of(&value)
}
pub use shell::artist_page::{Act, ArtistAction, Opened, Part, SongPlace, Target};
pub use shell::{
    LyricsAction, NowTab, SearchPlayback, ShellState, apply_palette, compact, compact_width,
    next_tick, progress_ticks, shell,
};

pub const FONT: &[u8] = include_bytes!("../../../localwave/Fonts/HostGrotesk.ttf");
pub const MONO: &[u8] = include_bytes!("../../../localwave/Fonts/GeistMono.ttf");
/// The light theme: its tokens, then LocalWave's registered bodies and the looks they rely on (`commands::register` first).
pub const LIGHT: &str = concat!(
    include_str!("../themes/light.theme"),
    include_str!("../themes/app-light.theme")
);
/// The dark theme, as `LIGHT`.
pub const DARK: &str = concat!(
    include_str!("../themes/dark.theme"),
    include_str!("../themes/app-dark.theme")
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsMenu {
    Cache,
    Appearance,
}

/// Multi-selection edits over row positions of the displayed collection (its occurrences).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Selection {
    Toggle(usize),
    /// Every row of a collection with this many rows.
    All(usize),
    Clear,
}

/// Whole-page actions of the compact "…" menu; the controller applies them to the displayed collection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PageAction {
    Play,
    Shuffle,
    PlayNext,
    AddToQueue,
    KeepOffline,
    AddToList(i64),
    /// Playlist "Duplicate": a new list "<name> copy" holding the same songs in order.
    Duplicate,
    /// Album "Show in folder": open the first song's source folder in Files.
    ShowInFolder,
}

/// The compact folder page's availability tabs (Swift: All / Offline / In cloud).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FilesFilter {
    #[default]
    All,
    Offline,
    Cloud,
}

// Fixed UTF-8 packets avoid heap allocations when handing searches or playlist names to the worker.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Navigate(catalog::Route),
    ArtistEveryone(bool),
    ArtistSort(catalog::ArtistSort, bool),
    ArtistSortSheet(bool),
    ArtistQuery(browse::Query),
    ArtistFilter(bool),
    /// An artist's page.
    Artist(ArtistAction),
    Back,
    /// The songs list changed its selection (a click, Command or Shift click, a selection key); row `usize` named the change.
    Selected(usize),
    Select(Selection),
    /// Phone Select mode (rows show checkboxes, a bottom bar acts on the marks); false is Done.
    SelectMode(bool),
    /// The selection bar's Add to list: the song menu's list choices for the first marked row.
    SelectionLists(usize, i64, u64, (f32, f32)),
    /// The compact page "…" menu, its list choices and whole-page actions.
    PageMenu((f32, f32)),
    PageLists,
    /// The deck's Add to list on a folder page: the page menu already showing its list choices.
    PageListChoices((f32, f32)),
    /// The page menu's "New list…": the name dialog, then a list holding the page's (or selection's) songs.
    NewPageList,
    CreatePageList(browse::Query),
    NewAlbumList(i64),
    CreateAlbumList(i64, browse::Query),
    ClosePageMenu,
    /// Folder options for the current page or one of its child folders.
    FolderMenu(Option<i64>, (f32, f32)),
    FolderLists,
    CloseFolderMenu,
    FolderAction(Option<i64>, PageAction),
    NewFolderList(Option<i64>),
    CreateFolderList(Option<i64>, browse::Query),
    PlayEntryFolder(i64),
    ShuffleEntryFolder(i64),
    Page(PageAction),
    /// Play a saved file of the open folder page inside the folder's context.
    PlayFile(i64),
    FilesFilter(FilesFilter),
    ShowAddMusic,
    ShowAddServer,
    EditServer(files::ServerForm),
    EditServerForm(files::ServerForm),
    AddServer(files::ServerForm),
    PlayRow(usize),
    ContinueListening {
        song: i64,
        seconds: f64,
    },
    /// Return over a multi-row selection: play exactly the selected songs in displayed order.
    PlaySelection,
    AppendSong(i64),
    SetFavorite {
        song: i64,
        on: bool,
    },
    PlayNext(i64),
    AddToList {
        song: i64,
        list: i64,
    },
    RemoveFromList {
        song: i64,
        list: i64,
    },
    UndoListEdit(u64),
    KeepOffline(i64),
    RetryDownload(i64),
    RevealSong(i64),
    /// Open the metadata editor prefilled from the row (track menu "Edit info…").
    OpenMetadata(MetadataEdit),
    MetadataField(usize, browse::Query),
    MetadataTooLong,
    CloseMetadata,
    SaveMetadata(MetadataEdit),
    /// Ask before removing the song's library entry; files are never deleted.
    ConfirmDeleteSong(i64),
    CloseDeleteSong,
    DeleteSong(i64),
    /// Share the song (or its selection) from the menu opened at this window point.
    ShareSong(i64, (f32, f32)),
    /// Swap the open track menu for its playlist choices.
    SongMenuLists,
    TogglePins,
    SongMenu(usize, i64, u64, (f32, f32)),
    ArtistSongMenu(usize, i64, SongPlace, (f32, f32)),
    CloseSongMenu,
    ShowTrackInfo(i64),
    ShowVersions(i64, (f32, f32)),
    ExpandSearchVersions(i64),
    CloseVersions,
    TogglePanel,
    SidebarOverlay(bool),
    TogglePlayer,
    Lyrics(LyricsAction),
    RetryLyrics(i64),
    ChooseLyrics(i64),
    PlayLyric {
        song: i64,
        seconds: f64,
    },
    Shuffle,
    ShuffleAll,
    ShuffleDiscovery,
    /// Shuffle the displayed album or artist, keeping its playback context.
    ShuffleCollection,
    SortAlbums(browse::AlbumSort),
    Repeat,
    SeekFraction(f64),
    Volume(f32),
    RefreshLibrary,
    Search(browse::Query),
    /// The phone's Find shows every song it found, past the first eight (Swift's "Show all N songs").
    FindShowAll,
    FindGroup(Option<browse::FindGroup>),
    OpenFindGroup(browse::Query, browse::FindGroup),
    SearchNavigate(catalog::Route),
    PlayFound {
        hit: Option<catalog::SearchHit>,
        group: Option<browse::FindGroup>,
        mode: browse::SearchPlayMode,
    },
    FocusFind,
    ForgetSearches,
    RememberSearch(browse::Query),
    /// Desktop Find as Swift's separate results page (palette "Find"); ⌘F edits the query again.
    SearchResults(browse::Query),
    SearchTooLong,
    ShowCommands,
    CloseCommands,
    CommandQuery(browse::Query),
    EditFind {
        text: browse::Query,
        palette: bool,
    },
    DropFindFilter {
        palette: bool,
    },
    CommandTooLong,
    ActivateCommand(u64),
    PlayCommand(u64),
    ShowShortcuts,
    CloseShortcuts,
    /// Sort the songs by a key and direction (ascending when true); `None` is the original order.
    SortBy(Option<(browse::Sort, bool)>),
    PlayQueue(u64),
    RemoveQueue(u64),
    MoveQueue {
        occurrence: u64,
        before: Option<u64>,
    },
    ClearQueue,
    UndoQueue,
    QueueMenu(Option<(i32, i32)>),
    ShowQueue,
    CloseQueue,
    /// Save the queue as a list (queue sheet).
    NamePlaylist,
    /// Open the standalone name dialog for an empty list, or one holding the menu's song(s).
    NewList(Option<i64>),
    /// Open the name dialog prefilled to rename a list.
    RenameListDialog(i64, browse::Query),
    CreateList {
        name: browse::Query,
        song: Option<i64>,
    },
    RenameList {
        list: i64,
        name: browse::Query,
    },
    ListMenu(i64, (f32, f32)),
    CloseListMenu,
    /// A whole-list action from the sidebar, even when another collection is displayed.
    ListAction(i64, PageAction),
    ConfirmDeleteList(i64),
    CloseDeleteList,
    DeleteList(i64),
    /// Move a row of the displayed list to this final position (drag reorder).
    MoveListRow {
        from: usize,
        to: usize,
    },
    EditPlaylistName(browse::Query),
    PlaylistNameTooLong,
    CancelPlaylistName,
    SaveQueue(browse::Query),
    ShowSettings,
    CloseSettings,
    ShowFirstStart,
    ShowPrivacy,
    ClosePrivacy,
    SettingsMenu(SettingsMenu, (f32, f32)),
    CloseSettingsMenu,
    Setting(lw_core::preferences::Change),
    PrivacyPolicy,
    Support,
    Files(files::Request),
    /// Play or shuffle the open folder page's saved songs, or toggle keeping them offline.
    PlayFolder,
    ShuffleFolder,
    KeepFolder,
    ChooseFolder,
    ChooseAudio,
    /// Show the system audio route picker from the key at this window point.
    AudioRoute((f32, f32)),
    SourceMenu(files::Target, (f32, f32)),
    CloseSourceMenu,
    ReconnectSource(files::Target),
    BackupSource(files::Target),
    ConfirmRemoveSource(files::Target),
    CloseRemoveSource,
}

/// The editable metadata of one song as bounded text packets; year and track stay text until saved.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MetadataEdit {
    pub song: i64,
    pub title: browse::Query,
    pub artist: browse::Query,
    pub album: browse::Query,
    pub album_artist: browse::Query,
    pub year: browse::Query,
    pub track: browse::Query,
}
impl MetadataEdit {
    pub const MAX_NUMBER: i64 = 9999;
    pub fn field_mut(&mut self, index: usize) -> Option<&mut browse::Query> {
        Some(match index {
            0 => &mut self.title,
            1 => &mut self.artist,
            2 => &mut self.album,
            3 => &mut self.album_artist,
            4 => &mut self.year,
            5 => &mut self.track,
            _ => return None,
        })
    }
    /// Blank means unset; otherwise a whole number within 0..=9999.
    fn number(text: &browse::Query) -> Option<Option<i64>> {
        let text = text.as_str().trim();
        if text.is_empty() {
            return Some(None);
        }
        text.parse::<i64>()
            .ok()
            .filter(|n| {
                (0..=Self::MAX_NUMBER).contains(n) && text.bytes().all(|b| b.is_ascii_digit())
            })
            .map(Some)
    }
    /// (year, track) when both fields are valid.
    pub fn numbers(&self) -> Option<(Option<i64>, Option<i64>)> {
        Some((Self::number(&self.year)?, Self::number(&self.track)?))
    }
    /// A song needs an id and a title; numbers must parse.
    pub fn valid(&self) -> bool {
        self.song > 0 && !self.title.as_str().trim().is_empty() && self.numbers().is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListDialog {
    /// New list, optionally holding the track menu's song (and its selection).
    New(Option<i64>),
    /// New list holding the page's songs (compact page menu, folder selection).
    NewPage,
    NewAlbum(i64),
    NewFolder(Option<i64>),
    Rename(i64),
}

/// Stable player data. Advance revision when these facts change; position is a separate shell input.
#[derive(Default)]
pub struct PlayerView<'a> {
    pub downloads: Downloads,
    pub files: Option<&'a files::Snapshot>,
    pub file_dragging: bool,
    pub settings: lw_core::preferences::Settings,
    pub cache_usage: &'a str,
    pub settings_message: &'a str,
    /// A share is being prepared; Swift's `sharing` flag disables Share…
    pub sharing: bool,
    pub artwork: Option<&'a artwork::Images>,
    pub waveform: Option<&'a lw_core::waveform::Peaks>,
    pub revision: u64,
    pub title: &'a str,
    pub context: &'a str,
    /// The queue sheet's "From <context>[ · shuffled]" line, prepared on the worker.
    pub queue_from: &'a str,
    pub message: &'a str,
    pub toast: Option<(u64, &'a str, bool)>,
    pub playing: bool,
    pub waiting: bool,
    pub initialized: bool,
    pub current_id: Option<i64>,
    pub artist: &'a str,
    pub album: &'a str,
    /// Worker-formatted metadata of the current song, when known.
    pub duration: f64,
    pub volume: f32,
    pub shuffled: bool,
    pub repeat: lw_core::queue::RepeatMode,
    /// The platform has the audio route key (iOS's AirPlay picker; Swift's macOS build shows none).
    pub route: bool,
}

#[cfg(test)]
mod tests;

/// The table styles resolved on a test `Ui` (`catalog::TableStyles::resolve`).
#[cfg(test)]
pub(crate) fn test_table_styles() -> catalog::TableStyles {
    catalog::TableStyles::resolve(&test_ui(pxui::Platform::Apple, None, &[FONT, MONO]))
}

/// Creates a test Ui (verifying its views, the debug default) with the LocalWave palette.
#[cfg(test)]
pub(crate) fn test_ui(platform: pxui::Platform, size: Option<i64>, fonts: &[&[u8]]) -> pxui::Ui {
    let fonts: Vec<_> = fonts.iter().map(|bytes| pxui::FontData(bytes)).collect();
    let mut desc = pxui::UiDesc::new(platform).fonts(&fonts);
    if let Some(size) = size {
        desc = desc.font_size(size as f32);
    }
    let mut ui = pxui::Ui::new(&desc).expect("test Ui");
    // The kit's default theme with LocalWave's bodies and their looks, as the app's themes carry them.
    commands::register(&mut ui).unwrap();
    let app = include_str!("../themes/app-light.theme");
    let mut theme = pxui::ThemeHandle::parse(app).unwrap();
    apply_palette(&mut theme, pxui::theme::Tokens::DEFAULT.is_dark());
    ui.set_theme(&theme).unwrap();
    ui
}
