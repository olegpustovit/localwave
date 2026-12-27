//! OpenSubsonic request, sync and backup policy. The worker supplies transport and credentials.
use crate::json::{Json, parse};
use lw_core::{
    LibraryRepository, Song, Source,
    import::{UNKNOWN_ALBUM, UNKNOWN_ARTIST, fallback_title},
};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::{self, Read};
use std::net::Ipv6Addr;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub use lw_core::remote::RemoteSong;
mod worker;
pub(in crate::library) use worker::fetch_lyrics;
mod discovery;
pub use worker::BackupSummary;
pub(super) use worker::{Download, delete_password, download, download_to_cache, open_playback};

pub(crate) fn address(source: &Source) -> (&str, &str) {
    let address = source
        .dir_path
        .strip_prefix("https://")
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let host = if address.starts_with('[') {
        address.find(']').map_or(address, |end| &address[..=end])
    } else {
        address.split(':').next().unwrap_or_default()
    };
    (
        if host.is_empty() {
            "Music server"
        } else {
            host
        },
        address,
    )
}

pub trait Remote {
    fn get(&mut self, url: &str) -> io::Result<Vec<u8>>;

    fn covers(&mut self, urls: &[String]) -> Vec<io::Result<Vec<u8>>> {
        urls.iter().map(|url| self.get(url)).collect()
    }
}

pub struct Server {
    pub base: String,
    pub user: String,
    password: String,
}

impl Server {
    pub fn new(url: &str, user: &str, password: String) -> io::Result<Server> {
        let authority = authority(url)?;
        let bad_host = || invalid_input("Expected a valid HTTPS server host and optional port");
        let port = if let Some(ipv6) = authority.strip_prefix('[') {
            let (host, rest) = ipv6.split_once(']').ok_or_else(bad_host)?;
            host.parse::<Ipv6Addr>().map_err(|_| bad_host())?;
            rest
        } else {
            let (host, port) = authority
                .find(':')
                .map_or((authority, ""), |i| authority.split_at(i));
            let host = host.strip_suffix('.').unwrap_or(host);
            if !host.split('.').all(|label| {
                !label.is_empty()
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !label.starts_with('-')
                    && !label.ends_with('-')
            }) {
                return Err(bad_host());
            }
            port
        };
        if !port.is_empty()
            && !port.strip_prefix(':').is_some_and(|s| {
                s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u16>().is_ok_and(|n| n != 0)
            })
        {
            return Err(bad_host());
        }
        if user.trim().is_empty() || user.chars().any(char::is_control) {
            return Err(invalid_input("Expected a server username"));
        }
        Ok(Server {
            base: format!("https://{authority}/"),
            user: user.into(),
            password,
        })
    }

    pub fn from_source(dir_path: &str, password: String) -> io::Result<Server> {
        let (user, host) = authority(dir_path)?
            .split_once('@')
            .ok_or_else(|| invalid_input("Expected a username in the server source"))?;
        Self::new(&format!("https://{host}/"), &decode_user(user)?, password)
    }

    pub fn source_dir(&self) -> String {
        format!("https://{}@{}", percent_encode(&self.user), &self.base[8..])
    }

    pub fn url(&self, method: &str, params: &[(&str, &str)], salt: &str) -> String {
        let token = md5(&[self.password.as_bytes(), salt.as_bytes()].concat());
        let mut url = format!(
            "{}rest/{}?u={}&t={token}&s={}&v=1.16.1&c=LocalWave&f=json",
            self.base,
            percent_encode(method),
            percent_encode(&self.user),
            percent_encode(salt),
        );
        for (key, value) in params {
            write!(url, "&{}={}", percent_encode(key), percent_encode(value)).unwrap();
        }
        url
    }

    pub fn salt() -> io::Result<String> {
        let mut bytes = [0; 8];
        std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        Ok(hex_string(&bytes))
    }
}

fn authority(url: &str) -> io::Result<&str> {
    let bad_url = || invalid_input("Expected an HTTPS server URL without a query or fragment");
    if url.contains(['?', '#', '\\']) || url.chars().any(char::is_control) {
        return Err(bad_url());
    }
    let (scheme, address) = url.split_once("://").ok_or_else(bad_url)?;
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(bad_url());
    }
    Ok(address.split('/').next().unwrap())
}

fn invalid_input(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~".contains(&byte)
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if unreserved(byte) {
            encoded.push(byte as char);
        } else {
            write!(encoded, "%{byte:02X}").unwrap();
        }
    }
    encoded
}

fn decode_user(value: &str) -> io::Result<String> {
    let bad_user = || invalid_input("Invalid username encoding in the server source");
    let mut bytes = value.bytes();
    let mut decoded = Vec::new();
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let mut hex = [0; 2];
                for digit in &mut hex {
                    *digit = bytes
                        .next()
                        .filter(u8::is_ascii_hexdigit)
                        .ok_or_else(bad_user)?;
                }
                decoded.push(u8::from_str_radix(std::str::from_utf8(&hex).unwrap(), 16).unwrap());
            }
            b if unreserved(b) => decoded.push(b),
            _ => return Err(bad_user()),
        }
    }
    String::from_utf8(decoded).map_err(|_| bad_user())
}

fn hex_string(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn md5(input: &[u8]) -> String {
    const SHIFTS: [[u32; 4]; 4] = [
        [7, 12, 17, 22],
        [5, 9, 14, 20],
        [4, 11, 16, 23],
        [6, 10, 15, 21],
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut padded = input.to_vec();
    padded.push(0x80);
    padded.resize(padded.len() + (56 + 64 - padded.len() % 64) % 64, 0);
    padded.extend((input.len() as u64).wrapping_mul(8).to_le_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in padded.as_chunks::<64>().0 {
        let mut words = [0; 16];
        for (word, bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_le_bytes(*bytes);
        }
        let [mut a, mut b, mut c, mut d] = state;
        for (i, constant) in K.into_iter().enumerate() {
            let round = i / 16;
            let (f, word) = match round {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let next = a
                .wrapping_add(f)
                .wrapping_add(constant)
                .wrapping_add(words[word]);
            (a, b, c, d) = (
                d,
                b.wrapping_add(next.rotate_left(SHIFTS[round][i % 4])),
                b,
                c,
            );
        }
        for (state, word) in state.iter_mut().zip([a, b, c, d]) {
            *state = state.wrapping_add(word);
        }
    }
    hex_string(&state.map(u32::to_le_bytes).concat())
}

const PAGE_SIZE: usize = 500;
const MAX_SCAN_BYTES: usize = 128 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct SyncSummary {
    pub songs: usize,
    pub removed: usize,
    pub unchanged: bool,
    pub complete: bool,
}

pub fn sync(
    repository: &mut LibraryRepository,
    source: &Source,
    server: &Server,
    remote: &mut dyn Remote,
    cancelled: &AtomicBool,
    now: f64,
    progress: &mut dyn FnMut(usize, Option<usize>),
) -> io::Result<SyncSummary> {
    let id = source
        .id
        .ok_or_else(|| invalid_input("Unsaved Subsonic source"))?;
    if source.source_type.as_deref() != Some("subsonic") || !now.is_finite() {
        return Err(invalid_input("Invalid Subsonic sync request"));
    }
    if repository.source(id).map_err(super::db)?.as_ref() != Some(source) {
        return Err(invalid_input(
            "This server source changed; reload it and retry",
        ));
    }
    super::check(cancelled)?;
    let cleaned;
    let source = if let Some(message) = source.sync_error.as_deref().and_then(legacy_sync_error) {
        repository
            .set_remote_sync_error(source, Some(&message))
            .map_err(super::db)?;
        cleaned = Source {
            sync_error: Some(message),
            ..source.clone()
        };
        &cleaned
    } else {
        source
    };
    let result = (|| {
        super::check(cancelled)?;
        let ping = response(server, remote, "ping", &[])?;
        let open_subsonic = ping.flag("openSubsonic");
        super::check(cancelled)?;
        let (count, last_scan) = idle_scan_status(repository, server, remote)?;
        super::check(cancelled)?;
        if let (Some(count), Some(last_scan), Some(previous)) =
            (count, last_scan, source.last_synced_at)
            && source.total_paths == Some(count as i64)
            && (previous - last_scan).abs() < 0.0005
            && repository
                .remote_sync_format_is_current(id)
                .map_err(super::db)?
        {
            if source.sync_error.is_some() {
                repository
                    .set_remote_sync_error(source, None)
                    .map_err(super::db)?;
            }
            return Ok(SyncSummary {
                songs: count,
                removed: 0,
                unchanged: true,
                complete: true,
            });
        }

        // shortcut: stage bounded pages without a write lock, use a disk-backed stage for larger catalogs.
        let mut budget = MAX_SCAN_BYTES;
        let mut pages = Vec::new();
        let mut ids = HashSet::new();
        let mut offset = 0;
        let mut songs = 0;
        let mut valid = true;
        let mut album_offset = 0;
        let mut include_albums = open_subsonic;
        let mut albums = std::collections::HashMap::new();
        let mut release_keys = Vec::new();
        let page_size = PAGE_SIZE.to_string();
        loop {
            super::check(cancelled)?;
            let song_at = offset.to_string();
            let album_at = album_offset.to_string();
            let mut params = vec![
                ("query", ""),
                ("songCount", page_size.as_str()),
                ("songOffset", &song_at),
                ("albumCount", if include_albums { &page_size } else { "0" }),
                ("artistCount", "0"),
            ];
            if include_albums {
                params.push(("albumOffset", &album_at));
            }
            let bytes = response_bytes(server, remote, "search3", &params)?;
            charge_scan_bytes(&mut budget, bytes.len())?;
            let result = parse_response(&bytes)?;
            let search = object(&result, "searchResult3")?;
            let rows = match search.get("song") {
                Some(Json::Arr(rows)) if rows.len() <= PAGE_SIZE => rows.as_slice(),
                None => &[],
                _ => return Err(invalid_data("Invalid Subsonic song page")),
            };
            if include_albums {
                let batch = search.items("album");
                let previous = albums.len();
                if batch.len() <= PAGE_SIZE {
                    album_offset += batch.len();
                    albums.extend(batch.iter().filter_map(discovery::album_facts));
                }
                // Some servers cap pages below the requested size or ignore the album offset.
                include_albums = albums.len() > previous;
            }
            if rows.is_empty() {
                // A server can cap the song and album pages differently.
                if include_albums {
                    continue;
                }
                break;
            }
            offset += rows.len();
            let mut page = Vec::with_capacity(rows.len());
            for row in rows {
                let remote_id = row.str("id");
                if !RemoteSong::valid_id(remote_id) {
                    valid = false;
                    continue;
                }
                if !ids.insert(remote_id.to_owned()) {
                    return Err(invalid_data(
                        "Repeated song ID while paging the server library",
                    ));
                }
                if let Some(song) = remote_song(row) {
                    let album = row.str("albumId");
                    if open_subsonic && !album.is_empty() && album.len() <= 4096 {
                        release_keys.push((pages.len(), page.len(), album.to_owned()));
                    }
                    page.push(song);
                } else {
                    // A known unsupported format is harmless unless it replaces a saved track.
                    let suffix = row.str("suffix");
                    valid &= !suffix.is_empty()
                        && suffix.len() <= 16
                        && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
                        && !lw_core::models::supports_audio(&format!("x.{suffix}"))
                        && repository
                            .remote_song_suffix(id, remote_id)
                            .map_err(super::db)?
                            .is_none();
                }
            }
            songs += page.len();
            pages.push(page);
            progress(offset, count);
        }
        for (page, song, id) in release_keys {
            super::check(cancelled)?;
            if let Some(album) = albums.get(&id) {
                discovery::merge_album(&mut pages[page][song].credits, album, &mut budget)?;
            }
        }
        super::check(cancelled)?;
        if idle_scan_status(repository, server, remote)? != (count, last_scan) {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Server library changed during sync. Rescan to try again.",
            ));
        }
        super::check(cancelled)?;
        // A server-wide count can include invisible libraries. An empty or malformed scan
        // cannot prove deletion, even when the response claims that the count matches.
        let complete = valid && songs > 0 && count == Some(offset) && last_scan.is_some();
        let removed = repository
            .publish_remote_scan(
                source,
                &pages,
                offset as i64,
                last_scan.filter(|_| complete),
                now,
                cancelled,
            )
            .map_err(super::db)?
            .ok_or(io::ErrorKind::Interrupted)?;
        Ok(SyncSummary {
            songs,
            removed,
            unchanged: false,
            complete,
        })
    })();
    if let Err(error) = &result {
        super::check(cancelled)?;
        let message = error.to_string();
        if error.kind() != io::ErrorKind::Interrupted
            && source.sync_error.as_deref() != Some(&message)
        {
            let _ = repository.set_remote_sync_error(source, Some(&message));
        }
    }
    result
}

fn idle_scan_status(
    repository: &LibraryRepository,
    server: &Server,
    remote: &mut dyn Remote,
) -> io::Result<(Option<usize>, Option<f64>)> {
    let status = response(server, remote, "getScanStatus", &[])?;
    let scan = object(&status, "scanStatus")?;
    match scan.get("scanning") {
        Some(Json::Bool(false)) => {}
        Some(Json::Bool(true)) => {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Server is still scanning…",
            ));
        }
        _ => return Err(invalid_data("Missing Subsonic scan state")),
    }
    let count = integer(scan, "count").map(|count| count as usize);
    let last_scan = match scan.get("lastScan") {
        Some(Json::Num(time)) if (-62_167_219_200.0..253_402_300_800.0).contains(time) => {
            Some(*time)
        }
        Some(Json::Str(time)) => repository.remote_scan_time(time).map_err(super::db)?,
        _ => None,
    };
    Ok((count, last_scan))
}

fn response(
    server: &Server,
    remote: &mut dyn Remote,
    method: &str,
    params: &[(&str, &str)],
) -> io::Result<Json> {
    parse_response(&response_bytes(server, remote, method, params)?)
}

fn response_bytes(
    server: &Server,
    remote: &mut dyn Remote,
    method: &str,
    params: &[(&str, &str)],
) -> io::Result<Vec<u8>> {
    remote
        .get(&server.url(method, params, &Server::salt()?))
        .map_err(|error| {
            // A transport error may include the signed request address.
            let kind = error.kind();
            let status = error
                .to_string()
                .strip_prefix("HTTP status ")
                .and_then(|code| code.parse::<u16>().ok());
            match (kind, status) {
                (io::ErrorKind::Interrupted, _) => kind.into(),
                (io::ErrorKind::TimedOut, _) => io::Error::new(kind, "Server timed out"),
                (_, Some(status)) => io::Error::new(kind, format!("HTTP status {status}")),
                _ => io::Error::new(kind, "Could not reach the music server"),
            }
        })
}

fn charge_scan_bytes(budget: &mut usize, bytes: usize) -> io::Result<()> {
    *budget = budget
        .checked_sub(bytes)
        .ok_or_else(|| invalid_data("Server catalog exceeds the staging limit"))?;
    Ok(())
}

fn parse_response(bytes: &[u8]) -> io::Result<Json> {
    let text = std::str::from_utf8(bytes).map_err(invalid_data)?;
    let Json::Obj(fields) = parse(text).map_err(invalid_data)? else {
        return Err(invalid_data("Invalid Subsonic response"));
    };
    let response = fields
        .into_iter()
        .find(|(key, _)| key == "subsonic-response")
        .map(|(_, response)| response)
        .ok_or_else(|| invalid_data("Missing subsonic-response"))?;
    match response.str("status") {
        "ok" => Ok(response),
        "failed" => {
            let error = object(&response, "error")?;
            Err(io::Error::other(server_error_message(integer(
                error, "code",
            ))))
        }
        _ => Err(invalid_data("Invalid Subsonic response status")),
    }
}

fn server_error_message(code: Option<i64>) -> String {
    match code {
        Some(40) => "Subsonic error 40: Wrong username or password".into(),
        Some(code) => format!("Subsonic error {code}: The server rejected the request"),
        None => "The music server rejected the request".into(),
    }
}

/// Older versions saved protocol error messages verbatim after this prefix.
pub(crate) fn legacy_sync_error(message: &str) -> Option<String> {
    let (code, _) = message.strip_prefix("Subsonic error")?.split_once(':')?;
    let code = code
        .strip_prefix(' ')
        .and_then(|code| code.parse::<i64>().ok());
    let safe = server_error_message(code);
    (safe != message).then_some(safe)
}

fn invalid_data(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

fn object<'a>(parent: &'a Json, field: &str) -> io::Result<&'a Json> {
    parent
        .get(field)
        .filter(|child| matches!(child, Json::Obj(_)))
        .ok_or_else(|| invalid_data(format!("Missing or invalid Subsonic {field}")))
}

fn nonempty(value: &str) -> Option<&str> {
    (!value.trim().is_empty()).then_some(value)
}

fn number(object: &Json, key: &str) -> Option<f64> {
    match object.get(key) {
        Some(Json::Num(n)) if *n >= 0.0 => Some(*n),
        _ => None,
    }
}

fn integer(object: &Json, key: &str) -> Option<i64> {
    number(object, key)
        .filter(|n| n.fract() == 0.0 && *n < i64::MAX as f64)
        .map(|n| n as i64)
}

fn remote_song(row: &Json) -> Option<RemoteSong> {
    let id = row.str("id");
    let path = nonempty(row.str("path"));
    let name = path.and_then(|path| path.rsplit(['/', '\\']).find(|s| !s.is_empty()));
    let artist_tag = row.str("artist");
    let album_tag = row.str("album");
    let unknown_artist = "[Unknown Artist]";
    let unknown_album = "[Unknown Album]";
    let artist = nonempty(artist_tag)
        .filter(|&value| value != unknown_artist)
        .unwrap_or(UNKNOWN_ARTIST);
    let album = nonempty(album_tag)
        .filter(|&value| value != unknown_album)
        .unwrap_or(UNKNOWN_ALBUM);
    let album_artist = [row.str("albumArtist"), row.str("displayAlbumArtist")]
        .into_iter()
        .find_map(|value| nonempty(value).filter(|&value| value != unknown_artist))
        .unwrap_or(artist);
    // Navidrome can synthesize the title from the raw filename stem for untagged files.
    let untagged = artist_tag == unknown_artist && album_tag == unknown_album;
    let title = nonempty(row.str("title"))
        .filter(|title| {
            !untagged || name.and_then(|name| Path::new(name).file_stem()?.to_str()) != Some(*title)
        })
        .unwrap_or_else(|| fallback_title(name.unwrap_or(id)));
    let size = match row.get("size") {
        None | Some(Json::Null) => None,
        _ => Some(integer(row, "size")?),
    };
    let song = RemoteSong {
        credits: discovery::credits(row),
        id: id.into(),
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        album_artist: album_artist.into(),
        track: integer(row, "track"),
        disc_number: integer(row, "discNumber"),
        year: integer(row, "year"),
        duration: number(row, "duration"),
        size,
        suffix: row.str("suffix").to_ascii_lowercase(),
        sampling_rate: number(row, "samplingRate"),
        bit_depth: integer(row, "bitDepth"),
        bitrate_kbps: integer(row, "bitRate").filter(|&value| value > 0),
        cover_art: nonempty(row.str("coverArt")).map(str::to_owned),
        path: path.map(str::to_owned),
    };
    song.is_supported().then_some(song)
}

pub fn backup_candidates(repository: &LibraryRepository, source_id: i64) -> io::Result<Vec<Song>> {
    repository
        .remote_backup_candidates(source_id)
        .map_err(super::db)
}

pub fn backup_path(song: &Song, file_name: &str) -> PathBuf {
    let artist = nonempty(&song.album_artist)
        .or_else(|| nonempty(&song.artist))
        .unwrap_or("Unknown Artist");
    let album = nonempty(&song.album).unwrap_or("Unknown Album");
    [
        clean_component(artist, false),
        clean_component(album, false),
        clean_component(file_name, true),
    ]
    .into_iter()
    .collect()
}

fn clean_component(value: &str, keep_extension: bool) -> String {
    const MAX: usize = 120;
    let cleaned: String = value
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches(['.', ' ']);
    let (stem, extension) = if keep_extension {
        let stem = Path::new(cleaned)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(cleaned);
        (stem, &cleaned[stem.len()..])
    } else {
        (cleaned, "")
    };
    let mut extension = truncate(extension, MAX - 1).trim_end_matches(['.', ' ']);
    let mut stem = truncate(stem, MAX - extension.len());
    let base = stem.split('.').next().unwrap().trim_end_matches(' ');
    let upper = base.to_ascii_uppercase();
    let reserved = matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || upper
            .strip_prefix("COM")
            .or_else(|| upper.strip_prefix("LPT"))
            .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']));
    if reserved {
        extension = truncate(extension, MAX - base.len() - 1).trim_end_matches(['.', ' ']);
        stem = truncate(stem, MAX - extension.len() - 1);
    }
    let stem = if stem.is_empty() { "_" } else { stem };
    let mut name = format!("{stem}{extension}");
    if reserved {
        name.insert(base.len(), '_');
    }
    name.truncate(name.trim_end_matches(['.', ' ']).len());
    name
}

fn truncate(text: &str, max_bytes: usize) -> &str {
    &text[..text.floor_char_boundary(max_bytes)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_core::{
        FileAvailability, FileState, SourcePath,
        import::{Audio, FileInfo, ImportIO},
        song_key,
    };
    use std::{collections::VecDeque, sync::atomic::Ordering};

    const PING: &str = r#"{"subsonic-response":{"status":"ok"}}"#;
    const NAVIDROME: &str = include_str!("../../fixtures/navidrome-search3.json");
    const EMPTY_PAGE: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#;
    const SCANNING: &str = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":true,"count":1,"lastScan":1}}}"#;
    const SONG: &str = r#"{"id":"remote-1","title":"Local track","artist":"Artist","album":"Album","suffix":"FLAC"}"#;
    const OTHER: &str = r#"{"id":"remote_2","path":"C:\\Music\\02 - Video.wav","suffix":"wav","duration":123,"size":2048,"albumArtist":"Performer","displayAlbumArtist":"Fallback"}"#;

    #[derive(Default)]
    struct Stub {
        replies: VecDeque<String>,
        requests: Vec<String>,
    }

    impl Stub {
        fn scan(count: usize, last_scan: &str, pages: &[&str]) -> Self {
            let status = format!(
                r#"{{"subsonic-response":{{"status":"ok","scanStatus":{{"scanning":false,"count":{count},"lastScan":{last_scan}}}}}}}"#
            );
            let replies = [PING.into(), status.clone()]
                .into_iter()
                .chain(pages.iter().copied().map(str::to_owned))
                .chain([EMPTY_PAGE.into(), status])
                .collect();
            Self {
                replies,
                ..Self::default()
            }
        }
    }

    impl Remote for Stub {
        fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
            self.requests.push(url.into());
            self.replies
                .pop_front()
                .map(String::into_bytes)
                .ok_or_else(|| io::Error::other("Unexpected request"))
        }
    }

    fn page(songs: &[&str]) -> String {
        format!(
            r#"{{"subsonic-response":{{"status":"ok","searchResult3":{{"song":[{}]}}}}}}"#,
            songs.join(",")
        )
    }

    fn setup() -> (LibraryRepository, Source, Server) {
        let repository = LibraryRepository::open(":memory:").unwrap();
        let server = Server::new("https://example.test/", "music", "sesame".into()).unwrap();
        let source = repository
            .create_source(&Source {
                dir_path: server.source_dir(),
                source_type: Some("subsonic".into()),
                ..Source::default()
            })
            .unwrap();
        (repository, source, server)
    }

    fn sync_now(
        repo: &mut LibraryRepository,
        source: &Source,
        server: &Server,
        remote: &mut dyn Remote,
    ) -> io::Result<SyncSummary> {
        sync(
            repo,
            source,
            server,
            remote,
            &AtomicBool::new(false),
            500.0,
            &mut |_, _| {},
        )
    }

    #[test]
    fn md5_matches_rfc1321_and_subsonic_vectors() {
        for (input, digest) in [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("a", "0cc175b9c0f1b6a831c399e269772661"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
            (
                "abcdefghijklmnopqrstuvwxyz",
                "c3fcd3d76192e4007dfb496cca67e13b",
            ),
            (
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                "d174ab98d277d9f5a5611c2c9f419d9f",
            ),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                "57edf4a22be3c955ac49da2e2107b67a",
            ),
            ("sesamec19b2d", "26719a1196d2a940705a59634eb18eab"),
        ] {
            assert_eq!(md5(input.as_bytes()), digest);
        }
        let salt = Server::salt().unwrap();
        assert_eq!(salt.len(), 16);
        assert!(
            salt.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
    }

    #[test]
    fn server_urls_validate_authority_round_trip_user_and_encode_arguments() {
        let server = Server::new("HTTPS://[::1]:4533/music/", "a@b: é", "sesame".into()).unwrap();
        assert_eq!(server.base, "https://[::1]:4533/");
        assert_eq!(server.source_dir(), "https://a%40b%3A%20%C3%A9@[::1]:4533/");
        let restored = Server::from_source(&server.source_dir(), "sesame".into()).unwrap();
        assert_eq!(restored.user, server.user);
        assert_eq!(restored.base, server.base);
        assert_eq!(
            restored.url("download", &[("id", "a/b &😀")], "c19b2d"),
            "https://[::1]:4533/rest/download?u=a%40b%3A%20%C3%A9&t=26719a1196d2a940705a59634eb18eab&s=c19b2d&v=1.16.1&c=LocalWave&f=json&id=a%2Fb%20%26%F0%9F%98%80"
        );
        for url in [
            "http://host",
            "https:///path",
            "https://user:pass@host/",
            "https://host?x",
            "https://host/#x",
            "https://host:65536/",
            "https://host:/",
            "https://:443/",
            "https://[not-ip]/",
            "https://[::1]x/",
            "https://host\\other/",
        ] {
            assert!(Server::new(url, "user", String::new()).is_err(), "{url}");
        }
        assert!(Server::new("https://host/", "", String::new()).is_err());
        for path in [
            "https://host/",
            "https://@host/",
            "https://u:pass@host/",
            "https://u%z0@host/",
            "https://u%FF@host/",
            "https://u@other@host/",
        ] {
            assert!(Server::from_source(path, String::new()).is_err(), "{path}");
        }
    }

    #[test]
    fn sync_redacts_legacy_protocol_errors_and_transport_errors() {
        const ADDRESS: &str = "https://example.test/rest/ping?u=fixture&t=private&s=salt";
        struct FailedRequest(io::ErrorKind);
        impl Remote for FailedRequest {
            fn get(&mut self, _: &str) -> io::Result<Vec<u8>> {
                Err(io::Error::new(self.0, ADDRESS))
            }
        }
        let (mut repo, source, server) = setup();
        let id = source.id.unwrap();
        let legacy = format!("Subsonic error 41: Login failed at {ADDRESS}");
        let safe = "Subsonic error 41: The server rejected the request";
        assert_eq!(legacy_sync_error(&legacy).as_deref(), Some(safe));
        assert!(legacy_sync_error(safe).is_none());
        repo.set_remote_sync_error(&source, Some(&legacy)).unwrap();
        let source = repo.source(id).unwrap().unwrap();
        let error = sync_now(
            &mut repo,
            &source,
            &server,
            &mut FailedRequest(io::ErrorKind::Interrupted),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(!error.to_string().contains(ADDRESS));
        let source = repo.source(id).unwrap().unwrap();
        assert_eq!(source.sync_error.as_deref(), Some(safe));
        let error = sync_now(
            &mut repo,
            &source,
            &server,
            &mut FailedRequest(io::ErrorKind::HostUnreachable),
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::HostUnreachable);
        assert_eq!(error.to_string(), "Could not reach the music server");
        assert_eq!(
            repo.source(id).unwrap().unwrap().sync_error.as_deref(),
            Some("Could not reach the music server")
        );
        let failure = format!(
            r#"{{"subsonic-response":{{"status":"failed","error":{{"message":"{ADDRESS}"}}}}}}"#
        );
        assert_eq!(
            parse_response(failure.as_bytes()).unwrap_err().to_string(),
            "The music server rejected the request"
        );
    }

    #[test]
    fn server_error_and_untrusted_json_leave_the_catalog_untouched() {
        let (mut repo, source, server) = setup();
        let failure = r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Denied https://example.test/rest/ping?u=fixture&t=private&s=salt"}}}"#;
        let mut remote = Stub {
            replies: [failure.into()].into(),
            ..Stub::default()
        };
        assert_eq!(
            sync_now(&mut repo, &source, &server, &mut remote)
                .unwrap_err()
                .to_string(),
            "Subsonic error 40: Wrong username or password"
        );
        let id = source.id.unwrap();
        assert_eq!(
            repo.source(id).unwrap().unwrap().sync_error.as_deref(),
            Some("Subsonic error 40: Wrong username or password")
        );
        let deep = format!("{}null{}", "[".repeat(65), "]".repeat(65));
        for body in [
            "{\"bad\":]}",
            deep.as_str(),
            PING,
            r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":42}}}"#,
        ] {
            let current = repo.source(id).unwrap().unwrap();
            let mut remote = Stub::scan(1, "1", &[body]);
            assert_eq!(
                sync_now(&mut repo, &current, &server, &mut remote)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(repo.song_count("").unwrap(), 0);
            assert_eq!(repo.source(id).unwrap().unwrap().last_synced_at, None);
        }
    }

    #[test]
    fn parses_real_navidrome_metadata_and_filters_unusable_songs() {
        let (mut repo, source, server) = setup();
        let mut remote = Stub::scan(2, "2", &[NAVIDROME]);
        let summary = sync_now(&mut repo, &source, &server, &mut remote).unwrap();
        assert_eq!(summary.songs, 2);
        let id = source.id.unwrap();
        let first = repo
            .song_at_source_path(id, "24mrCYwwVoFWZqwIFpN67r")
            .unwrap()
            .unwrap();
        assert_eq!(first.artist, "Unknown Artist");
        assert_eq!(first.album, "Unknown Album");
        assert_eq!(first.album_artist, "Unknown Artist");
        let song = repo
            .song_at_source_path(id, "08Qj2aBVTHhOjQd0t09nna")
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                song.album_artist.as_str(),
                song.album.as_str(),
                song.title.as_str()
            ),
            ("Test Ensemble", "Import Test", "FLAC Fixture")
        );
        assert_eq!(
            (song.track_number, song.disc_number, song.release_year),
            (Some(3), Some(2), Some(2026))
        );
        assert_eq!(
            (song.sample_rate, song.bit_depth, song.file_size),
            (Some(44100.0), Some(16), Some(11114))
        );
        assert_eq!(song.file_extension.as_deref(), Some("flac"));
        let doc = parse(NAVIDROME).unwrap();
        let rows = doc
            .get("subsonic-response")
            .unwrap()
            .get("searchResult3")
            .unwrap()
            .items("song");
        let parsed = remote_song(&rows[1]).unwrap();
        assert_eq!(
            parsed.cover_art.as_deref(),
            Some("dc-3GoAt6KhVZ49yZvfYg4t4X:2")
        );
        assert_eq!(
            parsed.path.as_deref(),
            Some("Test Ensemble/Import Test/02-03 - FLAC Fixture.flac")
        );
        for invalid in [
            r#"{"id":"","suffix":"flac"}"#,
            r#"{"id":"../escape","suffix":"flac"}"#,
            r#"{"id":"über","suffix":"flac"}"#,
            r#"{"id":"valid","suffix":"x/flac"}"#,
            r#"{"id":"valid","suffix":"txt"}"#,
            r#"{"id":"valid","suffix":"flac","size":-1}"#,
        ] {
            assert!(remote_song(&parse(invalid).unwrap()).is_none(), "{invalid}");
        }
        let parsed = remote_song(&parse(OTHER).unwrap()).unwrap();
        assert_eq!(
            (
                parsed.title.as_str(),
                parsed.album_artist.as_str(),
                parsed.duration,
                parsed.size
            ),
            ("Video", "Performer", Some(123.0), Some(2048))
        );
        let literal = r#"{"id":"literal","suffix":"flac","artist":"[unknown Artist]","album":"[Unknown Album] ","albumArtist":"[Unknown Artist]","title":"02 - Literal","path":"Folder/02 - Literal.flac"}"#;
        let parsed = remote_song(&parse(literal).unwrap()).unwrap();
        assert_eq!(parsed.artist, "[unknown Artist]");
        assert_eq!(parsed.album, "[Unknown Album] ");
        assert_eq!(parsed.album_artist, "[unknown Artist]");
        assert_eq!(parsed.title, "02 - Literal");
        let partial = literal.replace("[Unknown Album] ", "[Unknown Album]");
        let parsed = remote_song(&parse(&partial).unwrap()).unwrap();
        assert_eq!(parsed.album, "Unknown Album");
        assert_eq!(parsed.title, "02 - Literal");
    }

    #[test]
    fn unchanged_legacy_rescan_updates_tags_and_uses_the_local_import_key() {
        struct UntaggedFile;
        impl ImportIO for UntaggedFile {
            fn inspect(
                &mut self,
                _: &Source,
                _: &SourcePath,
                _: Option<&Song>,
            ) -> io::Result<FileInfo> {
                Ok(FileInfo {
                    path_hash: 1,
                    availability: FileAvailability::OnDevice,
                    provider: false,
                    modified: None,
                    size: None,
                    cached: None,
                    bookmark_valid: false,
                })
            }
            fn read(
                &mut self,
                _: &Source,
                _: &SourcePath,
                _: Option<&str>,
                _: &AtomicBool,
            ) -> io::Result<Audio> {
                Ok(Audio::default())
            }
            fn pinned(&self, _: i64) -> bool {
                false
            }
        }

        let (mut repo, source, server) = setup();
        let id = source.id.unwrap();
        let source = repo
            .update_source(&Source {
                last_synced_at: Some(5.0),
                total_paths: Some(2),
                ..source
            })
            .unwrap();
        let legacy = repo
            .upsert_song(
                &Song {
                    song_key: song_key("[Unknown Artist]", "01 - Untagged", "[Unknown Album]"),
                    artist: "[Unknown Artist]".into(),
                    title: "01 - Untagged".into(),
                    album: "[Unknown Album]".into(),
                    album_artist: "[Unknown Artist]".into(),
                    source_id: Some(id),
                    relative_path: Some("legacy".into()),
                    ..Song::default()
                },
                5.0,
            )
            .unwrap();
        let local = repo
            .create_source(&Source {
                dir_path: "/music".into(),
                ..Source::default()
            })
            .unwrap();
        let file = SourcePath {
            source_id: local.id.unwrap(),
            path_id: 1,
            relative_path: "Folder/01 - Untagged.flac".into(),
            name: "01 - Untagged.flac".into(),
            ..SourcePath::default()
        };
        repo.upsert_source_paths(std::slice::from_ref(&file))
            .unwrap();
        let cancelled = AtomicBool::new(false);
        repo.import_paths(
            &[file],
            &mut UntaggedFile,
            &cancelled,
            6.0,
            &mut |_, _, _| {},
        )
        .unwrap();
        let local_song = repo
            .song_at_source_path(local.id.unwrap(), "Folder/01 - Untagged.flac")
            .unwrap()
            .unwrap();

        // A failed refresh must leave the format stale so the same scan can be retried.
        assert!(
            sync_now(
                &mut repo,
                &source,
                &server,
                &mut Stub::scan(2, "5", &["{}"])
            )
            .is_err()
        );
        let source = repo.source(id).unwrap().unwrap();
        assert_eq!(
            repo.get_song(legacy.id.unwrap()).unwrap(),
            Some(legacy.clone())
        );
        let row = r#"{"id":"legacy","title":"01 - Untagged","artist":"[Unknown Artist]","album":"[Unknown Album]","displayAlbumArtist":"[Unknown Artist]","path":"Other Folder/01 - Untagged.flac","suffix":"flac"}"#;
        let body = page(&[row, &row.replace("legacy", "twin")]);
        let mut remote = Stub::scan(2, "5", &[&body]);
        assert!(
            !sync_now(&mut repo, &source, &server, &mut remote)
                .unwrap()
                .unchanged
        );
        assert!(remote.requests[2].contains("/rest/search3?"));

        let updated = repo.get_song(legacy.id.unwrap()).unwrap().unwrap();
        assert_eq!(updated.title, "Untagged");
        assert_eq!(updated.artist, local_song.artist);
        assert_eq!(updated.album, local_song.album);
        assert_eq!(updated.album_artist, local_song.album_artist);
        assert_eq!(updated.song_key, local_song.song_key);
        assert_eq!(
            repo.remote_song_for_key(local_song.song_key).unwrap(),
            Some((id, "legacy".into()))
        );
        assert!(repo.remote_backup_candidates(id).unwrap().is_empty());
        assert!(repo.song_at_source_path(id, "twin").unwrap().is_none());

        let source = repo.source(id).unwrap().unwrap();
        let mut remote = Stub::scan(2, "5", &[]);
        assert!(
            sync_now(&mut repo, &source, &server, &mut remote)
                .unwrap()
                .unchanged
        );
        assert_eq!(remote.requests.len(), 2);
    }

    #[test]
    fn synced_duplicates_preserve_local_identity_and_drive_backup_candidates() {
        let (mut repo, source, server) = setup();
        let id = source.id.unwrap();
        let local = repo
            .create_source(&Source {
                dir_path: "/music".into(),
                ..Source::default()
            })
            .unwrap();
        let key = song_key("Artist", "Local track", "Album");
        let saved = repo
            .upsert_song(
                &Song {
                    song_key: key,
                    artist: "Artist".into(),
                    title: "Local track".into(),
                    album: "Album".into(),
                    source_id: local.id,
                    relative_path: Some("track.flac".into()),
                    is_favorite: 1,
                    local_file_path: Some("Music/track.flac".into()),
                    file_state: FileState::Copied,
                    ..Song::default()
                },
                12.0,
            )
            .unwrap();
        let playlist = repo.create_playlist("Playlist", 12.0).unwrap();
        repo.add_playlist_songs(playlist.id, &[saved.id.unwrap()])
            .unwrap();
        let missing = repo
            .upsert_song(
                &Song {
                    song_key: 10,
                    title: "Needs backup".into(),
                    ..Song::default()
                },
                12.0,
            )
            .unwrap();
        let other_server = repo
            .create_source(&Source {
                source_type: Some("subsonic".into()),
                ..Source::default()
            })
            .unwrap();
        repo.upsert_song(
            &Song {
                song_key: 11,
                source_id: other_server.id,
                title: "Remote elsewhere".into(),
                ..Song::default()
            },
            12.0,
        )
        .unwrap();
        let first_page = page(&[SONG, OTHER]);
        let mut remote = Stub::scan(2, r#""1970-01-01T02:00:15.1250003+02:00""#, &[&first_page]);
        assert_eq!(
            sync_now(&mut repo, &source, &server, &mut remote).unwrap(),
            SyncSummary {
                songs: 2,
                removed: 0,
                unchanged: false,
                complete: true,
            }
        );
        assert_eq!(repo.song_count("").unwrap(), 4);
        assert_eq!(
            repo.get_song(saved.id.unwrap()).unwrap(),
            Some(saved.clone())
        );
        assert_eq!(repo.playlist_songs(playlist.id).unwrap(), [saved]);
        assert_eq!(
            repo.remote_song_for_key(key).unwrap(),
            Some((id, "remote-1".into()))
        );
        let remote_only = repo.song_at_source_path(id, "remote_2").unwrap().unwrap();
        assert_eq!(remote_only.file_state, FileState::BookmarkOnly);
        assert_eq!(
            remote_only.source_availability,
            Some(FileAvailability::InCloud)
        );
        assert_eq!(backup_candidates(&repo, id).unwrap(), [missing]);

        let current = repo.source(id).unwrap().unwrap();
        assert_eq!(current.last_synced_at, Some(15.125));
        assert_eq!(current.total_paths, Some(2));
        assert!(current.sync_error.is_none());
        repo.set_remote_sync_error(&current, Some("Earlier error"))
            .unwrap();
        let current = repo.source(id).unwrap().unwrap();
        let mut remote = Stub::scan(2, r#""1970-01-01T00:00:15.125Z""#, &[]);
        assert_eq!(
            sync_now(&mut repo, &current, &server, &mut remote).unwrap(),
            SyncSummary {
                songs: 2,
                removed: 0,
                unchanged: true,
                complete: true,
            }
        );
        assert_eq!(remote.requests.len(), 2);
        assert!(remote.requests[0].contains("/rest/ping?"));
        assert!(remote.requests[1].contains("/rest/getScanStatus?"));
        assert!(repo.source(id).unwrap().unwrap().sync_error.is_none());

        repo.delete_source(id).unwrap();
        assert_eq!(repo.remote_song_for_key(key).unwrap(), None);
        assert_eq!(repo.playlist_songs(playlist.id).unwrap().len(), 1);
    }

    #[test]
    fn vanished_ids_prune_fts_and_move_membership_to_live_twin_while_preserving_copies() {
        let (mut repo, source, server) = setup();
        let id = source.id.unwrap();
        let copied = r#"{"id":"copied","title":"Copied track","suffix":"flac"}"#;
        let orphan = r#"{"id":"orphan","title":"Orphan track","suffix":"flac"}"#;
        let first_page = page(&[SONG, OTHER, copied, orphan]);
        let mut remote = Stub::scan(4, "1", &[&first_page]);
        sync_now(&mut repo, &source, &server, &mut remote).unwrap();
        let old_id = repo
            .song_at_source_path(id, "remote-1")
            .unwrap()
            .unwrap()
            .id
            .unwrap();
        let copied = repo.song_at_source_path(id, "copied").unwrap().unwrap();
        let orphan = repo.song_at_source_path(id, "orphan").unwrap().unwrap();
        repo.update_cached_file(
            copied.id.unwrap(),
            Some("Music/copied.flac"),
            FileState::Copied,
            FileState::BookmarkOnly,
            None,
        )
        .unwrap();
        repo.set_favorite(orphan.id.unwrap(), true).unwrap();
        repo.set_favorite(old_id, true).unwrap();
        let playlist = repo.create_playlist("Keep", 4.0).unwrap();
        repo.add_playlist_songs(playlist.id, &[old_id]).unwrap();

        let second_page = page(&[&SONG.replace("remote-1", "new-id")]);
        let mut remote = Stub::scan(1, "2", &[&second_page]);
        let source = repo.source(id).unwrap().unwrap();
        assert_eq!(
            sync_now(&mut repo, &source, &server, &mut remote)
                .unwrap()
                .removed,
            2
        );
        let twin = repo.song_at_source_path(id, "new-id").unwrap().unwrap();
        assert_ne!(twin.id, Some(old_id));
        assert_eq!(twin.is_favorite, 1);
        assert_eq!(
            repo.playlist_songs(playlist.id).unwrap(),
            std::slice::from_ref(&twin)
        );
        assert_eq!(
            repo.matching_song_ids("Local track").unwrap(),
            [twin.id.unwrap()]
        );
        assert_eq!(
            repo.remote_song_for_key(twin.song_key).unwrap(),
            Some((id, "new-id".into()))
        );
        assert!(repo.search_songs("Video", 10, 0).unwrap().is_empty());
        assert_eq!(repo.remote_song_for_key(copied.song_key).unwrap(), None);
        assert_eq!(
            repo.get_song(copied.id.unwrap())
                .unwrap()
                .unwrap()
                .file_state,
            FileState::Copied
        );
        assert_eq!(
            repo.get_song(orphan.id.unwrap())
                .unwrap()
                .unwrap()
                .is_favorite,
            1
        );
    }

    #[test]
    fn cancelled_or_failed_second_page_preserves_the_published_scan() {
        let (mut repo, source, server) = setup();
        let id = source.id.unwrap();
        let complete = page(&[SONG]);
        let mut remote = Stub::scan(1, "1", &[&complete]);
        sync_now(&mut repo, &source, &server, &mut remote).unwrap();
        let source = repo.source(id).unwrap().unwrap();
        let key = song_key("Artist", "Local track", "Album");
        let mut rows = vec!["{}"; PAGE_SIZE];
        rows[0] = OTHER;
        let full = page(&rows);
        let cancelled = AtomicBool::new(false);
        let mut progress = Vec::new();
        let mut remote = Stub::scan(501, "2", &[&full]);
        let error = sync(
            &mut repo,
            &source,
            &server,
            &mut remote,
            &cancelled,
            510.0,
            &mut |count, total| {
                progress.push((count, total));
                cancelled.store(true, Ordering::Relaxed);
            },
        )
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(progress, [(PAGE_SIZE, Some(501))]);
        assert_eq!(remote.requests.len(), 3);
        assert_eq!(repo.source(id).unwrap(), Some(source.clone()));
        assert!(repo.song_at_source_path(id, "remote_2").unwrap().is_none());
        assert_eq!(
            repo.remote_song_for_key(key).unwrap(),
            Some((id, "remote-1".into()))
        );

        let mut remote = Stub::scan(501, "2", &[&full, "invalid JSON"]);
        assert_eq!(
            sync_now(&mut repo, &source, &server, &mut remote)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        let updated = repo.source(id).unwrap().unwrap();
        assert_eq!(updated.total_paths, source.total_paths);
        assert_eq!(updated.last_synced_at, source.last_synced_at);
        assert!(updated.sync_error.is_some());
        assert_eq!(repo.song_count("").unwrap(), 1);

        let mut remote = Stub::scan(501, "2", &[&full, &complete]);
        assert_eq!(
            sync_now(&mut repo, &updated, &server, &mut remote)
                .unwrap()
                .songs,
            2
        );
        assert_eq!(repo.song_count("").unwrap(), 2);
        assert!(repo.source(id).unwrap().unwrap().sync_error.is_none());
        assert!(
            remote.requests[2]
                .ends_with("&query=&songCount=500&songOffset=0&albumCount=0&artistCount=0")
        );
        assert!(
            remote.requests[3]
                .ends_with("&query=&songCount=500&songOffset=500&albumCount=0&artistCount=0")
        );
    }

    #[test]
    fn active_server_scan_defers_sync_even_with_matching_stamp_or_after_paging() {
        let (mut repo, source, server) = setup();
        let page = page(&[SONG]);
        sync_now(
            &mut repo,
            &source,
            &server,
            &mut Stub::scan(1, "1", &[&page]),
        )
        .unwrap();
        let id = source.id.unwrap();
        let mut active = Stub::scan(1, "1", &[]);
        active.replies[1] = SCANNING.into();
        let mut during_paging = Stub::scan(0, "2", &[]);
        *during_paging.replies.back_mut().unwrap() = SCANNING.into();
        for (mut remote, requests) in [(active, 2), (during_paging, 4)] {
            let source = repo.source(id).unwrap().unwrap();
            let error = sync_now(&mut repo, &source, &server, &mut remote).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
            assert_eq!(error.to_string(), "Server is still scanning…");
            assert_eq!(remote.requests.len(), requests);
            let saved = repo.source(id).unwrap().unwrap();
            assert_eq!(saved.last_synced_at, source.last_synced_at);
            assert_eq!(
                saved.sync_error.as_deref(),
                Some("Server is still scanning…")
            );
            assert!(repo.song_at_source_path(id, "remote-1").unwrap().is_some());
        }
    }

    #[test]
    fn empty_or_malformed_scans_preserve_the_existing_remote_track() {
        let has_track = page(&[SONG]);
        let invalid = page(&[r#"{"id":"remote-1","suffix":"flac","size":"unknown"}"#]);
        for (fields, body) in [
            ("", None),
            (r#", "count":0"#, None),
            (r#", "count":1"#, Some(&invalid)),
        ] {
            let (mut repo, source, server) = setup();
            sync_now(
                &mut repo,
                &source,
                &server,
                &mut Stub::scan(1, "1", &[&has_track]),
            )
            .unwrap();
            let id = source.id.unwrap();
            let source = repo.source(id).unwrap().unwrap();
            let status = format!(
                r#"{{"subsonic-response":{{"status":"ok","scanStatus":{{"scanning":false,"lastScan":2{fields}}}}}}}"#
            );
            let mut replies = VecDeque::from([PING.into(), status.clone()]);
            replies.extend(body.cloned());
            replies.extend([EMPTY_PAGE.into(), status]);
            let mut remote = Stub {
                replies,
                ..Stub::default()
            };
            let summary = sync_now(&mut repo, &source, &server, &mut remote).unwrap();
            assert_eq!(summary.removed, 0, "{fields} {body:?}");
            assert!(!summary.complete, "{fields} {body:?}");
            assert!(repo.song_at_source_path(id, "remote-1").unwrap().is_some());
            let key = song_key("Artist", "Local track", "Album");
            assert_eq!(
                repo.remote_song_for_key(key).unwrap(),
                Some((id, "remote-1".into()))
            );
        }
    }

    #[test]
    fn first_format_refresh_only_enriches_existing_tracks() {
        let (mut repo, source, server) = setup();
        let id = source.id.unwrap();
        let source = repo
            .update_source(&Source {
                last_synced_at: Some(1.0),
                total_paths: Some(2),
                ..source
            })
            .unwrap();
        let old = repo
            .upsert_song(
                &Song {
                    source_id: Some(id),
                    relative_path: Some("not-returned".into()),
                    title: "Original track".into(),
                    ..Song::default()
                },
                1.0,
            )
            .unwrap();
        let only = page(&[SONG]);
        let summary = sync_now(
            &mut repo,
            &source,
            &server,
            &mut Stub::scan(1, "2", &[&only]),
        )
        .unwrap();
        assert_eq!(summary.removed, 0);
        assert_eq!(repo.get_song(old.id.unwrap()).unwrap(), Some(old));
        assert!(repo.remote_sync_format_is_current(id).unwrap());
    }

    #[test]
    fn count_shortfall_merges_without_stamping_and_retry_pages_by_raw_entries() {
        let (mut repo, source, server) = setup();
        let existing = page(&[SONG]);
        sync_now(
            &mut repo,
            &source,
            &server,
            &mut Stub::scan(1, "1", &[&existing]),
        )
        .unwrap();
        let id = source.id.unwrap();
        let source = repo.source(id).unwrap().unwrap();
        let first = page(&[OTHER]);
        let mut remote = Stub::scan(3, "2", &[&first]);
        let summary = sync_now(&mut repo, &source, &server, &mut remote).unwrap();
        assert!(!summary.complete);
        assert_eq!((summary.songs, summary.removed), (1, 0));
        assert!(repo.song_at_source_path(id, "remote-1").unwrap().is_some());
        assert!(repo.song_at_source_path(id, "remote_2").unwrap().is_some());
        let source = repo.source(id).unwrap().unwrap();
        assert_eq!(source.total_paths, Some(1));
        assert_eq!(source.last_synced_at, None);
        assert!(!repo.remote_sync_format_is_current(id).unwrap());

        let unsupported = page(&[r#"{"id":"filtered","suffix":"txt"}"#]);
        let mut repeated = Stub::scan(3, "2", &[&unsupported, &unsupported]);
        assert_eq!(
            sync_now(&mut repo, &source, &server, &mut repeated)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        let source = repo.source(id).unwrap().unwrap();
        let mut remote = Stub::scan(3, "2", &[&first, &unsupported, &existing]);
        let summary = sync_now(&mut repo, &source, &server, &mut remote).unwrap();
        assert!(summary.complete);
        assert_eq!(summary.songs, 2);
        for (offset, request) in remote.requests[2..6].iter().enumerate() {
            assert!(request.contains(&format!("&songOffset={offset}&")));
        }
        let source = repo.source(id).unwrap().unwrap();
        assert_eq!(source.total_paths, Some(3));
        assert_eq!(source.last_synced_at, Some(2.0));
        let mut remote = Stub::scan(3, "2", &[]);
        assert!(
            sync_now(&mut repo, &source, &server, &mut remote)
                .unwrap()
                .unchanged
        );
        assert_eq!(remote.requests.len(), 2);
    }

    #[test]
    fn backup_names_are_ntfs_safe_and_preserve_extensions_and_utf8() {
        let mut song = Song {
            artist: "AC/DC".into(),
            album: "..".into(),
            ..Song::default()
        };
        assert_eq!(
            backup_path(&song, "CON.flac"),
            Path::new("AC_DC/_/CON_.flac")
        );
        song.album_artist = " pRn.JPG. ".into();
        song.album = " ..Record... ".into();
        assert_eq!(
            backup_path(&song, "  track.flac. "),
            Path::new("pRn_.JPG/Record/track.flac")
        );
        assert_eq!(
            backup_path(&song, "track. .flac"),
            Path::new("pRn_.JPG/Record/track. .flac")
        );
        assert_eq!(
            backup_path(&song, "x\\y:*?\"<>|\n.m4a"),
            Path::new("pRn_.JPG/Record/x_y________.m4a")
        );
        assert_eq!(
            backup_path(&Song::default(), " .. "),
            Path::new("Unknown Artist/Unknown Album/_")
        );
        assert_eq!(
            backup_path(&Song::default(), "lPt9"),
            Path::new("Unknown Artist/Unknown Album/lPt9_")
        );
        assert_eq!(
            backup_path(&Song::default(), "COM0.flac"),
            Path::new("Unknown Artist/Unknown Album/COM0.flac")
        );
        song.album_artist = "x".repeat(300);
        song.album = "🧑".repeat(75);
        let path = backup_path(&song, &format!("a{}.flac", "😀".repeat(75)));
        let parts: Vec<_> = path.iter().map(|s| s.to_str().unwrap()).collect();
        assert_eq!(
            parts,
            [
                "x".repeat(120),
                "🧑".repeat(30),
                format!("a{}.flac", "😀".repeat(28))
            ]
        );
        let path = backup_path(&song, &format!("CON.{}.flac", "a".repeat(300)));
        let name = path.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 120);
        assert!(name.starts_with("CON_."));
        assert!(name.ends_with(".flac"));
    }
}

#[cfg(test)]
#[path = "subsonic/upgrade_tests.rs"]
mod upgrade_tests;
