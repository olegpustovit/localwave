//! One isolated lyric job at a time. Lookups coalesce and cannot replace a queued import.
use super::{Controller, Shared, worker::Worker};
use lw_core::{
    Song, Source,
    discovery::{Lyrics, MAX_LYRIC_BYTES},
};
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

pub(super) struct Request {
    song: i64,
    force: bool,
    bytes: Option<Vec<u8>>,
    selection: Option<lw_apple_sys::bookmarks::FileSelection>,
}

impl Request {
    fn is_import(&self) -> bool {
        self.bytes.is_some() || self.selection.is_some()
    }
}

pub(super) struct Completion {
    song: Song,
    source: Option<Source>,
    manual: bool,
    result: io::Result<(Lyrics, Option<&'static str>)>,
}

struct Active {
    manual: bool,
    cancelled: Arc<AtomicBool>,
    join: JoinHandle<()>,
}

#[derive(Default)]
pub(super) struct Jobs {
    active: Option<Active>,
    pinned: VecDeque<i64>,
}

impl Controller {
    pub fn request_lyrics(&self, song: i64, force: bool) -> io::Result<()> {
        self.shared.send_lyrics(Request {
            song,
            force,
            bytes: None,
            selection: None,
        })
    }

    pub fn import_lyrics(&self, song: i64, bytes: Vec<u8>) -> io::Result<()> {
        if bytes.len() > MAX_LYRIC_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Lyrics file is too large",
            ));
        }
        self.shared.send_lyrics(Request {
            song,
            force: true,
            bytes: Some(bytes),
            selection: None,
        })
    }

    pub fn import_lyrics_file(
        &self,
        song: i64,
        selection: lw_apple_sys::bookmarks::FileSelection,
    ) -> io::Result<()> {
        self.shared.send_lyrics(Request {
            song,
            force: true,
            bytes: None,
            selection: Some(selection),
        })
    }
}

impl Shared {
    fn send_lyrics(&self, request: Request) -> io::Result<()> {
        let mut inbox = self.inbox.lock().unwrap();
        if inbox.closed || inbox.stop_requested {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if request.is_import() {
            if inbox.lyrics_import.is_some() {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            inbox.lyrics_import = Some(request);
        } else {
            inbox.lyrics_request = Some(request);
        }
        self.changed.notify_one();
        Ok(())
    }
}

impl Worker {
    pub(super) fn queue_pinned_lyrics(&mut self, songs: &[i64]) {
        self.lyrics_jobs
            .pinned
            .extend(songs.iter().copied().filter(|id| {
                self.catalog.row_index(*id).is_some()
                    && self
                        .catalog
                        .discovery
                        .lyrics
                        .get(id)
                        .is_none_or(|value| matches!(&**value, Lyrics::None | Lyrics::Error(_)))
            }));
    }

    pub(super) fn forget_pinned_lyrics(&mut self, songs: &[i64]) {
        self.lyrics_jobs.pinned.retain(|id| !songs.contains(id));
    }

    pub(super) fn stop_lyrics(&mut self) {
        self.join_lyrics_for_shutdown();
        let pending = self.shared.inbox.lock().unwrap().lyrics_import.take();
        if let Some(request) = pending {
            self.start_lyrics(request, false);
            self.join_lyrics_for_shutdown();
        }
    }

    fn join_lyrics_for_shutdown(&mut self) {
        if let Some(active) = self.lyrics_jobs.active.take() {
            if !active.manual {
                active.cancelled.store(true, Ordering::Relaxed);
            }
            let _ = active.join.join();
        }
        let completion = self.shared.inbox.lock().unwrap().lyrics_completion.take();
        if let Some(completion) = completion.filter(|result| result.manual) {
            self.finish_lyrics(completion);
        }
    }

    fn show_lyrics(&mut self, song: i64, lyrics: Lyrics, source: Option<&'static str>) {
        let library = Arc::make_mut(&mut self.catalog.library);
        let data = Arc::make_mut(&mut library.discovery);
        data.lyrics.insert(song, Arc::new(lyrics));
        if let Some(source) = source {
            data.lyrics_sources.insert(song, source);
        } else {
            data.lyrics_sources.remove(&song);
        }
        self.publish_catalog();
    }

    fn finish_lyrics(
        &mut self,
        Completion {
            song,
            source,
            result,
            ..
        }: Completion,
    ) {
        let id = song.id.unwrap_or_default();
        let (lyrics, label) = match result {
            Ok(found) => found,
            Err(error) if error.kind() == io::ErrorKind::NotConnected => (
                Lyrics::Error("Connect to the server and try again.".into()),
                None,
            ),
            Err(_) => (
                Lyrics::Error("Could not read lyrics. Try again.".into()),
                None,
            ),
        };
        let (lyrics, label) =
            match self
                .library
                .repository
                .save_song_lyrics(&song, source.as_ref(), &lyrics, label)
            {
                Ok(true) => (lyrics, label),
                Ok(false) => return,
                Err(_) => (Lyrics::Error("Could not save lyrics.".into()), None),
            };
        self.show_lyrics(id, lyrics, label);
        if self.browse.is_some() {
            self.browse_dirty = true;
        }
    }

    pub(super) fn step_lyrics(&mut self) {
        let completion = self.shared.inbox.lock().unwrap().lyrics_completion.take();
        if let Some(completion) = completion {
            if let Some(active) = self.lyrics_jobs.active.take() {
                let _ = active.join.join();
            }
            self.finish_lyrics(completion);
        }
        if self.lyrics_jobs.active.is_some() {
            return;
        }
        let request = {
            let mut inbox = self.shared.inbox.lock().unwrap();
            inbox
                .lyrics_import
                .take()
                .or_else(|| inbox.lyrics_request.take())
        };
        let interactive = request.is_some();
        let request = request.or_else(|| {
            while let Some(song) = self.lyrics_jobs.pinned.pop_front() {
                if self
                    .catalog
                    .discovery
                    .lyrics
                    .get(&song)
                    .is_none_or(|lyrics| matches!(&**lyrics, Lyrics::None | Lyrics::Error(_)))
                {
                    return Some(Request {
                        song,
                        force: true,
                        bytes: None,
                        selection: None,
                    });
                }
            }
            None
        });
        if let Some(request) = request {
            self.start_lyrics(request, interactive);
        }
    }

    fn start_lyrics(&mut self, request: Request, interactive: bool) {
        let manual = request.is_import();
        let Request {
            song,
            force,
            bytes,
            selection,
        } = request;
        if !manual
            && !matches!(
                self.library.repository.has_manual_song_lyrics(song),
                Ok(false)
            )
        {
            return;
        }
        if !force
            && self
                .catalog
                .discovery
                .lyrics
                .get(&song)
                .is_some_and(|lyrics| !matches!(&**lyrics, Lyrics::Loading | Lyrics::Error(_)))
        {
            return;
        }
        let job = match self.library.lyrics_job(song, bytes) {
            Ok(Some(job)) => job,
            Ok(None) => return,
            Err(_) => {
                self.show_lyrics(
                    song,
                    Lyrics::Error("Could not open this song.".into()),
                    None,
                );
                return;
            }
        };
        if interactive
            && !self
                .catalog
                .discovery
                .lyrics
                .get(&song)
                .is_some_and(|lyrics| {
                    matches!(lyrics.as_ref(), Lyrics::Plain(_) | Lyrics::Synced(_))
                })
        {
            self.show_lyrics(song, Lyrics::Loading, None);
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let shared = self.shared.clone();
        match std::thread::Builder::new()
            .name("localwave-lyrics".into())
            .spawn(move || {
                let song = job.song.clone();
                let source = if manual { None } else { job.source.clone() };
                let result = match selection {
                    Some(file) => file
                        .read_bytes(MAX_LYRIC_BYTES as u64)
                        .and_then(|bytes| lw_core::discovery::parse_lyrics(&bytes))
                        .map(|lyrics| (lyrics, Some("Imported file"))),
                    None => job.run(&stop),
                };
                shared.inbox.lock().unwrap().lyrics_completion = Some(Completion {
                    song,
                    source,
                    manual,
                    result,
                });
                shared.changed.notify_one();
            }) {
            Ok(join) => {
                self.lyrics_jobs.active = Some(Active {
                    manual,
                    cancelled,
                    join,
                })
            }
            Err(_) => self.show_lyrics(
                song,
                Lyrics::Error("Could not start lyrics lookup.".into()),
                None,
            ),
        }
    }

    pub(super) fn lyrics_pending(&self, inbox: &super::Inbox) -> bool {
        inbox.lyrics_completion.is_some()
            || self.lyrics_jobs.active.is_none()
                && (inbox.lyrics_import.is_some()
                    || inbox.lyrics_request.is_some()
                    || !self.lyrics_jobs.pinned.is_empty())
    }
}

#[cfg(test)]
mod tests;
