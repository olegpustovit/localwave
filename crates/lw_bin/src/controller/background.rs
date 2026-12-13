//! Background cache/waveform work yields to playback preparation and controls.
use super::*;

pub(super) struct StreamTransfer {
    cancelled: Arc<std::sync::atomic::AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl Worker {
    pub(super) fn stop_stream_cache(&mut self) {
        if let Some(transfer) = self.stream_cache.take() {
            transfer.cancelled.store(true, Ordering::Relaxed);
            let _ = transfer.thread.join();
            let result = self.shared.inbox.lock().unwrap().stream_cache.take();
            drop(result);
        }
    }

    pub(super) fn update_stream_cache(&mut self) {
        let result = self.shared.inbox.lock().unwrap().stream_cache.take();
        if let Some(result) = result {
            // Posting the result is the transfer thread's last operation.
            self.stream_cache = None;
            match result.and_then(|copy| self.library.save_stream_cache(copy)) {
                Ok(Some(song)) => {
                    if self
                        .session
                        .queue()
                        .current()
                        .is_some_and(|entry| entry.song_id == song)
                    {
                        self.waveform_key = None;
                        self.info_dirty = true;
                    }
                    self.storage_pending = true;
                    self.dirty_catalog();
                }
                Ok(None) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => eprintln!("LocalWave server cache transfer: {}", error.kind()),
            }
        }
        if self.settings.simulate_no_network {
            if let Some(transfer) = &self.stream_cache {
                transfer.cancelled.store(true, Ordering::Relaxed);
            }
            return;
        }
        if self.stream_cache.is_some() {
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
        let shared = self.shared.clone();
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopping = cancelled.clone();
        match std::thread::Builder::new()
            .name("localwave-stream-cache".into())
            .spawn(move || {
                let result = job.download(&stopping);
                let mut inbox = shared.inbox.lock().unwrap();
                inbox.stream_cache = Some(result);
                shared.changed.notify_one();
            }) {
            Ok(thread) => self.stream_cache = Some(StreamTransfer { cancelled, thread }),
            Err(error) => eprintln!("LocalWave server cache worker: {}", error.kind()),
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
                let summary = format!(
                    "{usage} cached. Kept songs may exceed the limit; Added Files are never removed."
                );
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
