//! Dispatch retains the common fencing, queue persistence and audio-notice acknowledgement.
use super::*;

impl Worker {
    pub(super) fn command(&mut self, mut envelope: Envelope) -> io::Result<()> {
        if let Command::ShuffleAll {
            songs,
            seed,
            context,
        } = &envelope.command
        {
            let mut songs = songs.clone();
            lw_core::queue::shuffle_songs(Arc::make_mut(&mut songs), *seed);
            envelope.command = Command::Configure {
                songs,
                start: 0,
                autoplay: true,
                context: context.clone(),
            };
        }
        let mut initial_seek = None;
        if let Command::ConfigureAt {
            songs,
            start,
            context,
            seconds,
        } = &envelope.command
        {
            initial_seek = Some(*seconds);
            envelope.command = Command::Configure {
                songs: songs.clone(),
                start: *start,
                autoplay: true,
                context: Some(context.clone()),
            };
        }
        if matches!(envelope.command, Command::Toggle) {
            envelope.command = if self.session.transport().wants_playback() {
                Command::Pause
            } else {
                Command::Play
            };
        }
        self.revision = self.revision.max(envelope.revision);
        self.preparation = self.preparation.max(envelope.preparation);
        let session_pause =
            matches!(&envelope.command, Command::AudioSession(event) if event.pauses());
        if (session_pause
            || matches!(
                envelope.command,
                Command::Next | Command::Previous | Command::Pause | Command::Stop
            ))
            && let Some(ticket) = self.pending_selection()
        {
            self.commit_selection(ticket);
        }
        let adding = match &envelope.command {
            Command::Append(songs) | Command::InsertNext(songs) => songs.len(),
            _ => 0,
        };
        if adding > 0 && self.session.queue().entries().len() + adding > 1_000_000 {
            self.message = Arc::from("The queue is full");
            return Ok(());
        }
        let keep_undo = matches!(
            envelope.command,
            Command::ClearUpcoming | Command::UndoClear
        );
        if envelope.command.interrupts() {
            self.intent = false;
        }
        if envelope.command.changes_item() {
            self.seek = None;
        }
        let mut structural = false;
        let action = match envelope.command {
            command @ (Command::Select { .. }
            | Command::Play
            | Command::Toggle
            | Command::AudioSession(_)
            | Command::Pause
            | Command::Stop
            | Command::Next
            | Command::Previous
            | Command::Seek(_)
            | Command::PlayLyric { .. }
            | Command::Repeat(_)) => self.playback_command(command)?,
            command @ (Command::Configure { .. }
            | Command::ConfigureAt { .. }
            | Command::ShuffleAll { .. }
            | Command::Shuffle { .. }
            | Command::Reorder { .. }
            | Command::MoveUpcoming { .. }
            | Command::MoveEntry { .. }
            | Command::Remove(_)
            | Command::Append(_)
            | Command::InsertNext(_)
            | Command::ClearUpcoming
            | Command::UndoClear) => self.queue_command(command, &mut structural)?,
            command @ (Command::Volume(_) | Command::ReadStorage | Command::Setting(_)) => {
                self.settings_command(command)?
            }
            command @ (Command::SaveQueue(_)
            | Command::DismissNotice
            | Command::RefreshCatalog
            | Command::TogglePins(_)
            | Command::SetFavorite { .. }
            | Command::AddToList(..)
            | Command::RemoveFromList(..)
            | Command::UndoListEdit(_)
            | Command::CreateList(..)
            | Command::RenameList(..)
            | Command::DeleteList(_)
            | Command::ReorderList(..)
            | Command::RetryDownload(_)
            | Command::EditMetadata(_)
            | Command::DeleteSong(_)
            | Command::Reveal(_)
            | Command::Share(..)) => self.library_command(command)?,
        };
        if let (Some(seconds), Action::Load(ticket)) = (initial_seek, action) {
            self.seek = Some((ticket.entry.id, seconds));
        }
        self.action(action);
        if structural && !keep_undo {
            self.undo = None;
        }
        if structural {
            self.queue_dirty = true;
            self.saved.song_ids.clear();
            self.saved.song_ids.extend(
                self.session
                    .queue()
                    .entries()
                    .iter()
                    .map(|entry| entry.song_id),
            );
            self.saved.current_index = self.session.queue().current_index().unwrap_or(0) as i64;
            self.library.save_player_state(&self.saved)?;
        }
        if let Some(notice) = envelope.audio_notice {
            notice.mark_processed();
        }
        Ok(())
    }
    fn playback_command(&mut self, command: Command) -> io::Result<Action> {
        Ok(match command {
            Command::Select {
                occurrence,
                autoplay,
            } => self.session.select(occurrence, autoplay),
            Command::Play => {
                self.message = self.empty.clone();
                self.session.play()
            }
            Command::Toggle => {
                unreachable!("Toggle resolves before committing a pending selection")
            }
            Command::AudioSession(event) => match event {
                AudioEvent::Began => {
                    self.session.interruption_began();
                    Action::None
                }
                AudioEvent::Ended { resume } => self.session.interruption_ended(resume),
                AudioEvent::OutputUnavailable => {
                    self.session.output_unavailable();
                    Action::None
                }
                AudioEvent::Reset => {
                    self.session_error(io::Error::other(
                        "The audio service restarted. Play to try again.",
                    ));
                    Action::None
                }
                AudioEvent::Overflow => {
                    self.session_error(io::Error::other(
                        "Audio-session notifications overflowed; playback was paused",
                    ));
                    Action::None
                }
            },
            Command::Pause => {
                self.session.pause();
                Action::None
            }
            Command::Stop => {
                self.session.stop();
                self.advance = None;
                Action::Stop
            }
            Command::Next => self.session.next_song(),
            Command::Previous => self.session.previous(),
            Command::Seek(seconds) => {
                self.seek = self
                    .session
                    .queue()
                    .current()
                    .map(|entry| (entry.id, seconds.max(0.0)));
                Action::None
            }
            Command::PlayLyric {
                occurrence,
                seconds,
            } => {
                if self
                    .session
                    .queue()
                    .current()
                    .is_some_and(|entry| entry.id == occurrence)
                {
                    self.seek = Some((occurrence, seconds));
                    self.message = self.empty.clone();
                    self.session.play()
                } else {
                    Action::None
                }
            }
            Command::Repeat(mode) => {
                self.session.set_repeat(mode);
                Action::None
            }
            _ => unreachable!("command family dispatched above"),
        })
    }
    fn queue_command(&mut self, command: Command, structural: &mut bool) -> io::Result<Action> {
        Ok(match command {
            Command::Configure {
                songs,
                start,
                autoplay,
                context,
            } => {
                let context_data = context
                    .as_ref()
                    .map(|value| self.library.playback_context_data(value))
                    .transpose()?;
                self.session.configure(&songs, start);
                self.context = context.unwrap_or_else(|| Arc::new(PlaybackContext::Library));
                self.saved.context_data = context_data;
                self.undo = None;
                self.advance = None;
                self.message = self.empty.clone();
                *structural = true;
                self.session
                    .queue()
                    .current()
                    .map_or(Action::None, |entry| {
                        self.session.select(entry.id, autoplay)
                    })
            }
            Command::ShuffleAll { .. } | Command::ConfigureAt { .. } => {
                unreachable!("translated to Configure on the worker")
            }
            Command::Shuffle { enabled, seed } => {
                self.session.set_shuffle(enabled, seed);
                *structural = true;
                Action::None
            }
            Command::Reorder {
                indices,
                destination,
            } => {
                *structural = self.session.reorder(&indices, destination);
                Action::None
            }
            Command::MoveUpcoming { occurrence, before } => {
                *structural = self.session.move_upcoming(occurrence, before);
                Action::None
            }
            Command::MoveEntry { occurrence, before } => {
                *structural = self.session.move_entry(occurrence, before);
                Action::None
            }
            Command::Remove(occurrence) => {
                *structural = self.session.remove(occurrence);
                Action::None
            }
            Command::Append(songs) => {
                for song in songs.iter() {
                    self.session.append(*song);
                }
                *structural = true;
                self.toast = Some((self.revision, Arc::from("Added to queue"), false));
                Action::None
            }
            Command::InsertNext(songs) => {
                let count = self.session.queue().entries().len();
                let after = self.session.queue().current_index().map(|index| index + 1);
                for song in songs.iter() {
                    self.session.append(*song);
                }
                // An empty queue makes the first append current; nothing needs to move.
                if let (Some(after), true) = (after, count > 0) {
                    let moved: Vec<usize> = (count..count + songs.len()).collect();
                    self.session.reorder(&moved, after.min(count));
                }
                *structural = true;
                self.toast = Some((self.revision, Arc::from("Plays next"), false));
                Action::None
            }
            Command::ClearUpcoming => {
                if self
                    .session
                    .queue()
                    .current_index()
                    .is_some_and(|index| index + 1 < self.session.queue().entries().len())
                {
                    self.undo = Some(self.session.queue().entries().to_vec());
                    self.session.clear_upcoming();
                    *structural = true;
                }
                Action::None
            }
            Command::UndoClear => {
                if let Some(entries) = self.undo.take() {
                    *structural = self.session.restore(&entries);
                }
                Action::None
            }
            _ => unreachable!("command family dispatched above"),
        })
    }
    fn settings_command(&mut self, command: Command) -> io::Result<Action> {
        Ok(match command {
            Command::Volume(volume) => {
                if self.saved.volume != Some(volume) {
                    self.library.save_player_volume(volume)?;
                    self.saved.volume = Some(volume);
                }
                Action::None
            }
            Command::ReadStorage => {
                self.storage_pending = true;
                Action::None
            }
            Command::Setting(change) => {
                let next = self.settings.applying(change)?;
                if next != self.settings {
                    match self.library.save_settings(&next) {
                        Ok(()) => {
                            self.storage_pending |= next.cache_gb != self.settings.cache_gb;
                            if next.download_ahead != self.settings.download_ahead {
                                self.deferred = [None; 3];
                            }
                            if next.simulate_no_network != self.settings.simulate_no_network {
                                self.deferred = [None; 3];
                                self.session.invalidate_upcoming();
                                if next.simulate_no_network
                                    && let Some(ticket) = self.session.current_ticket()
                                    && self.library.remote_playback(ticket.token)
                                    && let Some(retry) = self.session.retry_installed_file(ticket)
                                {
                                    self.seek = Some((retry.entry.id, self.native.position));
                                    self.action(Action::Load(retry));
                                }
                            }
                            self.settings = next;
                            self.settings_message = self.empty.clone();
                        }
                        Err(error) => {
                            eprintln!("LocalWave settings: {error}");
                            self.settings_message =
                                Arc::from("Could not save this setting. Try again.");
                        }
                    }
                }
                Action::None
            }
            _ => unreachable!("command family dispatched above"),
        })
    }
    fn library_command(&mut self, command: Command) -> io::Result<Action> {
        Ok(match command {
            Command::SaveQueue(name) => {
                if self.saved.song_ids.is_empty() {
                    self.message =
                        Arc::from("The queue is empty. Add tracks before saving a playlist.");
                } else {
                    match self.library.repository.create_playlist_with_songs(
                        name.as_str().trim(),
                        &self.saved.song_ids,
                        now(),
                    ) {
                        Ok(_) => {
                            self.dirty_catalog();
                            self.metadata_id = None;
                            self.message = Arc::from("Playlist saved.");
                        }
                        Err(error) => {
                            eprintln!("LocalWave save queue: {error}");
                            self.message = Arc::from("Could not save the playlist. Try again.");
                        }
                    }
                }
                Action::None
            }
            Command::DismissNotice => {
                self.session.dismiss_notice();
                self.message = self.empty.clone();
                Action::None
            }
            Command::RefreshCatalog => {
                self.dirty_catalog();
                self.request_copies();
                Action::None
            }
            Command::TogglePins(songs) => {
                match self.library.toggle_pins(&songs) {
                    Ok(pinned) => {
                        if pinned {
                            self.request_copies();
                            self.queue_pinned_lyrics(&songs);
                        } else {
                            self.transfers.forget(&songs);
                            self.forget_pinned_lyrics(&songs);
                        }
                        self.dirty_catalog();
                        self.message = self.empty.clone();
                    }
                    Err(error) => {
                        eprintln!("LocalWave keep offline: {error}");
                        self.message = Arc::from(
                            "Could not change kept songs. Refresh or reconnect the source and try again.",
                        );
                    }
                }
                Action::None
            }
            Command::SetFavorite { song, on } => {
                match self.library.set_favorite(song, on) {
                    Ok(()) => {
                        self.dirty_catalog();
                        self.message = self.empty.clone();
                    }
                    Err(error) => {
                        eprintln!("LocalWave favorite: {error}");
                        self.message =
                            Arc::from("Could not change Favorites. Refresh and try again.");
                    }
                }
                Action::None
            }
            Command::AddToList(list, songs) => self.edit_list(list, &songs, true),
            Command::RemoveFromList(list, songs) => self.edit_list(list, &songs, false),
            Command::UndoListEdit(revision) => {
                if self
                    .toast
                    .as_ref()
                    .is_some_and(|(id, _, undo)| *id == revision && *undo)
                    && self
                        .list_undo
                        .as_ref()
                        .is_some_and(|undo| undo.revision == revision)
                    && let Some(undo) = self.list_undo.take()
                {
                    use super::worker::ListEdit;
                    let repo = &mut self.library.repository;
                    let result = match undo.edit {
                        ListEdit::Membership {
                            list,
                            before,
                            after,
                        } => repo
                            .undo_playlist_membership(list, &after, &before)
                            .map(|()| 0),
                        ListEdit::Delete(list) => repo.restore_deleted_playlist(list),
                    }
                    .map_err(io::Error::other);
                    self.toast = match &result {
                        Ok(missing @ 1..) => Some((
                            self.revision,
                            Arc::from(if *missing == 1 {
                                "List restored. 1 song is no longer available.".to_owned()
                            } else {
                                format!("List restored. {missing} songs are no longer available.")
                            }),
                            false,
                        )),
                        _ => None,
                    };
                    self.list_result(result.map(drop), "undo the list change", "")
                } else {
                    Action::None
                }
            }
            Command::CreateList(name, songs) => {
                let result = self.library.create_list(name.as_str(), &songs, now());
                self.list_result(result, "create the list", "")
            }
            Command::RenameList(list, name) => {
                let result = self.library.rename_list(list, name.as_str(), now());
                self.list_result(result, "rename the list", "")
            }
            Command::DeleteList(list) => {
                let removed = match self.library.repository.delete_playlist_with_undo(list) {
                    Ok(removed) => removed,
                    Err(error) => {
                        return Ok(self.list_result(
                            Err(io::Error::other(error)),
                            "delete the list",
                            "",
                        ));
                    }
                };
                let text = format!("Deleted “{}”", lw_ui::clip(&removed.name));
                self.show_list_undo(super::worker::ListEdit::Delete(removed), text);
                if matches!(&*self.context, PlaybackContext::Playlist { id, .. } if *id == list) {
                    // Playback keeps running; only its origin label falls back, as for an unknown context.
                    self.context = Arc::new(PlaybackContext::Library);
                    self.saved.context_data = None;
                    self.library.save_player_state(&self.saved)?;
                }
                self.list_result(Ok(()), "delete the list", "")
            }
            Command::ReorderList(list, order) => {
                let result = self.library.reorder_list(list, &order);
                self.list_result(result, "reorder the list", "")
            }
            Command::EditMetadata(edit) => {
                let result = self.library.edit_metadata(&edit, now());
                if result.is_ok() {
                    // The current song's title/artist/album are republished on the next status.
                    self.metadata_id = None;
                }
                self.list_result(result, "save the metadata", "")
            }
            Command::DeleteSong(song) => {
                // Rows only: the queue keeps its occurrences and a current native item
                // keeps its metadata and cache lease until retirement, as for source removal.
                let result = self.library.delete_song(song);
                self.list_result(
                    result,
                    "delete the song",
                    "Removed from the library. The file was not deleted.",
                )
            }
            Command::RetryDownload(song) => {
                match self.library.retry_download(song) {
                    Ok(()) => {
                        self.request_copies();
                        self.dirty_catalog();
                        self.message = self.empty.clone();
                    }
                    Err(error) => {
                        eprintln!("LocalWave retry download: {error}");
                        self.message =
                            Arc::from("Could not retry this download. Refresh and try again.");
                    }
                }
                Action::None
            }
            Command::Reveal(song) => {
                if let Err(error) = self.library.reveal_song(song, now()) {
                    eprintln!("LocalWave reveal: {error}");
                    self.message = Arc::from(
                        "Could not show this file. Reconnect its source folder and try again.",
                    );
                }
                Action::None
            }
            // Copies run later in the background slot so this status shows `sharing` first.
            Command::Share(songs, anchor) => {
                self.share_pending.get_or_insert((songs, anchor));
                Action::None
            }
            _ => unreachable!("command family dispatched above"),
        })
    }
    fn edit_list(&mut self, list: i64, songs: &[i64], add: bool) -> Action {
        use super::worker::ListEdit;
        let result = self
            .library
            .repository
            .edit_playlist_membership(list, songs, add)
            .map_err(io::Error::other);
        match result {
            Ok((_, before, after)) if before == after => {
                self.toast = Some((
                    self.revision,
                    Arc::from(if add {
                        "Already in the list"
                    } else {
                        "Already removed from the list"
                    }),
                    false,
                ));
                Action::None
            }
            Ok((name, before, after)) => {
                let count = before.len().abs_diff(after.len());
                let name = lw_ui::clip(&name);
                let text = if add {
                    format!("Added {count} to “{name}”")
                } else {
                    format!("Removed {count} from “{name}”")
                };
                self.show_list_undo(
                    ListEdit::Membership {
                        list,
                        before,
                        after,
                    },
                    text,
                );
                self.list_result(Ok(()), "change the list", "")
            }
            Err(error) => self.list_result(Err(error), "change the list", ""),
        }
    }

    fn show_list_undo(&mut self, edit: super::worker::ListEdit, text: String) {
        self.list_undo = Some(super::worker::ListUndo {
            revision: self.revision,
            edit,
            created: std::time::Instant::now(),
        });
        self.toast = Some((self.revision, Arc::from(text), true));
    }

    fn list_result(&mut self, result: io::Result<()>, what: &str, done: &str) -> Action {
        match result {
            Ok(()) => {
                self.dirty_catalog();
                self.message = if done.is_empty() {
                    self.empty.clone()
                } else {
                    Arc::from(done)
                };
            }
            Err(error) => {
                eprintln!("LocalWave {what}: {error}");
                self.message = Arc::from(format!("Could not {what}. Refresh and try again."));
            }
        }
        Action::None
    }
}
