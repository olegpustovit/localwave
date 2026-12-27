//! Fixed-capacity browse commands; requests never own library storage or allocate in a frame.
pub const MAX_QUERY_BYTES: usize = 1024;
pub const RECENT_SEARCH_LIMIT: usize = 6;
pub type RecentSearches = [Query; RECENT_SEARCH_LIMIT];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Query {
    bytes: [u8; MAX_QUERY_BYTES],
    len: u16,
}
impl Default for Query {
    fn default() -> Self {
        Self {
            bytes: [0; MAX_QUERY_BYTES],
            len: 0,
        }
    }
}
impl Query {
    pub fn new(text: &str) -> Option<Self> {
        if text.len() > MAX_QUERY_BYTES {
            return None;
        }
        let mut query = Self::default();
        query.bytes[..text.len()].copy_from_slice(text.as_bytes());
        query.len = text.len() as u16;
        Some(query)
    }
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("query was copied from UTF-8")
    }
    pub fn has_token(&self, token: &str) -> bool {
        query_tokens(self.as_str()).any(|(word, _)| word.eq_ignore_ascii_case(token))
    }
    pub fn toggle_token(&self, token: &str) -> Option<Self> {
        let remove = self.has_token(token);
        let mut out = Self::default();
        for (word, _) in query_tokens(self.as_str()) {
            if !(remove && word.eq_ignore_ascii_case(token)) && !out.append(word) {
                return None;
            }
        }
        if !remove && !out.append(token) {
            return None;
        }
        Some(out)
    }
    pub(crate) fn append(&mut self, word: &str) -> bool {
        let start = usize::from(self.len);
        let space = usize::from(start != 0);
        let Some(end) = start
            .checked_add(space)
            .and_then(|len| len.checked_add(word.len()))
            .filter(|len| *len <= MAX_QUERY_BYTES)
        else {
            return false;
        };
        if space != 0 {
            self.bytes[start] = b' ';
        }
        self.bytes[start + space..end].copy_from_slice(word.as_bytes());
        self.len = end as u16;
        true
    }
}

pub(crate) fn query_tokens(mut text: &str) -> impl Iterator<Item = (&str, bool)> {
    std::iter::from_fn(move || {
        text = text.trim_start();
        if text.is_empty() {
            return None;
        }
        let mut end = text.find(char::is_whitespace).unwrap_or(text.len());
        if let Some((kind, _)) = text[..end].split_once(":\"")
            && ["by", "remix", "genre"]
                .iter()
                .any(|key| kind.eq_ignore_ascii_case(key))
        {
            let start = kind.len() + 2;
            end = text[start..]
                .find('"')
                .map_or(text.len(), |at| start + at + 1);
        }
        let (word, rest) = text.split_at(end);
        let done = rest.starts_with(char::is_whitespace);
        text = rest;
        Some((word, done))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Collection(u64),
    Find,
    Overview,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Original,
    Title,
    Artist,
    Album,
    Format,
    Duration,
    /// Compact Library order, including punctuation before letters and numbers.
    AlphabeticalTitle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum AlbumSort {
    #[default]
    Artist,
    Year,
    /// The most bytes first.
    Size,
    /// A separate order for the recently added releases on Find.
    Added,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub commands: Option<Query>,
    pub scope: Scope,
    pub query: Query,
    pub sort: Sort,
    pub ascending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FindGroup {
    Artists,
    Releases,
    Songs,
    Remixes,
    Lyrics,
    OtherSongs,
    Lists,
}
impl FindGroup {
    pub(crate) const ALL: [Self; 7] = [
        Self::Artists,
        Self::Releases,
        Self::Songs,
        Self::Remixes,
        Self::Lyrics,
        Self::OtherSongs,
        Self::Lists,
    ];
    pub const fn label(self) -> &'static str {
        match self {
            Self::Artists => "Artists",
            Self::Releases => "Releases",
            Self::Songs => "Songs",
            Self::Remixes => "Remixes",
            Self::Lyrics => "Lyrics",
            Self::OtherSongs => "Other songs",
            Self::Lists => "Lists",
        }
    }
    pub(crate) const fn noun(self) -> &'static str {
        match self {
            Self::Artists => "artists",
            Self::Releases => "releases",
            Self::Songs => "songs",
            Self::Remixes => "remixes",
            Self::Lyrics => "lyrics",
            Self::OtherSongs => "other songs",
            Self::Lists => "lists",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPlayMode {
    Play,
    FromStart,
    Shuffle,
    Next,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_packets_preserve_utf8_and_refuse_oversized_edits_without_allocating() {
        let maximum = "🎵".repeat(MAX_QUERY_BYTES / 4);
        let too_long = format!("{maximum}x");
        mem_sys::local_reset();
        assert_eq!(Query::new(&maximum).unwrap().as_str(), maximum);
        assert!(Query::new(&too_long).is_none());
        assert_eq!(Query::default().as_str(), "");
        let original = Query::new("CAFÉ\tFLAC flac   live").unwrap();
        assert!(original.has_token("flac"));
        assert_eq!(original.toggle_token("flac").unwrap().as_str(), "CAFÉ live");
        assert_eq!(
            original.toggle_token("cloud").unwrap().as_str(),
            "CAFÉ FLAC flac live cloud"
        );
        assert!(Query::new(&maximum).unwrap().toggle_token("flac").is_none());
        assert_eq!(original.as_str(), "CAFÉ\tFLAC flac   live");
        assert_eq!(mem_sys::local_alloc_count(), 0);
    }
}
