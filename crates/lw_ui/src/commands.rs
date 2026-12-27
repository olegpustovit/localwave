//! Prepare palette suggestions and full ranked queue/context payloads on the worker in the same
//! SQLite snapshot as the page. Keep palette/page requests separate; palette-only changes preserve
//! page identity. Refresh on actual playback starts. Command/album/artist matching preserves
//! accents; songs use localized standard containment. Most Played takes the top 24 positive history
//! counts with stable library-order ties. Frames borrow results and activate only keys matching the
//! current query; playback clones the whole ranked queue, not just visible suggestions. Register
//! the application field body at startup and select it through a cached scoped theme; pxui owns
//! editing.
//!
//! Prepared on the library worker; palette frames borrow labels, actions and the ranked queue.
use crate::{browse::Query, catalog::Route, files::Location};
use lw_core::context::PlaybackContext;
use pxui::{KeyCode, Mods};
use std::sync::Arc;

/// Register once, outside frames, before parsing the themes: LocalWave's bodies (`shell::register_bodies`: the palette's field
/// body, selected only in its retained theme, and the bodies the app themes select).
pub fn register(ui: &mut pxui::Ui) -> Result<(), pxui::Error> {
    crate::shell::register_bodies(ui)?;
    static_items();
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    PlayPause,
    Shuffle,
    Repeat,
    AddMusic,
    Rescan(Location),
    Theme,
    Panel,
    Shortcuts,
    Settings,
    /// Shortcut-only: toggles the playing song, so the palette does not list it.
    Favorite,
}
pub const SEARCH_COMMANDS: [Command; 8] = [
    Command::PlayPause,
    Command::Shuffle,
    Command::Repeat,
    Command::AddMusic,
    Command::Theme,
    Command::Panel,
    Command::Shortcuts,
    Command::Settings,
];

impl Command {
    pub fn label(self) -> &'static str {
        match self {
            Self::PlayPause => "Play / pause",
            Self::Shuffle => "Shuffle on or off",
            Self::Repeat => "Cycle repeat",
            Self::AddMusic => "Add folder or files…",
            Self::Rescan(_) => "Rescan source",
            Self::Theme => "Switch light / dark",
            Self::Panel => "Minimise or restore the player",
            Self::Shortcuts => "Show keyboard shortcuts",
            Self::Settings => "Settings",
            Self::Favorite => "Favorite current song",
        }
    }
    /// Returns the shortcut's `KeyCode` and press-time `Mods`.
    /// `Mods::ANY` accepts a press with any modifier state. `hint` derives from this table.
    pub fn key(self) -> Option<(KeyCode, Mods)> {
        Some(match self {
            Self::PlayPause => (KeyCode::Space, Mods::ANY),
            Self::Shuffle => (KeyCode::Char('s'), Mods::ANY),
            Self::Repeat => (KeyCode::Char('r'), Mods::ANY),
            Self::AddMusic => (KeyCode::Char('o'), Mods::META),
            Self::Panel => (KeyCode::Char('i'), Mods::ANY),
            Self::Shortcuts => (KeyCode::Char('?'), Mods::ANY),
            Self::Settings => (KeyCode::Char(','), Mods::META),
            Self::Favorite => (KeyCode::Char('f'), Mods::NONE),
            _ => return None,
        })
    }
    pub fn hint(self) -> &'static str {
        let Some((key, modifier)) = self.key() else {
            return "";
        };
        match (key, modifier) {
            (KeyCode::Space, _) => "Space",
            (KeyCode::Char('s'), Mods::ANY) => "S",
            (KeyCode::Char('r'), Mods::ANY) => "R",
            (KeyCode::Char('i'), Mods::ANY) => "I",
            (KeyCode::Char('f'), Mods::NONE) => "F",
            (KeyCode::Char('?'), Mods::ANY) => "?",
            (KeyCode::Char('o'), Mods::META) => label("⌘O", "Ctrl+O"),
            (KeyCode::Char(','), Mods::META) => label("⌘,", "Ctrl+,"),
            _ => "",
        }
    }
}

/// Copy that names Apple's keys or apps, and its Linux wording.
pub const fn label(apple: &'static str, linux: &'static str) -> &'static str {
    if cfg!(target_os = "linux") {
        linux
    } else {
        apple
    }
}

/// The app's shortcut modifier: Command on Apple, Control elsewhere.
pub(crate) fn shortcut_mods(ui: &pxui::Ui) -> Mods {
    if ui.platform() == pxui::Platform::Apple {
        Mods::META
    } else {
        Mods::CTRL
    }
}

/// The modifier no shortcut uses on this platform.
pub(crate) fn foreign_key(ui: &pxui::Ui) -> KeyCode {
    if ui.platform() == pxui::Platform::Apple {
        KeyCode::Ctrl
    } else {
        KeyCode::Meta
    }
}

/// Keeps Space as Play / pause off Apple too. There a focused list, and the songs list with nothing
/// focused, takes a plain Space to select its row, but leaves Control chords to the app. Buttons act on
/// Space whatever is held. Call with a frame's events before encoding them.
pub fn keep_space(ui: &pxui::Ui, events: &mut Vec<input::Event>) {
    use input::{Event, Key};
    if ui.platform() == pxui::Platform::Apple || ui.text_input_focused() {
        return;
    }
    let mut control = ui.key_down(KeyCode::Ctrl);
    let mut index = 0;
    while index < events.len() {
        match events[index] {
            Event::KeyPressed(Key::Ctrl) => control = true,
            Event::KeyReleased(Key::Ctrl) | Event::FocusLost => control = false,
            Event::KeyPressed(Key::Space) if !control => {
                events.insert(index, Event::KeyPressed(Key::Ctrl));
                events.insert(index + 2, Event::KeyReleased(Key::Ctrl));
                index += 2;
            }
            _ => {}
        }
        index += 1;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Play(usize),
    Navigate(Route),
    Folder(Location),
    Find,
    Command(Command),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Chevron,
    Queue,
    Person,
    Folder,
    Rows,
}
pub struct Item {
    pub key: u64,
    pub group: &'static str,
    pub label: String,
    pub hint: String,
    pub icon: Icon,
    pub artwork: Option<usize>,
    pub action: Action,
}
impl Item {
    pub fn new(
        group: &'static str,
        label: &str,
        hint: &str,
        icon: Icon,
        artwork: Option<usize>,
        action: Action,
    ) -> Self {
        let (label, hint) = (crate::clip(label), crate::clip(hint));
        let key = crate::hash((group, label, hint, action));
        Self {
            key,
            group,
            label: label.into(),
            hint: hint.into(),
            icon,
            artwork,
            action,
        }
    }
}
pub struct Results {
    pub discovery: crate::catalog::DiscoverySearch,
    pub closest: Arc<[crate::catalog::SearchSuggestion]>,
    pub result_count: String,
    pub query: Query,
    pub items: Vec<Item>,
    pub songs: Arc<[i64]>,
    pub context: Arc<PlaybackContext>,
}

/// The empty-query Commands section without a source-specific Rescan row; built once.
pub fn static_items() -> &'static [Item] {
    static ITEMS: std::sync::OnceLock<Vec<Item>> = std::sync::OnceLock::new();
    ITEMS.get_or_init(|| {
        SEARCH_COMMANDS
            .into_iter()
            .filter(|command| *command != Command::Settings)
            .map(|c| {
                Item::new(
                    "Commands",
                    c.label(),
                    c.hint(),
                    Icon::Chevron,
                    None,
                    Action::Command(c),
                )
            })
            .collect()
    })
}
