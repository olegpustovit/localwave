//! Credits and release facts shared by import, server sync and discovery.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArtistCredit {
    pub id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Credits {
    pub display_artist: String,
    pub artists: Vec<ArtistCredit>,
    pub album_artists: Vec<ArtistCredit>,
    pub remixers: Vec<ArtistCredit>,
    /// Supplied credits already enumerate all remixers, including an explicit empty list.
    pub remixers_complete: bool,
    pub release_types: Vec<ReleaseKind>,
    pub genres: Vec<String>,
    pub release_track_count: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ReleaseKind {
    #[default]
    Album,
    Ep,
    Single,
    Part,
    Compilation,
    Live,
    Remix,
    Soundtrack,
    Other,
}

impl ReleaseKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Album => "Album",
            Self::Ep => "EP",
            Self::Single => "Single",
            Self::Part => "Part of an album",
            Self::Compilation => "Compilation",
            Self::Live => "Live",
            Self::Remix => "Remix",
            Self::Soundtrack => "Soundtrack",
            Self::Other => "Release",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LyricLine {
    pub stanza_start: bool,
    pub start_ms: u64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Lyrics {
    Loading,
    Synced(Vec<LyricLine>),
    Plain(String),
    #[default]
    None,
    Error(String),
}

impl ReleaseKind {
    pub fn from_tag(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "album" => Self::Album,
            "ep" => Self::Ep,
            "single" => Self::Single,
            "part of an album" => Self::Part,
            "compilation" => Self::Compilation,
            "live" => Self::Live,
            "remix" => Self::Remix,
            "soundtrack" => Self::Soundtrack,
            "audiobook" | "spokenword" | "interview" | "dj-mix" | "mixtape/street"
            | "broadcast" | "other" | "release" | "demo" => Self::Other,
            _ => return None,
        })
    }
}

mod credits;
pub use credits::complete_credits;
mod lyrics;
pub use lyrics::{MAX_LYRIC_BYTES, MAX_LYRIC_LINES, embedded_lyrics, parse_lyrics};
mod normalize;
pub use normalize::{alphabetical_key, normalize, normalize_into};
mod storage;
pub(crate) use storage::{store_credits, store_imported_lyrics, store_lyrics};
mod resume;
pub use resume::ResumePosition;
