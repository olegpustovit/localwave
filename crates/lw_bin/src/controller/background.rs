//! Background cache/waveform work yields to playback preparation and controls.
use super::*;

use crate::library::StreamCacheJob;
use std::sync::atomic::{AtomicBool, AtomicU8};
use std::time::Instant;

/// Kept songs downloading at once; the playing song's own transfer may be one more.
const PARALLEL: usize = 3;
/// A server that did not answer is asked again after this long.
const RETRY: Duration = Duration::from_secs(30);
/// Songs that finish together reach the lists together: a catalog reload at most this often.
const SHOW: Duration = Duration::from_millis(500);

struct Transfer {
    song: i64,
    kept: bool,
    step: Arc<AtomicU8>,
    cancelled: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

/// Server downloads run on their own threads, so playback and commands never cancel or wait for one.
pub(super) struct Transfers {
    running: Vec<Transfer>,
    /// Kept songs may be waiting to download.
    pending: bool,
    /// Downloaded since the last catalog.
    finished: Vec<i64>,
    /// Not tried again until the person asks.
    failed: Vec<i64>,
    retry_at: Option<Instant>,
    shown_at: Option<Instant>,
    unreachable: Arc<str>,
}
impl Transfers {
    pub(super) fn new(pending: bool) -> Self {
        Self {
            running: Vec::with_capacity(PARALLEL + 1),
            pending,
            finished: Vec::new(),
            failed: Vec::new(),
            retry_at: None,
            shown_at: None,
            unreachable: Arc::from(
                "Your server is not answering. Kept songs will download when it is back.",
            ),
        }
    }
    /// A catalog with every saved download was published.
    pub(super) fn shown(&mut self) {
        self.finished.clear();
        self.shown_at = Some(Instant::now());
    }
    /// Songs no longer kept stop downloading.
    pub(super) fn forget(&self, songs: &[i64]) {
        for transfer in self.running.iter().filter(|transfer| transfer.kept) {
            if songs.contains(&transfer.song) {
                transfer.cancelled.store(true, Ordering::Relaxed);
            }
        }
    }
}

impl Worker {
    pub(super) fn request_copies(&mut self) {
        self.copies_pending = true;
        self.transfers.pending = true;
        self.transfers.failed.clear();
        self.transfers.retry_at = None;
    }

    pub(super) fn downloads(&self) -> lw_ui::Downloads {
        let mut downloads = lw_ui::Downloads::default();
        let running = self
            .transfers
            .running
            .iter()
            .map(|transfer| (transfer.song, transfer.step.load(Ordering::Relaxed)));
        let finished = self.transfers.finished.iter().rev();
        for (slot, song) in downloads
            .0
            .iter_mut()
            .zip(running.chain(finished.map(|song| (*song, lw_ui::Downloads::STEPS))))
        {
            *slot = song;
        }
        downloads
    }

    pub(super) fn stop_transfers(&mut self) {
        for transfer in &self.transfers.running {
            transfer.cancelled.store(true, Ordering::Relaxed);
        }
        for transfer in self.transfers.running.drain(..) {
            let _ = transfer.thread.join();
        }
        let results = std::mem::take(&mut self.shared.inbox.lock().unwrap().transfers);
        drop(results);
    }

    /// Saves finished downloads and starts waiting ones. Returns when to look again without an event.
    pub(super) fn update_transfers(&mut self) -> Option<Instant> {
        let results = {
            let mut inbox = self.shared.inbox.lock().unwrap();
            inbox.transfer_progress = false;
            std::mem::take(&mut inbox.transfers)
        };
        for (song, result) in results {
            // Posting the result is the transfer thread's last operation.
            let index = self.transfers.running.iter().position(|t| t.song == song);
            let kept = index.is_some_and(|index| self.transfers.running.swap_remove(index).kept);
            self.finish_transfer(song, kept, result);
        }
        if self.settings.simulate_no_network {
            for transfer in &self.transfers.running {
                transfer.cancelled.store(true, Ordering::Relaxed);
            }
        } else {
            self.start_stream_cache();
            self.start_downloads();
        }
        let show_at = (!self.transfers.finished.is_empty()).then(|| {
            self.transfers
                .shown_at
                .map_or_else(Instant::now, |shown| shown + SHOW)
        });
        if show_at.is_some_and(|at| at <= Instant::now()) {
            self.storage_pending = true;
            self.dirty_catalog();
            return self.transfers.retry_at;
        }
        [show_at, self.transfers.retry_at]
            .into_iter()
            .flatten()
            .min()
    }

    fn finish_transfer(
        &mut self,
        song: i64,
        kept: bool,
        result: io::Result<crate::library::StreamCacheCopy>,
    ) {
        let result = result.and_then(|copy| self.library.save_stream_cache(copy));
        // Whatever did not arrive may still be wanted: a kept song, or the playing one kept meanwhile.
        self.transfers.pending |= !matches!(result, Ok(Some(_)));
        match result {
            Ok(Some(_)) => {
                if self
                    .session
                    .queue()
                    .current()
                    .is_some_and(|entry| entry.song_id == song)
                {
                    self.waveform_key = None;
                }
                if kept {
                    self.queue_pinned_lyrics(&[song]);
                }
                self.transfers.finished.push(song);
                if Arc::ptr_eq(&self.message, &self.transfers.unreachable) {
                    self.message = self.empty.clone();
                }
            }
            // The song changed meanwhile; asking again starts over.
            Ok(None) if kept => self.transfers.failed.push(song),
            Ok(None) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if kept && error.kind() == io::ErrorKind::HostUnreachable => {
                self.transfers.retry_at = Some(Instant::now() + RETRY);
                self.message = self.transfers.unreachable.clone();
            }
            Err(error) => {
                eprintln!("LocalWave server download: {}", error.kind());
                if kept {
                    self.transfers.failed.push(song);
                    if let Err(error) = self.library.fail_download(song) {
                        eprintln!("LocalWave offline copies: {error}");
                    }
                    self.dirty_catalog();
                    self.message = Arc::from(
                        "Some songs could not be kept offline. Check the server and try again.",
                    );
                }
            }
        }
    }

    /// Caches the server song that is playing, unless it is already on its way.
    fn start_stream_cache(&mut self) {
        if self.transfers.running.iter().any(|transfer| !transfer.kept) {
            return;
        }
        let job = match self.library.take_stream_cache(self.native.token) {
            Ok(Some(job)) => job,
            Ok(None) => return,
            Err(error) => {
                eprintln!("LocalWave server cache request: {}", error.kind());
                return;
            }
        };
        let song = job.song().id;
        if !self.transfers.running.iter().any(|t| Some(t.song) == song) {
            self.start_transfer(job, false);
        }
    }

    fn start_downloads(&mut self) {
        if self
            .transfers
            .retry_at
            .is_some_and(|at| at > Instant::now())
        {
            return;
        }
        self.transfers.retry_at = None;
        while self.transfers.pending
            && self.transfers.running.iter().filter(|t| t.kept).count() < PARALLEL
        {
            let playing = self.session.queue().current().map(|entry| entry.song_id);
            let Transfers {
                running, failed, ..
            } = &self.transfers;
            match self.library.next_download(playing, &|id| {
                failed.contains(&id) || running.iter().any(|transfer| transfer.song == id)
            }) {
                Ok(Some(job)) => {
                    if !self.start_transfer(job, true) {
                        self.transfers.pending = false;
                    }
                }
                Ok(None) => self.transfers.pending = false,
                Err(error) => {
                    eprintln!("LocalWave offline copies: {error}");
                    self.transfers.pending = false;
                    self.message = Arc::from("Could not finish keeping songs offline. Try again.");
                }
            }
        }
    }

    fn start_transfer(&mut self, job: StreamCacheJob, kept: bool) -> bool {
        let song = job.song().id.unwrap();
        let size = job
            .song()
            .file_size
            .filter(|size| *size > 0)
            .map(|size| size as u64);
        let step = Arc::new(AtomicU8::new(0));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (shared, stopping, shown) = (self.shared.clone(), cancelled.clone(), step.clone());
        match std::thread::Builder::new()
            .name("localwave-download".into())
            .spawn(move || {
                let result = job.download(&stopping, &mut |bytes| {
                    let Some(size) = size else { return };
                    // The last step waits for the file to be checked and saved.
                    let last = u64::from(lw_ui::Downloads::STEPS) - 1;
                    let next = (bytes.saturating_mul(last) / size).min(last) as u8;
                    if shown.swap(next, Ordering::Relaxed) != next {
                        shared.inbox.lock().unwrap().transfer_progress = true;
                        shared.changed.notify_one();
                    }
                });
                shared.inbox.lock().unwrap().transfers.push((song, result));
                shared.changed.notify_one();
            }) {
            Ok(thread) => {
                self.transfers.running.push(Transfer {
                    song,
                    kept,
                    step,
                    cancelled,
                    thread,
                });
                true
            }
            Err(error) => {
                eprintln!("LocalWave download worker: {}", error.kind());
                false
            }
        }
    }

    pub(super) fn load_share(&mut self) {
        let Some((songs, anchor)) = self.share_pending.take() else {
            return;
        };
        if let Err(error) = self.library.share_songs(&songs, anchor, now()) {
            eprintln!("LocalWave share: {error}");
            self.message = Arc::from(
                "This file is unavailable. Reconnect its folder, then try sharing again.",
            );
        }
    }
    pub(super) fn load_storage(&mut self) {
        if !std::mem::take(&mut self.storage_pending) {
            return;
        }
        match self.library.enforce_cache_limit() {
            Ok(eviction) => {
                if eviction.files != 0 {
                    self.dirty_catalog();
                }
                let usage = file_bytes(eviction.remaining_bytes);
                let summary = format!("{usage} used");
                if self.cache_usage.as_ref() != summary {
                    self.cache_usage = Arc::from(summary);
                }
                self.settings_message = self.empty.clone();
            }
            Err(error) => {
                eprintln!("LocalWave offline space: {error}");
                self.settings_message =
                    Arc::from("Could not read or trim offline space. Try again.");
            }
        }
    }
    pub(super) fn load_copies(&mut self) -> bool {
        if !self.copies_pending
            || !self
                .shared
                .begin_background(self.preparation, self.native.token)
        {
            return false;
        }
        match self.library.process_copy_queue(
            now(),
            &self.shared.waveform_cancelled,
            &mut |_, _| {},
        ) {
            Ok(summary) => {
                self.copies_pending = false;
                if !summary.failed.is_empty() {
                    self.message = Arc::from(
                        "Some songs could not be kept offline. Reconnect the source and try again.",
                    );
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                eprintln!("LocalWave offline copies: {error}");
                self.copies_pending = false;
                self.message = Arc::from("Could not finish keeping songs offline. Try again.");
            }
        }
        self.dirty_catalog();
        true
    }
    pub(super) fn load_waveform(&mut self) {
        let Some(song) = self.session.queue().current().map(|entry| entry.song_id) else {
            return;
        };
        let key = (song, self.native.token);
        if self.waveform_key == Some(key) || !self.shared.begin_background(self.preparation, key.1)
        {
            return;
        }
        let result = self
            .library
            .waveform_peaks(song, now(), &self.shared.waveform_cancelled);
        if self.shared.waveform_cancelled.load(Ordering::SeqCst) {
            return;
        }
        self.waveform_key = Some(key);
        self.waveform = match result {
            Ok(peaks) => peaks,
            Err(error) => {
                eprintln!("LocalWave waveform: {error}");
                None
            }
        };
    }
}

/// Swift's `ByteCountFormatter.string(fromByteCount:countStyle: .file)` in English: "Zero KB", bytes, whole KB, MB to one place
/// and GB to two, in decimal units.
/// shortcut: no unit promotion at a rounding edge (999,999 bytes reads "1000 KB", Swift "1 MB"); add it if such sizes show.
fn file_bytes(bytes: u64) -> String {
    match bytes {
        0 => "Zero KB".into(),
        1 => "1 byte".into(),
        2..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} KB", (bytes as f64 / 1e3).round()),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cache_sizes_read_like_swifts_file_byte_counts() {
        for (bytes, text) in [
            (0, "Zero KB"),
            (1, "1 byte"),
            (512, "512 bytes"),
            (6_600, "7 KB"),
            (6_600_000, "6.6 MB"),
            (1_234_000_000, "1.23 GB"),
        ] {
            assert_eq!(super::file_bytes(bytes), text);
        }
    }
}
