//! The initial thread owns the native player; this bridge owns one operation/acknowledgement, 32
//! ordinary commands, a reserved Pause/Stop slot and 128 critical events. Queue/model mutations,
//! history snapshots and display strings belong on the worker. Keep current plus two upcoming
//! native items and preserve buffered items on append. Worker errors wait for native stop
//! acknowledgement before clearing leases.
//!
//! Each native poll exchanges bounded mailbox fields under one lock, then performs native work
//! and UI repair unlocked. Operation/stop acknowledgements and the retired catalog wait in one
//! controller-local return slot, flushed by an immediately woken follow-up poll. Retirement
//! occupies either that slot or the inbox slot; shutdown flushes it before the worker exits.
//! Explicit media/audio-session command delivery keeps its own enqueue synchronization.
//!
//! A seek's target is the published position from the command until the player reports it: held here
//! until the worker has processed the command, by the worker while the operation is queued or
//! unacknowledged, and by the native snapshot until AVFoundation's completion. A seek belongs to the
//! item it was made on: item-changing commands and any queue or gapless advance drop it.
//!
//! Preserve logical queue selection while native advance awaits acknowledgement. Coalesce
//! volume/seek without cancelling preparation; queue changes fence operations/preparation. Browse
//! has its own coalesced fixed-capacity slot. A newer request cancels an in-progress search.
//! Browse runs independently of playback capacity and never fences
//! preparation. Drive acknowledgements/preparation before sorting; revisions and preparation
//! identities never decrease when a reserved control follows a newer ordinary control. Alternate
//! continuous volume/seek with ready current/upcoming preparation and alternate both control kinds.
//! Failed/deferred/cancelled preparation must still allow controls to progress; reset/stop/queue
//! fencing retains priority.
//!
//! Catalog refresh coalesces without fencing preparation. Keep at most one incoming and one retired
//! catalog. Repair route/selection before adoption, outside the inbox mutex; never consume catalogs
//! during command delivery. Superseded/retired catalogs drop on the worker outside the mutex.
//! Preserve retirement backpressure and wake a waiting replacement after draining. Unchanged native
//! polls must not wake the worker; notify for delivered events, changed snapshots, faults,
//! acknowledgements, commands, stop and retirement.
//! Prepare remaps against the displayed catalog, not an undelivered worker result. Reserve the new
//! displayed base under the take lock before UI repair, so concurrent publications use that base.
//! Retain only a shared owner of the current catalog; remaps weakly identify their source/target
//! pages and never keep retired label arenas alive. Bulk remap work and drops stay on the worker.
//!
//! Status carries 512 peaks inline. Clear stale peaks on selection/catalog identity changes and
//! revalidate after materialization token changes. Background waveform/copy cancellation resets
//! under the inbox lock, after playback work. Explicit refresh invalidates current metadata before
//! replacement peaks.
//! Every changed status advances revision for delivery/media; stable_revision excludes position
//! ticks so retained library/metadata views can stay cached. All other status facts invalidate it.
//!
//! Audio-session delivery is bounded to 32 notices per poll. Blocking category/activation stays on
//! the worker; callbacks cache facts and wake. Preserve configure/activate epochs, reset
//! invalidation, owner/sequence acknowledgement and fail-closed overflow. Pause immediately on the
//! main thread under command backpressure. Manual pause/stop/route loss cancels interruption
//! resume; repeated begins retain intent. Only processing, not delivery acknowledgement, releases
//! activation fences; an old notice cannot release a newer pause. Explicit Play may retry without
//! an end notice.
//!
//! Bounded main-thread/native and worker/model bridge. No database or file work runs in `poll`.
use crate::library::LibraryWorker;
use lw_apple_sys::player::{Event, Kind, Player, Snapshot};
use lw_apple_sys::session::Event as AudioEvent;
use lw_core::context::PlaybackContext;
use lw_core::playback::{Phase, Reading};
use lw_core::player::{Action, Ticket};
use lw_ui::browse::{RecentSearches, Request};
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

pub struct Controller {
    catalog: Arc<lw_ui::catalog::Catalog>,
    native: Player,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
    revision: u64,
    preparation: u64,
    status: Status,
    /// The latest seek (command revision, target) the worker's status does not include yet.
    seek: Option<(u64, f64)>,
    shuffle: Option<(u64, bool)>,
    faulted: bool,
    feedback: Feedback,
    media: Option<crate::media::Media>,
}
impl Controller {
    pub fn open(
        factory: impl FnOnce() -> io::Result<LibraryWorker> + Send + 'static,
        wake: extern "C" fn(),
    ) -> io::Result<Self> {
        let mut native = Player::open()?;
        native.set_wake(Some(wake));
        let status = Status::default();
        let catalog = Arc::new(lw_ui::catalog::Catalog::default());
        let shared = Arc::new(Shared {
            #[cfg(target_os = "ios")]
            audio_session: lw_apple_sys::session::Session::open(wake)?,
            inbox: Mutex::new(Inbox {
                catalog: None,
                presented_catalog: catalog.clone(),
                catalog_pending: true,
                retired_catalog: None,
                commands: VecDeque::with_capacity(32),
                priority: None,
                browse: None,
                startup_searches: None,
                pending_searches: None,
                cleared_searches: false,
                events: VecDeque::with_capacity(128),
                native: native.snapshot(),
                dirty: false,
                ack: None,
                output: None,
                fault: None,
                transfers: Vec::new(),
                lyrics_request: None,
                lyrics_import: None,
                lyrics_completion: None,
                transfer_progress: false,
                status: status.clone(),
                closed: false,
                stop_requested: false,
                stopped: false,
            }),
            changed: Condvar::new(),
            cancelled: AtomicBool::new(false),
            waveform_cancelled: AtomicBool::new(false),
            #[cfg(debug_assertions)]
            reference_hold_preparation: AtomicBool::new(false),
            preparation: AtomicU64::new(0),
            browse_revision: AtomicU64::new(0),
            wake,
        });
        let worker_shared = shared.clone();
        let worker = std::thread::Builder::new()
            .name("localwave-library".into())
            .spawn(move || Worker::run(factory, worker_shared))?;
        Ok(Self {
            catalog,
            native,
            shared,
            worker: Some(worker),
            revision: 0,
            preparation: 0,
            status,
            seek: None,
            shuffle: None,
            faulted: false,
            feedback: Feedback::default(),
            media: None,
        })
    }
    pub fn enable_media_controls(&mut self, publish: bool) -> io::Result<()> {
        if self.media.is_none() {
            self.media = Some(crate::media::Media::open(publish, self.shared.wake)?);
        }
        Ok(())
    }
    pub fn media_controls(&mut self) -> Option<&mut crate::media::Media> {
        self.media.as_mut()
    }
    pub fn sync_media_artwork<'a>(
        &mut self,
        epoch: u64,
        ready: impl Iterator<Item = &'a crate::library::ArtworkReady>,
    ) -> io::Result<()> {
        if let Some(media) = &mut self.media {
            media.artwork(&self.catalog, epoch, ready)?;
        }
        Ok(())
    }
    pub fn status(&self) -> &Status {
        &self.status
    }
    #[cfg(debug_assertions)]
    pub fn hold_reference_preparation(&self) {
        self.shared
            .reference_hold_preparation
            .store(true, Ordering::SeqCst);
    }
    pub fn catalog(&self) -> &lw_ui::catalog::Catalog {
        &self.catalog
    }
    /// Queued, building or undelivered catalog data. Used at qualification boundaries, not frames.
    pub fn catalog_pending(&self) -> bool {
        self.shared.inbox.lock().unwrap().has_pending_catalog()
    }
    pub fn take_startup_searches(&mut self) -> Option<RecentSearches> {
        self.shared.inbox.lock().unwrap().startup_searches.take()
    }

    pub fn save_recent_searches(&mut self, searches: RecentSearches, clear: bool) {
        self.shared
            .inbox
            .lock()
            .unwrap()
            .record_searches(searches, clear);
        self.shared.changed.notify_one();
    }

    pub fn native_snapshot(&self) -> Snapshot {
        self.native.snapshot()
    }
    pub fn command(&mut self, command: Command) -> io::Result<u64> {
        self.command_with_notice(command, None)
    }
    fn command_with_notice(
        &mut self,
        command: Command,
        audio_notice: Option<lw_apple_sys::session::Notification>,
    ) -> io::Result<u64> {
        command.validate()?;
        self.poll_inner(false, &mut |_, _| {})?;
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Playback command identity exhausted"))?;
        let interrupts = command.interrupts();
        let changes_item = command.changes_item();
        let seek = match command {
            Command::Seek(seconds) => Some((revision, seconds)),
            _ => None,
        };
        let shuffle = match command {
            Command::Shuffle { enabled, .. } => Some((revision, enabled)),
            _ => None,
        };
        let fences_preparation = command.fences_preparation();
        let preparation = if fences_preparation {
            revision
        } else {
            self.preparation
        };
        {
            let mut inbox = self.shared.inbox.lock().unwrap();
            if inbox.closed || inbox.stop_requested {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let priority = matches!(command, Command::Pause | Command::Stop);
            inbox.commands.retain(|pending| {
                !matches!(
                    (&command, &pending.command),
                    (Command::Volume(_), Command::Volume(_))
                        | (Command::Seek(_), Command::Seek(_))
                        | (Command::RefreshCatalog, Command::RefreshCatalog)
                        | (Command::ReadStorage, Command::ReadStorage)
                )
            });
            if inbox.commands.len() == 32 && !priority {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let mut envelope = Envelope {
                audio_notice,
                revision,
                preparation,
                command,
            };
            if inbox.commands.len() == 32 {
                if matches!(
                    inbox.priority.as_ref().map(|pending| &pending.command),
                    Some(Command::Stop)
                ) && matches!(envelope.command, Command::Pause)
                {
                    envelope.command = Command::Stop;
                }
                inbox.priority = Some(envelope);
            } else {
                inbox.commands.push_back(envelope);
            }
            self.shared.waveform_cancelled.store(true, Ordering::SeqCst);
            self.revision = revision;
            if fences_preparation {
                self.preparation = preparation;
                self.shared.preparation.store(preparation, Ordering::SeqCst);
                self.shared.cancelled.store(true, Ordering::SeqCst);
            }
        }
        if interrupts {
            self.native.pause();
        }
        if changes_item {
            self.seek = None;
        }
        if seek.is_some() {
            // The host redraws right after a command: show the target before the worker answers.
            self.seek = seek;
            self.status.hold_seek(&mut self.seek);
        }
        if shuffle.is_some() {
            self.shuffle = shuffle;
            self.status.hold_shuffle(&mut self.shuffle);
        }
        self.shared.changed.notify_one();
        Ok(revision)
    }
    /// Keep only the latest browse packet, independently of the bounded playback queue.
    pub fn browse(&mut self, request: Request) -> io::Result<u64> {
        self.poll_inner(false, &mut |_, _| {})?;
        let revision = self
            .revision
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Playback command identity exhausted"))?;
        {
            let mut inbox = self.shared.inbox.lock().unwrap();
            if inbox.closed || inbox.stop_requested {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            inbox.browse = Some((revision, request));
            self.shared
                .browse_revision
                .store(revision, Ordering::Relaxed);
            self.shared.waveform_cancelled.store(true, Ordering::SeqCst);
            self.revision = revision;
        }
        self.shared.changed.notify_one();
        Ok(revision)
    }
    /// Main-thread event delivery and acknowledgements only; retained buffers bound every message.
    pub fn poll(&mut self) -> io::Result<bool> {
        self.poll_with_catalog(&mut |_, _| {})
    }
    /// Repair view state while both snapshots are borrowed; old catalog storage retires on the worker.
    pub fn poll_with_catalog(
        &mut self,
        changed: &mut dyn FnMut(&lw_ui::catalog::Catalog, &lw_ui::catalog::Catalog),
    ) -> io::Result<bool> {
        let shown = self.status.shown();
        #[cfg(target_os = "ios")]
        let blocked = self.deliver_audio_session()?;
        #[cfg(not(target_os = "ios"))]
        let blocked = false;
        let updated = self.poll_inner(!blocked, changed)?;
        if let Some(mut media) = self.media.take() {
            let result = media.deliver(self).and_then(|_| media.sync(&self.status));
            self.media = Some(media);
            result?;
        }
        Ok(updated || shown != self.status.shown())
    }
    #[cfg(target_os = "ios")]
    fn deliver_audio_session(&mut self) -> io::Result<bool> {
        let session = self.shared.audio_session.clone();
        for _ in 0..32 {
            let Some(notification) = session.peek()? else {
                return Ok(false);
            };
            if notification.event.pauses() {
                self.native.pause();
                self.shared.cancelled.store(true, Ordering::SeqCst);
                self.shared.waveform_cancelled.store(true, Ordering::SeqCst);
            }
            match self.command_with_notice(
                Command::AudioSession(notification.event),
                Some(notification.clone()),
            ) {
                Ok(_) => session.acknowledge(notification),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                Err(error) => return Err(error),
            }
        }
        Ok(session.peek()?.is_some())
    }
    fn poll_inner(
        &mut self,
        apply_output: bool,
        changed: &mut dyn FnMut(&lw_ui::catalog::Catalog, &lw_ui::catalog::Catalog),
    ) -> io::Result<bool> {
        self.native.run_loop(Duration::ZERO);
        let mut batch = [None; 64];
        let mut count = 0;
        let mut fault = None;
        while count < batch.len() {
            match self.native.event() {
                Ok(Some(event)) => {
                    if event.kind == Kind::EngineFailed {
                        self.faulted = true;
                        self.native.pause();
                    }
                    if matches!(
                        event.kind,
                        Kind::Started | Kind::Finished | Kind::Failed | Kind::EngineFailed
                    ) {
                        batch[count] = Some(event);
                        count += 1;
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    fault = Some(error);
                    self.native.stop();
                    self.faulted = true;
                    break;
                }
            }
        }
        let snapshot = self.native.snapshot();
        let poll = match self.shared.exchange(
            &mut self.feedback,
            &batch[..count],
            snapshot,
            fault,
            apply_output,
            &self.catalog,
            self.status.revision,
        ) {
            Ok(poll) => poll,
            Err(error) => {
                self.native.pause();
                return Err(error);
            }
        };
        if poll.worker_changed {
            self.shared.changed.notify_one();
        }
        if poll.stop_requested {
            if !poll.stopped {
                self.native.stop();
                self.feedback.stopped = true;
            }
            drop(poll.output);
        } else if let Some(output) = poll.output {
            let result = if output.preparation != self.preparation {
                Ok(false)
            } else if self.faulted
                && !matches!(output.operation, Operation::Reset | Operation::Stop)
            {
                Err(io::Error::other(
                    "The audio engine must be reset before retrying",
                ))
            } else {
                self.apply(output.operation)
            };
            let snapshot = self.native.snapshot();
            debug_assert!(self.feedback.ack.is_none());
            self.feedback.ack = Some(Ack { result, snapshot });
        }
        let catalog_changed = self
            .feedback
            .adopt(&mut self.catalog, poll.catalog, changed);
        // a newer position within the same ticks is kept, not reported: nothing on screen changes
        let mut status_changed = false;
        if let Some(mut status) = poll.status {
            status.hold_seek(&mut self.seek);
            status.hold_shuffle(&mut self.shuffle);
            status_changed =
                status.shown() != self.status.shown() || status.shuffled != self.status.shuffled;
            self.status = status;
        }
        if self.feedback.pending() {
            (self.shared.wake)();
        }
        Ok(catalog_changed || status_changed)
    }
    fn apply(&mut self, operation: Operation) -> io::Result<bool> {
        match operation {
            Operation::Install {
                ticket,
                item,
                replace,
            } => {
                if replace {
                    self.native.replace(ticket.generation, item)?;
                } else {
                    return self.native.append(
                        ticket.generation,
                        self.native.snapshot().token,
                        &item,
                    );
                }
            }
            Operation::Trim {
                generation,
                current,
                keep,
            } => return self.native.trim(generation, current, keep),
            Operation::Advance {
                generation,
                current,
                next,
            } => {
                let actual = self.native.snapshot();
                if actual.generation != generation
                    || actual.token != current
                    || actual.queued[1] != next
                {
                    return Ok(false);
                }
                self.native.advance();
            }
            Operation::Intent(playing) => {
                if playing {
                    self.native.play();
                } else {
                    self.native.pause();
                }
            }
            Operation::Volume(volume) => self.native.set_volume(volume)?,
            Operation::Seek(seconds) => self.native.seek(seconds)?,
            Operation::Stop => self.native.stop(),
            Operation::Reset => {
                self.native.stop();
                let mut player = Player::open()?;
                player.set_wake(Some(self.shared.wake));
                self.native = player;
                self.faulted = false;
            }
        }
        Ok(true)
    }
    /// Playing progress is sampled when its display next changes (`lw_ui::next_tick`, 4 to 6 times a second) plus
    /// a little for the worker's round trip; paused and empty players wake the host through native events.
    pub fn poll_interval(&self) -> Option<Duration> {
        self.status.wants_playback.then(|| {
            let wait = lw_ui::next_tick(self.status.duration, self.status.position) + 0.005;
            Duration::from_secs_f64(wait.clamp(0.02, 1.0))
        })
    }
    pub fn run_loop(&mut self, wait: Duration) {
        self.native.run_loop(wait);
    }
}
impl Drop for Controller {
    fn drop(&mut self) {
        self.media.take();
        let last = self.native.snapshot();
        self.native.stop();
        self.shared.cancelled.store(true, Ordering::SeqCst);
        self.shared.waveform_cancelled.store(true, Ordering::SeqCst);
        let output = {
            let mut inbox = self.shared.inbox.lock().unwrap();
            self.feedback.flush(&mut inbox);
            inbox.native = last;
            inbox.closed = true;
            inbox.output.take()
        };
        drop(output);
        self.shared.changed.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

mod types;
pub use types::{Command, Status};
mod mailbox;
use mailbox::*;
mod worker;
use worker::*;

mod background;
mod commands;
mod lyrics;
mod state;

#[cfg(test)]
mod tests;
