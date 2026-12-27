use super::*;
use lw_bin::files::Request as FilesRequest;

pub(super) fn ready_source_picker(
    pending: &mut Option<(bool, u64)>,
    account: Option<i64>,
    revision: u64,
) -> Result<Option<lw_ui::Intent>, ()> {
    let Some((audio, requested_revision)) = *pending else {
        return Ok(None);
    };
    if account.is_some() {
        pending.take();
        return Ok(Some(if audio {
            lw_ui::Intent::ChooseAudio
        } else {
            lw_ui::Intent::ChooseFolder
        }));
    }
    if revision != requested_revision {
        // The worker has produced a post-request snapshot but could not load an account.
        pending.take();
        return Err(());
    }
    Ok(None)
}

impl App {
    pub(super) fn intent(
        &mut self,
        intent: lw_ui::Intent,
        window: &mut Window,
        now: f64,
        seek_duration: f64,
    ) -> Result<Option<Schedule>, String> {
        let schedule = self.dispatch_intent(intent, window, now, seek_duration);
        if let Some(searches) = self.shell_state.take_recent_searches_change() {
            self.player
                .save_recent_searches(searches, matches!(intent, lw_ui::Intent::ForgetSearches));
        }
        schedule
    }

    fn dispatch_intent(
        &mut self,
        intent: lw_ui::Intent,
        window: &mut Window,
        now: f64,
        seek_duration: f64,
    ) -> Result<Option<Schedule>, String> {
        // Every caller: an intent changes state, so the next frame builds instead of stepping poses.
        self.intent_pending_build = true;
        let Self {
            player,
            files,
            shell_state,
            ui,
            artwork,
            command_error,
            error_revision,
            repaint,
            folder_picker,
            audio_picker,
            lyrics_picker,
            pending_source_picker,
            graphics_slot,
            reference_canvas,
            ..
        } = self;
        let graphics = graphics_slot
            .as_mut()
            .ok_or("App graphics have already closed")?;
        let intent = if let lw_ui::Intent::ActivateCommand(key) = intent {
            let Some(intent) = shell_state.activate_command(
                player.catalog(),
                key,
                player.status().wants_playback,
                ui.tokens().is_dark(),
            ) else {
                return Ok(Some(Schedule::NextFrame));
            };
            intent
        } else {
            intent
        };
        if let lw_ui::Intent::Files(request) = intent {
            let result = files.request(request);
            #[cfg(target_os = "ios")]
            if result.is_err() {
                shell_state.cancel_compact_folder_back();
            }
            if result.is_ok() {
                let show_folders = match request {
                    lw_ui::files::Request::Browse(_) | lw_ui::files::Request::Locate { .. } => true,
                    lw_ui::files::Request::Rescan(location) => {
                        let snapshot = files.snapshot();
                        snapshot.account == Some(location.user)
                            && snapshot
                                .sources
                                .iter()
                                .any(|source| source.id == location.source && source.is_server)
                    }
                    _ => false,
                };
                if show_folders && !shell_state.files_visible() {
                    shell_state.apply(lw_ui::Intent::Navigate(lw_ui::catalog::Route::Files));
                }
                shell_state.apply(lw_ui::Intent::CloseSourceMenu);
                if matches!(request, lw_ui::files::Request::Remove(_)) {
                    shell_state.apply(lw_ui::Intent::CloseRemoveSource);
                }
                if matches!(
                    request,
                    lw_ui::files::Request::Browse(_) | lw_ui::files::Request::Locate { .. }
                ) {
                    // Another folder resets the tab and leaves Select mode.
                    shell_state.apply(intent);
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                }
            }
            (*command_error) = result
                .err()
                .map(|_| "Folder work is busy or unavailable. Try again.");
            (*error_revision) += 1;
            (*repaint) = Some(now);
            return Ok(Some(Schedule::NextFrame));
        }
        let server_result = match intent {
            lw_ui::Intent::AddServer(form) => {
                shell_state.apply(intent);
                let result = files
                    .snapshot()
                    .account
                    .zip(form.credentials())
                    .map_or_else(
                        || Err(std::io::ErrorKind::InvalidInput.into()),
                        |(user, (url, username, password))| {
                            files.request_server(FilesRequest::SaveServer {
                                user,
                                edit: form.edited_source(),
                                url: if url.contains("://") {
                                    url.into()
                                } else {
                                    format!("https://{url}")
                                },
                                username: username.into(),
                                password: password.into(),
                            })
                        },
                    );
                Some(result)
            }
            lw_ui::Intent::BackupSource(target) => {
                shell_state.apply(lw_ui::Intent::CloseSourceMenu);
                if !shell_state.files_visible() {
                    shell_state.apply(lw_ui::Intent::Navigate(lw_ui::catalog::Route::Files));
                }
                let snapshot = files.snapshot();
                match snapshot.sources.iter().find(|source| {
                    snapshot.account == Some(target.user)
                        && source.id == target.source
                        && source.root == target.root
                        && source.is_server
                }) {
                    Some(source) if !source.has_backup_folder && !snapshot.busy => None,
                    Some(_) => Some(files.request_server(FilesRequest::BackupSource(target))),
                    None => Some(Err(std::io::ErrorKind::NotFound.into())),
                }
            }
            _ => None,
        };
        if let Some(result) = server_result {
            *command_error = result
                .err()
                .map(|_| "Server work is busy or unavailable. Try again.");
            *error_revision += 1;
            *repaint = Some(now);
            return Ok(Some(Schedule::NextFrame));
        }
        if let lw_ui::Intent::RetryLyrics(song) = intent {
            shell_state.apply(lw_ui::Intent::Lyrics(lw_ui::LyricsAction::Done));
            *command_error = player
                .request_lyrics(song, true)
                .err()
                .map(|_| "Could not search for lyrics. Try again.");
            *error_revision += 1;
            *repaint = Some(now);
            return Ok(Some(Schedule::NextFrame));
        }
        if let lw_ui::Intent::ChooseLyrics(song) = intent {
            shell_state.apply(lw_ui::Intent::Lyrics(lw_ui::LyricsAction::Done));
            *command_error =
                if lyrics_picker.is_some() || audio_picker.is_some() || folder_picker.is_some() {
                    Some("A file picker is already open.")
                } else {
                    let filters = [lw_bin::host::DialogFilter {
                        name: "Lyrics files".into(),
                        pattern: "lrc;txt".into(),
                    }];
                    match window.show_dialog(&filters, None, lw_bin::host::DialogKind::OpenFile) {
                        Ok(id) => {
                            *lyrics_picker = Some((id, song));
                            None
                        }
                        Err(_) => Some("Could not open the lyrics file picker."),
                    }
                };
            *error_revision += 1;
            *repaint = Some(now);
            return Ok(Some(Schedule::NextFrame));
        }
        if let lw_ui::Intent::AudioRoute(at) = intent {
            (*command_error) = lw_apple_sys::window::route_picker(at)
                .err()
                .map(|_| "Could not show audio outputs.");
            (*error_revision) += 1;
            (*repaint) = Some(now);
            return Ok(Some(Schedule::NextFrame));
        }
        if matches!(
            intent,
            lw_ui::Intent::ChooseFolder
                | lw_ui::Intent::ChooseAudio
                | lw_ui::Intent::ReconnectSource(_)
                | lw_ui::Intent::BackupSource(_)
        ) {
            let audio = intent == lw_ui::Intent::ChooseAudio;
            let purpose = match intent {
                lw_ui::Intent::ReconnectSource(target) => {
                    Some(events::FolderPurpose::Reconnect(target))
                }
                lw_ui::Intent::BackupSource(target) => Some(events::FolderPurpose::Backup(target)),
                _ => files.snapshot().account.map(events::FolderPurpose::Add),
            };
            shell_state.apply(lw_ui::Intent::CloseSourceMenu);
            if purpose.is_none() && !matches!(intent, lw_ui::Intent::ReconnectSource(_)) {
                if files.request(lw_ui::files::Request::Roots).is_err() {
                    (*command_error) = Some("Could not load the library account. Try again.");
                } else {
                    if (*pending_source_picker).is_none() {
                        (*pending_source_picker) = Some((audio, files.snapshot().revision));
                        (*command_error) = None;
                    } else {
                        (*command_error) =
                            Some("The library account is still loading. Try again shortly.");
                    }
                }
                (*error_revision) += 1;
                (*repaint) = Some(now);
                return Ok(Some(Schedule::NextFrame));
            }
            if folder_picker.is_some() || audio_picker.is_some() || lyrics_picker.is_some() {
                (*command_error) = Some("A music picker is already open. Close it and try again.");
                (*error_revision) += 1;
                (*repaint) = Some(now);
                return Ok(Some(Schedule::NextFrame));
            }
            if (*folder_picker).is_none()
                && (*audio_picker).is_none()
                && let Some(purpose) = purpose
            {
                let filters = if audio {
                    vec![lw_bin::host::DialogFilter {
                        name: "Audio files".into(),
                        pattern: lw_core::AUDIO_EXTENSIONS.into(),
                    }]
                } else {
                    Vec::new()
                };
                let kind = if audio {
                    lw_bin::host::DialogKind::OpenFiles
                } else {
                    lw_bin::host::DialogKind::OpenFolder
                };
                match window.show_dialog(&filters, None, kind) {
                    Ok(id) => {
                        if audio {
                            if let events::FolderPurpose::Add(user) = purpose {
                                (*audio_picker) = Some((id, user));
                            }
                        } else {
                            (*folder_picker) = Some((id, purpose));
                        }
                        (*command_error) = None;
                    }
                    Err(_) => {
                        (*command_error) = Some("Could not open the music picker.");
                    }
                }
                (*error_revision) += 1;
                (*repaint) = Some(now);
            }
            return Ok(Some(Schedule::NextFrame));
        }
        if intent == lw_ui::Intent::Navigate(lw_ui::catalog::Route::Files) {
            (*command_error) = files
                .request(lw_ui::files::Request::Roots)
                .err()
                .map(|_| "Folders are unavailable. Try again.");
            (*error_revision) += 1;
        }
        // A sidebar menu or sheet can open before Files ever did; its rows need the worker's source list.
        if matches!(
            intent,
            lw_ui::Intent::SourceMenu(..)
                | lw_ui::Intent::ShowAddMusic
                | lw_ui::Intent::ShowAddServer
        ) && files.snapshot().account.is_none()
        {
            (*command_error) = files
                .request(lw_ui::files::Request::Roots)
                .err()
                .map(|_| "Folders are unavailable. Try again.");
            (*error_revision) += 1;
        }
        if matches!(
            intent,
            lw_ui::Intent::Navigate(_)
                | lw_ui::Intent::Back
                | lw_ui::Intent::TogglePanel
                | lw_ui::Intent::TogglePlayer
                | lw_ui::Intent::CloseQueue
        ) {
            graphics.images().cancel_requests();
            artwork.cancel().map_err(|error| error.to_string())?;
        }
        let mut browse = None;
        if matches!(
            intent,
            lw_ui::Intent::PrivacyPolicy | lw_ui::Intent::Support
        ) {
            if reference_canvas.is_some() {
                return Ok(Some(Schedule::NextFrame));
            }
            let link = if matches!(intent, lw_ui::Intent::PrivacyPolicy) {
                lw_apple_sys::window::Link::PrivacyPolicy
            } else {
                lw_apple_sys::window::Link::Support
            };
            (*command_error) = lw_apple_sys::window::open_link(link)
                .err()
                .map(|_| "Could not open this link.");
            (*error_revision) += 1;
            (*repaint) = Some(now);
            return Ok(Some(Schedule::NextFrame));
        }
        let command = if shell_state.apply(intent) {
            if matches!(
                intent,
                lw_ui::Intent::Navigate(_)
                    | lw_ui::Intent::Back
                    | lw_ui::Intent::FocusFind
                    | lw_ui::Intent::Search(_)
                    | lw_ui::Intent::SearchResults(_)
                    | lw_ui::Intent::OpenFindGroup(..)
                    | lw_ui::Intent::SearchNavigate(_)
                    | lw_ui::Intent::ShowCommands
                    | lw_ui::Intent::CloseCommands
                    | lw_ui::Intent::CommandQuery(_)
                    | lw_ui::Intent::EditFind { .. }
                    | lw_ui::Intent::DropFindFilter { .. }
                    | lw_ui::Intent::SortBy(_)
            ) {
                browse = shell_state.request(player.catalog());
                None
            } else if matches!(intent, lw_ui::Intent::ShowSettings) {
                Some(Command::ReadStorage)
            } else {
                None
            }
        } else {
            Some(match intent {
                lw_ui::Intent::Play => Command::Play,
                lw_ui::Intent::Pause => Command::Pause,
                lw_ui::Intent::Stop => Command::Stop,
                lw_ui::Intent::Next => Command::Next,
                lw_ui::Intent::Previous => Command::Previous,
                lw_ui::Intent::PlayRow(index) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    let Some(collection) = shell_state
                        .collection(player.catalog())
                        .filter(|collection| index < collection.ids.len())
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    Command::Configure {
                        songs: collection.ids.clone(),
                        start: index,
                        autoplay: true,
                        context: Some(collection.context.clone()),
                    }
                }
                lw_ui::Intent::PlaySelection => {
                    let Some(collection) = shell_state.collection(player.catalog()) else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let songs: std::sync::Arc<[i64]> =
                        shell_state.selected_song_ids(player.catalog()).collect();
                    if songs.is_empty() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    let command = Command::Configure {
                        songs,
                        start: 0,
                        autoplay: true,
                        context: Some(collection.context.clone()),
                    };
                    // Swift leaves selection mode after playing.
                    shell_state.apply(lw_ui::Intent::Select(lw_ui::Selection::Clear));
                    command
                }
                lw_ui::Intent::ContinueListening { song, seconds } => {
                    let catalog = player.catalog();
                    let Some(row) = catalog.row_index(song) else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let Some(collection) = catalog
                        .discovery
                        .track_to_release
                        .get(row)
                        .and_then(|index| catalog.albums.get(*index))
                        .or(catalog.all.as_ref())
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let Some(start) = collection.ids.iter().position(|id| *id == song) else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    shell_state.apply(lw_ui::Intent::CloseCommands);
                    shell_state.apply(lw_ui::Intent::CloseVersions);
                    Command::ConfigureAt {
                        songs: collection.ids.clone(),
                        start,
                        context: collection.context.clone(),
                        seconds,
                    }
                }
                lw_ui::Intent::PlayFound { hit, group, mode } => {
                    use lw_ui::browse::SearchPlayMode;
                    let Some(play) =
                        shell_state.search_playback(player.catalog(), hit, group, mode)
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    if mode == SearchPlayMode::Next {
                        Command::InsertNext(play.songs)
                    } else {
                        shell_state.apply(lw_ui::Intent::CloseCommands);
                        if mode == SearchPlayMode::Shuffle {
                            Command::ShuffleAll {
                                songs: play.songs,
                                seed: now.to_bits(),
                                context: Some(play.context),
                            }
                        } else if let Some(seconds) = play.seconds {
                            Command::ConfigureAt {
                                songs: play.songs,
                                start: play.start,
                                context: play.context,
                                seconds,
                            }
                        } else {
                            Command::Configure {
                                songs: play.songs,
                                start: play.start,
                                autoplay: true,
                                context: Some(play.context),
                            }
                        }
                    }
                }
                lw_ui::Intent::PlayCommand(key) => {
                    let Some(results) = shell_state.command_results(player.catalog()) else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let Some(lw_ui::commands::Action::Play(index)) = results
                        .items
                        .iter()
                        .find(|item| item.key == key)
                        .map(|item| item.action)
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    if index >= results.songs.len() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    let command = Command::Configure {
                        songs: results.songs.clone(),
                        start: index,
                        autoplay: true,
                        context: Some(results.context.clone()),
                    };
                    shell_state.remember_search(results.query);
                    shell_state.apply(lw_ui::Intent::CloseCommands);
                    command
                }
                lw_ui::Intent::TogglePins => {
                    let Some(group) = shell_state.collection(player.catalog()) else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let ids = if shell_state.route == lw_ui::catalog::Route::Find {
                        let Some(summary) = shell_state
                            .find_view(player.catalog())
                            .and_then(|view| view.find.as_ref())
                        else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        &summary.eligible
                    } else {
                        &group.ids
                    };
                    if ids.is_empty() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    Command::TogglePins(ids.clone())
                }
                lw_ui::Intent::SetFavorite { song, on } => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::SetFavorite { song, on }
                }
                lw_ui::Intent::PlayNext(id) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::InsertNext(targets(shell_state, player.catalog(), id))
                }
                lw_ui::Intent::AddToList { song, list } => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::AddToList(list, targets(shell_state, player.catalog(), song))
                }
                lw_ui::Intent::RemoveFromList { song, list } => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::RemoveFromList(list, targets(shell_state, player.catalog(), song))
                }
                lw_ui::Intent::KeepOffline(id) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::TogglePins(targets(shell_state, player.catalog(), id))
                }
                lw_ui::Intent::RetryDownload(id) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::RetryDownload(id)
                }
                lw_ui::Intent::SaveMetadata(edit) => Command::EditMetadata(Box::new(edit)),
                lw_ui::Intent::DeleteSong(id) => Command::DeleteSong(id),
                lw_ui::Intent::RevealSong(id) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::Reveal(id)
                }
                lw_ui::Intent::ShareSong(id, at) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::Share(targets(shell_state, player.catalog(), id), at)
                }
                lw_ui::Intent::AppendSong(id) => {
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::Append(targets(shell_state, player.catalog(), id))
                }
                lw_ui::Intent::ShuffleAll => {
                    let Some(collection) = player
                        .catalog()
                        .all
                        .as_ref()
                        .filter(|collection| !collection.ids.is_empty())
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    shell_state.apply(lw_ui::Intent::CloseCommands);
                    Command::ShuffleAll {
                        songs: collection.ids.clone(),
                        seed: now.to_bits(),
                        context: None,
                    }
                }
                lw_ui::Intent::PlayFolder
                | lw_ui::Intent::ShuffleFolder
                | lw_ui::Intent::KeepFolder => {
                    shell_state.apply(lw_ui::Intent::CloseFolderMenu);
                    // The FilesWorker prepared the page's songs and context in natural path order.
                    let Some(directory) = files
                        .snapshot()
                        .directory
                        .as_ref()
                        .filter(|directory| !directory.songs.is_empty())
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    match intent {
                        lw_ui::Intent::PlayFolder => Command::Configure {
                            songs: directory.songs.clone(),
                            start: 0,
                            autoplay: true,
                            context: Some(directory.context.clone()),
                        },
                        lw_ui::Intent::ShuffleFolder => Command::ShuffleAll {
                            songs: directory.songs.clone(),
                            seed: now.to_bits(),
                            context: Some(directory.context.clone()),
                        },
                        _ => Command::TogglePins(directory.songs.clone()),
                    }
                }
                lw_ui::Intent::Page(action) | lw_ui::Intent::ListAction(_, action) => {
                    // Whole-page actions of the compact "…" menu apply to the displayed collection; on a
                    // folder page the deck's actions apply to the marked saved songs.
                    let (folder, collection) = if let lw_ui::Intent::ListAction(list, _) = intent {
                        (false, player.catalog().playlist(list))
                    } else {
                        (
                            shell_state.route == lw_ui::catalog::Route::Files,
                            shell_state.collection(player.catalog()),
                        )
                    };
                    let songs = if folder {
                        let Some(directory) = files.snapshot().directory.as_ref() else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        std::sync::Arc::<[i64]>::from(shell_state.selected_folder_songs(directory))
                    } else {
                        let Some(collection) = collection else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        collection.ids.clone()
                    };
                    if action == lw_ui::PageAction::Duplicate {
                        // One transaction creates "<name> copy" holding the same songs in order.
                        let name = collection.and_then(duplicate_name);
                        let Some(name) = name else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        Command::CreateList(name, songs)
                    } else if songs.is_empty() {
                        return Ok(Some(Schedule::NextFrame));
                    } else {
                        match action {
                            lw_ui::PageAction::Play => Command::Configure {
                                songs,
                                start: 0,
                                autoplay: true,
                                context: collection.map(|collection| collection.context.clone()),
                            },
                            lw_ui::PageAction::Shuffle => Command::ShuffleAll {
                                songs,
                                seed: now.to_bits(),
                                context: collection.map(|collection| collection.context.clone()),
                            },
                            lw_ui::PageAction::PlayNext => Command::InsertNext(songs),
                            lw_ui::PageAction::AddToQueue => Command::Append(songs),
                            lw_ui::PageAction::KeepOffline => Command::TogglePins(songs),
                            lw_ui::PageAction::AddToList(list) => Command::AddToList(list, songs),
                            lw_ui::PageAction::ShowInFolder => {
                                let located = files.snapshot().account.map(|user| {
                                    files.request(lw_ui::files::Request::Locate {
                                        user,
                                        song: songs[0],
                                    })
                                });
                                (*command_error) = match located {
                                    Some(Ok(())) => {
                                        shell_state.apply(lw_ui::Intent::Navigate(
                                            lw_ui::catalog::Route::Files,
                                        ));
                                        None
                                    }
                                    _ => Some("Folder work is busy or unavailable. Try again."),
                                };
                                (*error_revision) += 1;
                                (*repaint) = Some(now);
                                return Ok(Some(Schedule::NextFrame));
                            }
                            lw_ui::PageAction::Duplicate => unreachable!("handled above"),
                        }
                    }
                }
                lw_ui::Intent::CreateAlbumList(song, name) => {
                    let catalog = player.catalog();
                    let Some([_, lw_ui::catalog::Route::Album(album)]) =
                        catalog.byline_routes(song)
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let Some((songs, _)) =
                        shell_state.artist_songs(catalog, lw_ui::Target::Album(album))
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    Command::CreateList(name, songs)
                }
                lw_ui::Intent::CreatePageList(name) => {
                    // The page's songs (or the folder's marked songs) seed the new list.
                    let songs = if shell_state.route == lw_ui::catalog::Route::Files {
                        let Some(directory) = files.snapshot().directory.as_ref() else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        std::sync::Arc::<[i64]>::from(shell_state.selected_folder_songs(directory))
                    } else {
                        let Some(collection) = shell_state.collection(player.catalog()) else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        collection.ids.clone()
                    };
                    Command::CreateList(name, songs)
                }
                lw_ui::Intent::PlayEntryFolder(entry)
                | lw_ui::Intent::ShuffleEntryFolder(entry) => {
                    // The FilesWorker prepared each folder row's songs in natural path order.
                    let Some((directory, folder)) =
                        files.snapshot().directory.as_ref().and_then(|directory| {
                            let folder = directory
                                .entries
                                .iter()
                                .find(|e| e.id == entry && e.directory)?;
                            Some((directory, folder))
                        })
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    if folder.songs.is_empty() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    shell_state.apply(lw_ui::Intent::CloseFolderMenu);
                    let context = Some(std::sync::Arc::new(
                        lw_core::context::PlaybackContext::Folder {
                            source_id: directory.location.source,
                            // Indexed server directories use negative IDs local to Folders.
                            path_id: (folder.id > 0).then_some(folder.id),
                            name: folder.name.clone(),
                        },
                    ));
                    if matches!(intent, lw_ui::Intent::PlayEntryFolder(_)) {
                        Command::Configure {
                            songs: folder.songs.clone(),
                            start: 0,
                            autoplay: true,
                            context,
                        }
                    } else {
                        Command::ShuffleAll {
                            songs: folder.songs.clone(),
                            seed: now.to_bits(),
                            context,
                        }
                    }
                }
                lw_ui::Intent::FolderAction(entry, _)
                | lw_ui::Intent::CreateFolderList(entry, _) => {
                    let Some(directory) = files.snapshot().directory.as_ref() else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    let songs = if let Some(entry) = entry {
                        let Some(folder) = directory
                            .entries
                            .iter()
                            .find(|folder| folder.id == entry && folder.directory)
                        else {
                            return Ok(Some(Schedule::NextFrame));
                        };
                        &folder.songs
                    } else {
                        &directory.songs
                    };
                    if songs.is_empty() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    shell_state.apply(lw_ui::Intent::CloseFolderMenu);
                    match intent {
                        lw_ui::Intent::FolderAction(_, lw_ui::PageAction::AddToQueue) => {
                            Command::Append(songs.clone())
                        }
                        lw_ui::Intent::FolderAction(_, lw_ui::PageAction::KeepOffline) => {
                            Command::TogglePins(songs.clone())
                        }
                        lw_ui::Intent::FolderAction(_, lw_ui::PageAction::AddToList(list)) => {
                            Command::AddToList(list, songs.clone())
                        }
                        lw_ui::Intent::CreateFolderList(_, name) => {
                            Command::CreateList(name, songs.clone())
                        }
                        _ => return Ok(Some(Schedule::NextFrame)),
                    }
                }
                lw_ui::Intent::PlayFile(song) => {
                    // The FilesWorker prepared the folder's saved songs in natural path order.
                    let Some((directory, start)) =
                        files.snapshot().directory.as_ref().and_then(|directory| {
                            let start = directory.songs.iter().position(|&id| id == song)?;
                            Some((directory, start))
                        })
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    Command::Configure {
                        songs: directory.songs.clone(),
                        start,
                        autoplay: true,
                        context: Some(directory.context.clone()),
                    }
                }
                lw_ui::Intent::ShuffleDiscovery => {
                    let songs = &player.catalog().discovery.find_home.shuffle_ids;
                    if songs.is_empty() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    shell_state.apply(lw_ui::Intent::CloseCommands);
                    Command::ShuffleAll {
                        songs: songs.clone(),
                        seed: now.to_bits(),
                        context: Some(std::sync::Arc::new(
                            lw_core::context::PlaybackContext::Selection("Not played yet".into()),
                        )),
                    }
                }
                // The page's own actions were applied above; these play what it shows.
                lw_ui::Intent::Artist(lw_ui::ArtistAction::Play(from, song)) => {
                    let playable = shell_state.artist_play(player.catalog(), from, song);
                    shell_state.apply(lw_ui::Intent::CloseSongMenu);
                    let Some((songs, start, context)) = playable else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    Command::Configure {
                        songs,
                        start,
                        autoplay: true,
                        context: Some(context),
                    }
                }
                lw_ui::Intent::Artist(lw_ui::ArtistAction::Do(target, act)) => {
                    let Some((songs, context)) = shell_state.artist_songs(player.catalog(), target)
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    match act {
                        lw_ui::Act::Play => Command::Configure {
                            songs,
                            start: 0,
                            autoplay: true,
                            context: Some(context),
                        },
                        lw_ui::Act::Shuffle => Command::ShuffleAll {
                            songs,
                            seed: now.to_bits(),
                            context: Some(context),
                        },
                        lw_ui::Act::PlayNext => Command::InsertNext(songs),
                        lw_ui::Act::Queue => Command::Append(songs),
                        lw_ui::Act::KeepOffline => Command::TogglePins(songs),
                        lw_ui::Act::AddToList(list) => Command::AddToList(list, songs),
                    }
                }
                lw_ui::Intent::ShuffleCollection => {
                    let Some(collection) = shell_state
                        .collection(player.catalog())
                        .filter(|collection| !collection.ids.is_empty())
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    Command::ShuffleAll {
                        songs: collection.ids.clone(),
                        seed: now.to_bits(),
                        context: Some(collection.context.clone()),
                    }
                }
                lw_ui::Intent::Shuffle => Command::Shuffle {
                    enabled: !player.status().shuffled,
                    seed: now.to_bits(),
                },
                lw_ui::Intent::Repeat => Command::Repeat(match player.status().repeat {
                    lw_core::queue::RepeatMode::None => lw_core::queue::RepeatMode::All,
                    lw_core::queue::RepeatMode::All => lw_core::queue::RepeatMode::One,
                    lw_core::queue::RepeatMode::One => lw_core::queue::RepeatMode::None,
                }),
                lw_ui::Intent::Volume(value) => Command::Volume(value),
                lw_ui::Intent::RefreshLibrary => Command::RefreshCatalog,
                lw_ui::Intent::Setting(change) => Command::Setting(change),
                lw_ui::Intent::UndoListEdit(revision) => Command::UndoListEdit(revision),
                lw_ui::Intent::PlayQueue(occurrence) => Command::Select {
                    occurrence,
                    autoplay: true,
                },
                lw_ui::Intent::RemoveQueue(occurrence) => Command::Remove(occurrence),
                lw_ui::Intent::MoveQueue { occurrence, before } => {
                    Command::MoveUpcoming { occurrence, before }
                }
                lw_ui::Intent::ClearQueue => Command::ClearUpcoming,
                lw_ui::Intent::UndoQueue => Command::UndoClear,
                lw_ui::Intent::SaveQueue(name) => Command::SaveQueue(name),
                lw_ui::Intent::CreateList { name, song } => Command::CreateList(
                    name,
                    song.map_or_else(
                        || std::sync::Arc::from([]),
                        |song| targets(shell_state, player.catalog(), song),
                    ),
                ),
                lw_ui::Intent::RenameList { list, name } => Command::RenameList(list, name),
                lw_ui::Intent::DeleteList(list) => Command::DeleteList(list),
                lw_ui::Intent::MoveListRow { from, to } => {
                    let Some((list, ids)) =
                        shell_state
                            .collection(player.catalog())
                            .and_then(|collection| match &*collection.context {
                                lw_core::context::PlaybackContext::Playlist { id, .. } => {
                                    Some((*id, &collection.ids))
                                }
                                _ => None,
                            })
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    if from >= ids.len() || to >= ids.len() {
                        return Ok(Some(Schedule::NextFrame));
                    }
                    let mut order = ids.to_vec();
                    let moved = order.remove(from);
                    order.insert(to, moved);
                    Command::ReorderList(list, order.into())
                }
                lw_ui::Intent::SeekFraction(fraction) => Command::Seek(fraction * seek_duration),
                lw_ui::Intent::PlayLyric { song, seconds } => {
                    let Some(entry) = player
                        .status()
                        .current
                        .filter(|entry| entry.song_id == song)
                    else {
                        return Ok(Some(Schedule::NextFrame));
                    };
                    Command::PlayLyric {
                        occurrence: entry.id,
                        seconds,
                    }
                }
                lw_ui::Intent::Lyrics(_) => unreachable!("handled by ShellState"),
                lw_ui::Intent::Navigate(_)
                | lw_ui::Intent::Back
                | lw_ui::Intent::SongMenu(..)
                | lw_ui::Intent::ArtistSongMenu(..)
                | lw_ui::Intent::CloseSongMenu
                | lw_ui::Intent::ShowTrackInfo(_)
                | lw_ui::Intent::ShowVersions(..)
                | lw_ui::Intent::ExpandSearchVersions(_)
                | lw_ui::Intent::CloseVersions
                | lw_ui::Intent::SongMenuLists
                | lw_ui::Intent::Selected(_)
                | lw_ui::Intent::Select(_)
                | lw_ui::Intent::Search(_)
                | lw_ui::Intent::SearchResults(_)
                | lw_ui::Intent::SearchTooLong
                | lw_ui::Intent::ShowCommands
                | lw_ui::Intent::CloseCommands
                | lw_ui::Intent::CommandQuery(_)
                | lw_ui::Intent::EditFind { .. }
                | lw_ui::Intent::DropFindFilter { .. }
                | lw_ui::Intent::CommandTooLong
                | lw_ui::Intent::ShowShortcuts
                | lw_ui::Intent::CloseShortcuts
                | lw_ui::Intent::SortBy(_)
                | lw_ui::Intent::SortAlbums(_)
                | lw_ui::Intent::ArtistEveryone(_)
                | lw_ui::Intent::ArtistSort(..)
                | lw_ui::Intent::ArtistSortSheet(_)
                | lw_ui::Intent::ArtistQuery(_)
                | lw_ui::Intent::ArtistFilter(_)
                | lw_ui::Intent::Artist(_)
                | lw_ui::Intent::TogglePanel
                | lw_ui::Intent::TogglePlayer
                | lw_ui::Intent::ShowQueue
                | lw_ui::Intent::FocusFind
                | lw_ui::Intent::ForgetSearches
                | lw_ui::Intent::RememberSearch(_)
                | lw_ui::Intent::FindGroup(_)
                | lw_ui::Intent::OpenFindGroup(..)
                | lw_ui::Intent::SearchNavigate(_)
                | lw_ui::Intent::FindShowAll
                | lw_ui::Intent::CloseQueue
                | lw_ui::Intent::QueueMenu(_)
                | lw_ui::Intent::NamePlaylist
                | lw_ui::Intent::NewList(_)
                | lw_ui::Intent::RenameListDialog(..)
                | lw_ui::Intent::ListMenu(..)
                | lw_ui::Intent::CloseListMenu
                | lw_ui::Intent::ConfirmDeleteList(_)
                | lw_ui::Intent::CloseDeleteList
                | lw_ui::Intent::EditPlaylistName(_)
                | lw_ui::Intent::PlaylistNameTooLong
                | lw_ui::Intent::CancelPlaylistName => {
                    unreachable!("handled by ShellState")
                }
                lw_ui::Intent::ShowSettings
                | lw_ui::Intent::CloseSettings
                | lw_ui::Intent::ShowFirstStart
                | lw_ui::Intent::ShowPrivacy
                | lw_ui::Intent::ClosePrivacy
                | lw_ui::Intent::SettingsMenu(_, _)
                | lw_ui::Intent::CloseSettingsMenu => {
                    unreachable!("handled by ShellState")
                }
                lw_ui::Intent::PrivacyPolicy | lw_ui::Intent::Support => {
                    unreachable!("handled above")
                }
                lw_ui::Intent::ActivateCommand(_) => unreachable!("resolved above"),
                lw_ui::Intent::Files(_)
                | lw_ui::Intent::ChooseFolder
                | lw_ui::Intent::ChooseAudio
                | lw_ui::Intent::AddServer(_)
                | lw_ui::Intent::BackupSource(_)
                | lw_ui::Intent::RetryLyrics(_)
                | lw_ui::Intent::ChooseLyrics(_)
                | lw_ui::Intent::AudioRoute(_)
                | lw_ui::Intent::ReconnectSource(_) => {
                    unreachable!("handled above")
                }
                lw_ui::Intent::SourceMenu(_, _)
                | lw_ui::Intent::CloseSourceMenu
                | lw_ui::Intent::ConfirmRemoveSource(_)
                | lw_ui::Intent::CloseRemoveSource
                | lw_ui::Intent::OpenMetadata(_)
                | lw_ui::Intent::MetadataField(..)
                | lw_ui::Intent::MetadataTooLong
                | lw_ui::Intent::CloseMetadata
                | lw_ui::Intent::ConfirmDeleteSong(_)
                | lw_ui::Intent::CloseDeleteSong
                | lw_ui::Intent::SelectMode(_)
                | lw_ui::Intent::SelectionLists(..)
                | lw_ui::Intent::PageMenu(_)
                | lw_ui::Intent::PageLists
                | lw_ui::Intent::PageListChoices(_)
                | lw_ui::Intent::NewAlbumList(_)
                | lw_ui::Intent::NewPageList
                | lw_ui::Intent::FolderMenu(..)
                | lw_ui::Intent::FolderLists
                | lw_ui::Intent::NewFolderList(_)
                | lw_ui::Intent::CloseFolderMenu
                | lw_ui::Intent::ClosePageMenu
                | lw_ui::Intent::SidebarOverlay(_)
                | lw_ui::Intent::FilesFilter(_)
                | lw_ui::Intent::ShowAddMusic
                | lw_ui::Intent::ShowAddServer
                | lw_ui::Intent::EditServer(_)
                | lw_ui::Intent::EditServerForm(_) => {
                    unreachable!("handled by ShellState")
                }
            })
        };
        let result = if let Some(request) = browse {
            player.browse(request)
        } else {
            command.map_or(Ok(0), |command| player.command(command))
        };
        let next_error = match result {
            Ok(command) => {
                if matches!(
                    intent,
                    lw_ui::Intent::Setting(lw_core::preferences::Change::ToggleSidebar)
                ) {
                    shell_state.preview_sidebar(
                        command,
                        now,
                        player.status().settings.sidebar_hidden,
                    );
                }
                if matches!(intent, lw_ui::Intent::Next | lw_ui::Intent::Previous) {
                    let status = player.status();
                    shell_state.preview_skip(
                        player.catalog(),
                        status.current,
                        status.repeat,
                        intent == lw_ui::Intent::Previous,
                        (command, now),
                    );
                }
                // Swift leaves phone selection mode once a bar action ran (the targets are already taken).
                if matches!(
                    intent,
                    lw_ui::Intent::PlayNext(_)
                        | lw_ui::Intent::AppendSong(_)
                        | lw_ui::Intent::AddToList { .. }
                        | lw_ui::Intent::KeepOffline(_)
                        | lw_ui::Intent::CreatePageList(_)
                ) || (matches!(intent, lw_ui::Intent::Page(_)) && shell_state.selecting())
                {
                    shell_state.finish_selecting();
                }
                match intent {
                    lw_ui::Intent::SaveQueue(_)
                    | lw_ui::Intent::CreateList { .. }
                    | lw_ui::Intent::CreatePageList(_)
                    | lw_ui::Intent::CreateAlbumList(..)
                    | lw_ui::Intent::CreateFolderList(_, _)
                    | lw_ui::Intent::RenameList { .. } => {
                        shell_state.apply(lw_ui::Intent::CancelPlaylistName);
                    }
                    lw_ui::Intent::SaveMetadata(_) => {
                        shell_state.apply(lw_ui::Intent::CloseMetadata);
                    }
                    lw_ui::Intent::DeleteSong(_) => {
                        shell_state.apply(lw_ui::Intent::CloseDeleteSong);
                    }
                    lw_ui::Intent::DeleteList(_) => {
                        shell_state.apply(lw_ui::Intent::CloseDeleteList);
                        // Routes address lists by position, which the deletion shifts.
                        if matches!(shell_state.route, lw_ui::catalog::Route::Collection(_)) {
                            shell_state.apply(lw_ui::Intent::Navigate(if lw_ui::compact(ui) {
                                lw_ui::catalog::Route::Lists
                            } else {
                                lw_ui::catalog::Route::Songs
                            }));
                        }
                    }
                    _ => {}
                }
                None
            }
            Err(error) => Some(match error.kind() {
                std::io::ErrorKind::WouldBlock => "Playback is busy. Try again.",
                std::io::ErrorKind::InvalidInput => "This action is unavailable.",
                std::io::ErrorKind::BrokenPipe => "Playback is unavailable.",
                _ => return Err(error.to_string()),
            }),
        };
        if *command_error != next_error {
            *command_error = next_error;
            *error_revision += 1;
        }
        (*repaint) = Some(now);
        Ok(None)
    }
}

/// A menu action on a song that is part of a multi-row selection applies to the whole selection.
fn targets(
    state: &lw_ui::ShellState,
    catalog: &lw_ui::catalog::Catalog,
    song: i64,
) -> std::sync::Arc<[i64]> {
    let selected = || state.selected_song_ids(catalog);
    if selected().nth(1).is_some() && selected().any(|id| id == song) {
        selected().collect()
    } else {
        std::sync::Arc::from([song])
    }
}

#[cfg(test)]
mod tests {
    use lw_ui::{Intent, Selection, ShellState, catalog::Catalog};

    #[test]
    fn source_picker_click_waits_for_worker_account_then_dispatches_once() {
        let mut pending = Some((false, 0));
        assert_eq!(super::ready_source_picker(&mut pending, None, 0), Ok(None));
        assert_eq!(pending, Some((false, 0)));
        assert_eq!(
            super::ready_source_picker(&mut pending, Some(17), 1),
            Ok(Some(Intent::ChooseFolder))
        );
        assert_eq!(pending, None);
        assert_eq!(
            super::ready_source_picker(&mut pending, Some(17), 1),
            Ok(None)
        );
        let mut failed = Some((true, 3));
        assert_eq!(super::ready_source_picker(&mut failed, None, 4), Err(()));
        assert_eq!(failed, None);
    }

    #[test]
    fn menu_targets_follow_a_multi_row_selection_that_contains_the_song() {
        let mut catalog = Catalog::new(
            (1..=4)
                .map(|id| lw_core::Song {
                    id: Some(id),
                    title: format!("Song {id}"),
                    ..Default::default()
                })
                .collect(),
        );
        catalog
            .prepare_tables(&lw_ui::catalog::TableStyles::resolve(
                &pxui::Ui::new(
                    &pxui::UiDesc::new(pxui::Platform::Apple)
                        .font_size(15.0)
                        .fonts(&[pxui::FontData(lw_ui::FONT), pxui::FontData(lw_ui::MONO)]),
                )
                .expect("pxui Ui"),
            ))
            .unwrap();
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(lw_ui::catalog::Route::Songs));
        assert_eq!(&*super::targets(&state, &catalog, 2), &[2]);
        state.apply(Intent::Select(Selection::Toggle(0)));
        assert_eq!(
            &*super::targets(&state, &catalog, 2),
            &[2],
            "one row is not a group"
        );
        state.apply(Intent::Select(Selection::Toggle(2)));
        let group = super::targets(
            &state,
            &catalog,
            state.selected_song_ids(&catalog).next().unwrap(),
        );
        assert_eq!(group.len(), 2);
        assert_eq!(
            &*super::targets(&state, &catalog, 99),
            &[99],
            "outside the selection"
        );
    }
}

/// Make room for " copy" in the name limit, using the full stored name as the base.
fn duplicate_name(collection: &lw_ui::catalog::Collection) -> Option<lw_ui::browse::Query> {
    match &*collection.context {
        lw_core::context::PlaybackContext::Playlist { name, .. } => {
            const SUFFIX: &str = " copy";
            let end = name.floor_char_boundary(lw_ui::browse::MAX_QUERY_BYTES - SUFFIX.len());
            lw_ui::browse::Query::new(&format!("{}{SUFFIX}", &name[..end]))
        }
        _ => None,
    }
}

#[cfg(test)]
mod duplicate_name_tests {
    use super::*;
    use lw_core::context::PlaybackContext;

    fn list(name: &str) -> lw_ui::catalog::Collection {
        let mut catalog = lw_ui::catalog::Catalog::new(Vec::new());
        catalog.add_collection(
            name,
            Vec::new(),
            PlaybackContext::Playlist {
                id: 7,
                name: name.into(),
            },
        );
        catalog.collections.last().unwrap().clone()
    }

    #[test]
    fn copy_name_reserves_space_for_the_suffix_and_keeps_complete_characters() {
        assert_eq!(duplicate_name(&list("Mix")).unwrap().as_str(), "Mix copy");
        // Longer than the display limit but within the name bound: stored in full.
        let long = "é".repeat(500);
        assert!(
            long.len() < lw_ui::DISPLAY_LIMIT + 1
                && long.len() + 5 <= lw_ui::browse::MAX_QUERY_BYTES
        );
        let big = "x".repeat(1010);
        let copy = duplicate_name(&list(&big)).unwrap();
        assert_eq!(copy.as_str(), format!("{big} copy"));
        assert_eq!(
            duplicate_name(&list(&long)).unwrap().as_str(),
            format!("{long} copy")
        );
        let base = "x".repeat(1019);
        assert_eq!(
            duplicate_name(&list(&format!("{base}x"))).unwrap().as_str(),
            format!("{base} copy")
        );
        let prefix = "y".repeat(1018);
        assert_eq!(
            duplicate_name(&list(&format!("{prefix}é")))
                .unwrap()
                .as_str(),
            format!("{prefix} copy")
        );
        let mut catalog = lw_ui::catalog::Catalog::new(Vec::new());
        catalog.add_collection(
            "Auto",
            Vec::new(),
            PlaybackContext::Automatic("Auto".into()),
        );
        assert!(duplicate_name(catalog.collections.last().unwrap()).is_none());
    }
}
