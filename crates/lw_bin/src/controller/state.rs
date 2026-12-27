//! Worker-owned native reconciliation and coalesced immutable publications.
use super::*;

impl Worker {
    pub(super) fn acknowledge(&mut self, ack: Ack) -> io::Result<()> {
        let rejected = matches!(&ack.result, Ok(false));
        let Some(pending) = self.pending.take() else {
            return Err(io::Error::other(
                "Unexpected native playback acknowledgement",
            ));
        };
        match ack.result {
            Ok(true) => match pending {
                Pending::Install { ticket, replace } => {
                    self.session.installed(ticket);
                    if replace {
                        self.intent = false;
                    }
                }
                Pending::Intent(intent) => self.intent = intent,
                Pending::Stop | Pending::Reset => {
                    self.intent = false;
                    if matches!(pending, Pending::Reset) {
                        self.reset = false;
                    }
                }
                Pending::Volume | Pending::Trim | Pending::Advance(_) | Pending::Seek(_) => {}
            },
            Ok(false) => {
                if let Pending::Install { ticket, .. } = pending {
                    self.session.retry_request(ticket);
                }
            }
            Err(error) => self.session_error(error),
        }
        self.observe(ack.snapshot);
        if rejected && let Pending::Advance(ticket) = pending {
            let autoplay = self.session.transport().wants_playback();
            if self.commit_selection(ticket) && autoplay {
                let action = self.session.play();
                self.action(action);
            }
        }
        Ok(())
    }
    pub(super) fn save_resume(&mut self, snapshot: Snapshot, final_sample: bool) {
        if snapshot.status != 1
            || snapshot.token == 0
            || !snapshot.position.is_finite()
            || !snapshot.duration.is_finite()
            || snapshot.duration <= 0.0
        {
            return;
        }
        let Some(ticket) = self.leases.iter().flatten().find(|ticket| {
            ticket.token == snapshot.token && ticket.generation == snapshot.generation
        }) else {
            return;
        };
        if self.saved_resume.is_some_and(|(token, seconds)| {
            token == snapshot.token
                && (seconds == snapshot.position
                    || (!final_sample && (seconds - snapshot.position).abs() < 5.0))
        }) || self
            .saved_resume
            .is_none_or(|(token, _)| token != snapshot.token)
            && snapshot.position <= 0.0
        {
            return;
        }
        let resume = lw_core::discovery::ResumePosition {
            song: ticket.entry.song_id,
            position: snapshot.position,
            duration: snapshot.duration,
            ..Default::default()
        };
        match self.library.repository.save_resume(resume, now()) {
            Ok(()) => self.saved_resume = Some((snapshot.token, snapshot.position)),
            Err(error) => eprintln!("LocalWave listening position: {error}"),
        }
    }

    pub(super) fn observe(&mut self, snapshot: Snapshot) {
        let previous = self.native;
        if previous.token != snapshot.token {
            self.save_resume(previous, true);
        }
        self.save_resume(snapshot, previous.playing() && !snapshot.playing());
        self.native = snapshot;
        // A gapless advance, a repeat of the same entry included, leaves the seek's item behind.
        if previous.token != 0 && snapshot.token != 0 && previous.token != snapshot.token {
            self.seek = None;
        }
        if snapshot.token != 0 {
            if let Some(ticket) = self
                .leases
                .iter()
                .flatten()
                .find(|ticket| {
                    ticket.token == snapshot.token && ticket.generation == snapshot.generation
                })
                .copied()
                && !self
                    .stream_fallbacks
                    .iter()
                    .flatten()
                    .any(|(failed, _)| *failed == ticket)
            {
                self.session.reconcile_native(ticket);
            }
            self.session.update(Reading {
                generation: snapshot.generation,
                token: snapshot.token,
                position: snapshot.position,
                duration: snapshot.duration,
                ready: snapshot.status == 1,
                playing: snapshot.playing(),
                waiting: snapshot.time_control == 1,
            });
        } else if previous.token != 0
            && previous.generation == self.session.transport().generation()
        {
            self.empty_from = Some(previous.generation);
        }
    }
    pub(super) fn event(&mut self, event: Event) {
        match event.kind {
            Kind::EngineFailed => self.session_error(io::Error::other(event.message())),
            Kind::Failed => {
                let matches_event = |ticket: &Ticket| {
                    ticket.token == event.token()
                        && ticket.generation == event.generation()
                        && ticket.entry.id == event.occurrence()
                };
                let leased = self.leases.iter().flatten().any(matches_event);
                let ticket = self
                    .session
                    .planned()
                    .into_iter()
                    .flatten()
                    .find(matches_event);
                let selection = self.pending_selection();
                if leased
                    && !self.settings.simulate_no_network
                    && self.library.retry_remote_playback(event.token())
                    && let Some(failed) = ticket
                    && let Some(mut retry) = self.session.retry_installed_file(failed)
                {
                    if selection == Some(failed)
                        && self.session.current_ticket() != Some(retry)
                        && let Action::Load(selected) = self.session.select(retry.entry.id, true)
                    {
                        retry = selected;
                    }
                    for slot in &mut self.stream_fallbacks {
                        if slot.is_some_and(|(_, retry)| !self.session.expected(retry)) {
                            *slot = None;
                        }
                    }
                    let slot = self
                        .stream_fallbacks
                        .iter_mut()
                        .find(|slot| slot.is_none())
                        .expect("At most three playback tickets can retry");
                    *slot = Some((failed, retry));
                    if self.session.current_ticket() == Some(retry) {
                        if self.seek.is_none()
                            && self.native.token == failed.token
                            && self.native.position > 0.0
                        {
                            self.seek = Some((retry.entry.id, self.native.position));
                        }
                        self.action(Action::Load(retry));
                    }
                    return;
                }
                if leased && let Err(error) = self.library.record_playback_failure(event.token()) {
                    eprintln!("LocalWave native file failure state: {error}");
                }
                if let Some(ticket) = ticket {
                    let action = self.session.file_failed(ticket);
                    self.action(action);
                } else if let Some(entry) = self
                    .session
                    .queue()
                    .entries()
                    .iter()
                    .find(|entry| entry.id == event.occurrence())
                    .copied()
                {
                    self.session.retired_failure(event.generation(), entry);
                }
                if self.session.notice().is_some() || self.session.error().is_some() {
                    self.message = Arc::from(event.message());
                }
            }
            Kind::Finished => {
                if let Some(ticket) = self.leases.iter().flatten().find(|ticket| {
                    ticket.token == event.token() && ticket.generation == event.generation()
                }) {
                    let resume = lw_core::discovery::ResumePosition {
                        song: ticket.entry.song_id,
                        position: 0.0,
                        duration: event.duration(),
                        ..Default::default()
                    };
                    if let Err(error) = self.library.repository.save_resume(resume, now()) {
                        eprintln!("LocalWave completed listening position: {error}");
                    }
                }
                self.session
                    .finished(event.generation(), event.token(), event.duration())
            }
            _ => {}
        }
    }
    pub(super) fn action(&mut self, action: Action) {
        if let Action::Advance { generation, token } = action {
            self.advance = Some((generation, token));
        } else if matches!(action, Action::Load(_) | Action::Stop | Action::Ended) {
            self.advance = None;
        }
    }
    pub(super) fn pending_selection(&self) -> Option<Ticket> {
        self.advance
            .and_then(|(generation, token)| {
                self.session
                    .planned()
                    .into_iter()
                    .flatten()
                    .find(|ticket| ticket.generation == generation && ticket.token == token)
            })
            .or(match self.pending {
                Some(Pending::Advance(ticket)) => Some(ticket),
                _ => None,
            })
    }
    pub(super) fn commit_selection(&mut self, ticket: Ticket) -> bool {
        if ticket.generation != self.session.transport().generation()
            || matches!(
                self.session.transport().phase(),
                Phase::Stopped | Phase::Ended | Phase::Failed
            )
            || self.native.token == ticket.token
            || !self.native.queued.contains(&ticket.token)
            || !self.session.queue().entries().contains(&ticket.entry)
        {
            return false;
        }
        self.advance = None;
        self.session.select(ticket.entry.id, false);
        true
    }
    pub(super) fn dirty_catalog(&mut self) {
        self.catalog_dirty = true;
        self.shared.inbox.lock().unwrap().catalog_pending = true;
    }
    pub(super) fn publish_catalog(&self) {
        self.shared.publish_catalog(&self.catalog);
    }
    pub(super) fn publish(&mut self) {
        let cursor = self.session.queue().current_index();
        let can_undo = self.undo.is_some();
        if self.queue_dirty
            || self.queue.as_ref().is_none_or(|queue| {
                queue.current != cursor
                    || queue.can_undo != can_undo
                    || !Arc::ptr_eq(&queue.context, &self.context)
            })
        {
            let entries = if self.queue_dirty {
                Arc::from(self.session.queue().entries())
            } else {
                self.queue.as_ref().unwrap().entries.clone()
            };
            let revision = self
                .queue
                .as_ref()
                .map_or(1, |queue| queue.revision.wrapping_add(1));
            let queue = Arc::new(lw_ui::queue::Snapshot::new(
                revision,
                entries,
                cursor,
                self.context.clone(),
                can_undo,
            ));
            self.queue = Some(queue.clone());
            self.catalog.queue = Some(queue);
            self.queue_dirty = false;
            self.publish_catalog();
        }
        let current = self.session.queue().current();
        let id = current.map(|entry| entry.song_id);
        if id != self.metadata_id {
            self.waveform_key = None;
            self.waveform = None;
            self.metadata_id = id;
            let fetched = match id
                .map(|id| self.library.repository.get_song(id))
                .transpose()
            {
                Ok(song) => song.flatten(),
                Err(error) => {
                    self.message = Arc::from(error.to_string());
                    None
                }
            };
            // A removed library row can still own the current physical cached item.
            let song = fetched.as_ref().or_else(|| {
                current
                    .filter(|entry| entry.id == self.native.occurrence && self.native.token != 0)
                    .and_then(|_| self.library.playback_song(self.native.token))
                    .filter(|song| song.id == id)
            });
            if let Some(song) = song {
                self.title = Arc::from(song.title.as_str());
                self.artist = Arc::from(song.artist.as_str());
                self.album = Arc::from(song.album.as_str());
                self.length = song
                    .duration
                    .filter(|seconds| seconds.is_finite())
                    .unwrap_or(0.0);
                self.labels_id = id;
            } else if self.labels_id != id {
                self.title = self.empty.clone();
                self.artist = self.empty.clone();
                self.album = self.empty.clone();
                self.length = 0.0;
                self.labels_id = id;
            }
            // else: the current song's row was deleted; it keeps the labels it was playing with.
        }
        let transport = self.session.transport();
        let shuffled = self.session.queue().shuffled();
        let queue_from = if Arc::ptr_eq(&self.status.context, &self.context)
            && self.status.shuffled == shuffled
        {
            self.status.queue_from.clone()
        } else {
            Arc::from(format!(
                "From {}{}",
                self.context.title(),
                if shuffled { " · shuffled" } else { "" }
            ))
        };
        let mut status = Status {
            settings: self.settings,
            cache_usage: self.cache_usage.clone(),
            settings_message: self.settings_message.clone(),
            storage_busy: self.storage_pending,
            sharing: self.share_pending.is_some(),
            waveform: self.waveform,
            downloads: self.downloads(),
            context: self.context.clone(),
            queue_from,
            revision: self.status.revision,
            stable_revision: self.status.stable_revision,
            initialized: true,
            processed_command: self.revision,
            generation: transport.generation(),
            current,
            queue_len: self.session.queue().entries().len(),
            current_index: self.session.queue().current_index(),
            phase: transport.phase(),
            wants_playback: transport.wants_playback(),
            fault: transport.fault(),
            repeat: self.session.repeat(),
            shuffled,
            position: transport.position(),
            duration: match transport.duration() {
                read if read > 0.0 => read,
                _ => self.length,
            },
            volume: self.saved.volume.unwrap_or(1.0),
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            message: self.message.clone(),
            toast: self.toast.clone(),
        };
        // Readings taken before the player applied a seek must not replace its target.
        if let Some(seconds) = self.queued_seek().or(match self.pending {
            Some(Pending::Seek(seconds)) => Some(seconds),
            _ => None,
        }) {
            status.show_seek(seconds);
        }
        let shown = self.status.shown();
        if self.status.update(status) {
            let mut inbox = self.shared.inbox.lock().unwrap();
            inbox.catalog_pending = self.catalog_dirty || self.browse_dirty;
            inbox.status = self.status.clone();
            #[cfg(test)]
            self.shared.changed.notify_all();
            drop(inbox);
            // A position that shows nothing new waits for the host's next progress poll: waking it would poll the
            // native player, whose newer position comes back here, a loop at the host's frame rate.
            if self.status.shown() != shown {
                (self.shared.wake)();
            }
        }
    }
}
