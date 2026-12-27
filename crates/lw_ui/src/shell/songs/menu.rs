use super::*;
use crate::browse;

/// The collection key of the track menu the full-screen player opens on the playing song (Swift's `presentTrackMenu`).
pub(in crate::shell) const NOW_MENU: u64 = u64::MAX;
const SONG_INFO: i64 = -2;
const LYRIC_FIND: i64 = -3;
const LYRIC_SIZE: i64 = -4;
const LYRIC_TIMING: i64 = -5;
const LYRIC_FILE: i64 = -6;

pub(in crate::shell) fn popup(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    target: (usize, i64, u64),
    at: (f32, f32),
    player: &PlayerView<'_>,
    intent: &mut Option<Intent>,
) {
    let phone = ui.view_size().width < crate::shell::compact::BREAKPOINT;
    // A folder page row and the playing song (`NOW_MENU`) have no collection; the saved song only has to exist.
    // An artist's page has songs in several sections, none of them a collection.
    let artist = target.2 == artist_page::SONG_MENU;
    let playing_menu = target.2 == NOW_MENU && state.player_expanded;
    let files = state.route == Route::Files || target.2 == NOW_MENU || artist;
    let present = if files {
        catalog.row_index(target.1).is_some()
    } else {
        state.collection(catalog).is_some_and(|collection| {
            collection.key == target.2 && collection.ids.get(target.0) == Some(&target.1)
        })
    };
    let index = catalog.row_index(target.1);
    let row = index.map(|index| catalog.row(index));
    let favorite = row.is_some_and(|row| row.favorite);
    let list = state
        .collection(catalog)
        .and_then(|collection| match &*collection.context {
            lw_core::context::PlaybackContext::Playlist { id, .. } => Some(*id),
            _ => None,
        });
    let routes = catalog.byline_routes(target.1);
    if state.song_lists && !phone {
        return lists(ui, catalog, (target.1, at), state, present, list, intent);
    }
    let sourced = row.is_some_and(|row| row.source_id.is_some());
    let edit = row.and_then(|row| edit(&row));
    let credit = index.and_then(|i| catalog.song_credit_lines.get(i));
    let folder = routes.and_then(|[_, album]| catalog.collection(album)?.folder.as_ref());
    let locate = folder
        .map(|folder| crate::files::Request::Browse(folder.location))
        .or_else(|| {
            let files = player.files.filter(|_| sourced)?;
            Some(crate::files::Request::Locate {
                user: files.account?,
                song: target.1,
            })
        });
    let versions = index
        .and_then(|row| catalog.discovery.versions.get(row))
        .is_some_and(|group| group.len() > 1);
    let candidates = [
        Some(MenuItem::new("Play").id(PLAY)),
        Some(MenuItem::new("Play next").id(PLAY_NEXT)),
        Some(MenuItem::new("Add to queue").id(QUEUE)),
        Some(MenuItem::new("Add to list").id(LISTS)),
        routes.map(|_| MenuItem::new("Go to album").id(ALBUM)),
        Some(MenuItem::new(if favorite { "Unfavorite" } else { "Favorite" }).id(FAVORITE)),
        Some(
            MenuItem::new(if row.is_some_and(|row| row.pinned) {
                "Stop keeping offline"
            } else {
                "Keep offline"
            })
            .id(OFFLINE),
        ),
        locate.map(|_| MenuItem::new("Show in folder").id(FOLDER)),
        list.map(|_| MenuItem::new("Remove from list").id(REMOVE)),
        Some(MenuItem::new("")),
        versions.then_some(MenuItem::new("Versions").id(VERSIONS)),
        cfg!(not(target_os = "ios")).then_some(
            MenuItem::new(crate::commands::label(
                "Show in Finder",
                "Show in file manager",
            ))
            .id(REVEAL)
            .disabled(!sourced),
        ),
        row.filter(|row| row.state == lw_core::FileState::Failed)
            .map(|_| MenuItem::new("Retry download").id(RETRY)),
        cfg!(not(target_os = "linux")).then_some(
            MenuItem::new("Share…")
                .id(SHARE)
                .disabled(!(sourced && !player.sharing)),
        ),
        edit.map(|_| MenuItem::new("Edit info…").id(EDIT)),
        Some(MenuItem::new("Delete…").id(DELETE).danger()),
    ];
    let mut credits = [MenuItem::new(""); 32];
    let mut n = 0;
    let linked = credit
        .into_iter()
        .flat_map(|line| line.links())
        .map(|(_, i)| i);
    let lead = routes.and_then(|[artist, _]| match artist {
        Route::Artist(i) => Some(i),
        _ => None,
    });
    for i in linked.chain(lead).take(credits.len()) {
        let id = CREDIT + i as i64;
        if catalog
            .artists
            .get(i)
            .is_none_or(|a| a.title.eq_ignore_ascii_case("Various Artists"))
            || state.route == Route::Artist(i)
            || credits[..n].iter().any(|item| item.id == Some(id))
        {
            continue;
        }
        if let Some(info) = catalog.artist_table.as_ref().and_then(|a| a.rows.get(i)) {
            credits[n] = MenuItem::new(&info.go_to).id(id);
            n += 1;
        }
    }
    let credits = &credits[..n];
    let (menu, pressed) = if phone {
        let Some(row) = row else {
            *intent = Some(Intent::CloseSongMenu);
            return;
        };
        let mut items = [MenuItem::new(""); LIST_ROWS];
        let mut main = None;
        let n = if state.song_lists {
            list_rows(&mut items, catalog, list)
        } else {
            let mut n = credits.len();
            items[..n].copy_from_slice(credits);
            if let Some([_, album]) = routes {
                if matches!(album, Route::Album(_)) {
                    items[n] = MenuItem::new("Go to album").id(ALBUM);
                    n += 1;
                }
            }
            if !playing_menu || state.playback.phone != NowTab::Info {
                items[n] = MenuItem::new("Song info").id(SONG_INFO);
                n += 1;
            }
            if playing_menu && state.playback.phone == NowTab::Lyrics {
                let lyric = catalog
                    .discovery
                    .lyrics
                    .get(&target.1)
                    .map(std::sync::Arc::as_ref);
                use lw_core::discovery::Lyrics;
                if matches!(lyric, Some(Lyrics::Synced(_) | Lyrics::Plain(_))) {
                    items[n] = MenuItem::new("Find in lyrics").id(LYRIC_FIND);
                    items[n + 1] = MenuItem::new("Text size…").id(LYRIC_SIZE);
                    n += 2;
                    if matches!(lyric, Some(Lyrics::Synced(_))) {
                        items[n] = MenuItem::new("Timing…").id(LYRIC_TIMING);
                        n += 1;
                    }
                }
                items[n] = MenuItem::new("Use another file…").id(LYRIC_FILE);
                n += 1;
            }
            if n != 0 {
                n += 1;
            }
            for id in [
                PLAY,
                PLAY_NEXT,
                QUEUE,
                LISTS,
                FAVORITE,
                OFFLINE,
                FOLDER,
                REMOVE,
                i64::MIN,
                VERSIONS,
                REVEAL,
                RETRY,
                SHARE,
                EDIT,
                DELETE,
            ] {
                if id == i64::MIN {
                    main = Some(n);
                    n += 1;
                    continue;
                }
                let item = candidates
                    .iter()
                    .flatten()
                    .find(|item| item.id == Some(id))
                    .copied();
                if let Some(item) = item {
                    items[n] = item;
                    n += 1;
                }
            }
            n
        };
        if !present {
            for item in &mut items[..n] {
                item.enabled = false;
            }
        }
        sheet(
            ui,
            player,
            row,
            credit.map_or(row.artist, |line| line.text()),
            (&items[..n], main.unwrap_or(n)),
            state.song_lists,
        )
    } else {
        let mut rows = [MenuItem::new(""); 48];
        let mut count = 0;
        for (i, candidate) in candidates.into_iter().enumerate() {
            if let Some(item) = candidate {
                rows[count] = item.disabled(!(item.enabled && present));
                count += 1;
            }
            if i == 4 {
                for &item in credits {
                    rows[count] = item.disabled(!present);
                    count += 1;
                }
            }
        }
        desktop_menu(ui, state, at, &rows[..count], MENU.name("Song actions"))
    };
    let song = target.1;
    // Add to list replaces the rows in this menu.
    if let Some(id) = menu.chosen_id {
        state.popup_pressed.set(pressed);
        *intent = match id {
            NEW_LIST if state.song_lists => Some(Intent::NewList(Some(song))),
            list if state.song_lists => Some(Intent::AddToList { song, list }),
            SONG_INFO if playing_menu => Some(Intent::Lyrics(LyricsAction::Phone(NowTab::Info))),
            SONG_INFO => Some(Intent::ShowTrackInfo(song)),
            LYRIC_FIND => Some(Intent::Lyrics(LyricsAction::Find)),
            LYRIC_SIZE => Some(Intent::Lyrics(LyricsAction::Size)),
            LYRIC_TIMING => Some(Intent::Lyrics(LyricsAction::Timing)),
            LYRIC_FILE => Some(Intent::ChooseLyrics(song)),
            FOLDER => locate.map(Intent::Files),
            id if id >= CREDIT => Some(Intent::Navigate(Route::Artist((id - CREDIT) as usize))),
            PLAY if artist => state
                .artist_song_place
                .map(|from| Intent::Artist(artist_page::ArtistAction::Play(from, song))),
            PLAY if files => Some(Intent::PlayFile(song)),
            PLAY => Some(Intent::PlayRow(target.0)),
            PLAY_NEXT => Some(Intent::PlayNext(song)),
            QUEUE => Some(Intent::AppendSong(song)),
            LISTS => Some(Intent::SongMenuLists),
            VERSIONS => Some(Intent::ShowVersions(song, at)),
            ALBUM => routes.map(|routes| Intent::Navigate(routes[1])),
            REVEAL => Some(Intent::RevealSong(song)),
            FAVORITE => Some(Intent::SetFavorite {
                song,
                on: !favorite,
            }),
            OFFLINE => Some(Intent::KeepOffline(song)),
            RETRY => Some(Intent::RetryDownload(song)),
            SHARE => Some(Intent::ShareSong(song, at)),
            EDIT => edit.map(Intent::OpenMetadata),
            DELETE => Some(Intent::ConfirmDeleteSong(song)),
            _ => list.map(|list| Intent::RemoveFromList { song, list }),
        };
    }
    if menu.dismissed && intent.is_none() {
        *intent = Some(Intent::CloseSongMenu);
    }
}

// The song menu's row ids.
const PLAY: i64 = 0;
const PLAY_NEXT: i64 = 1;
const QUEUE: i64 = 2;
const LISTS: i64 = 3;
const ALBUM: i64 = 4;
const REVEAL: i64 = 6;
const FAVORITE: i64 = 7;
const OFFLINE: i64 = 8;
const RETRY: i64 = 9;
const SHARE: i64 = 10;
const EDIT: i64 = 11;
const DELETE: i64 = 12;
const REMOVE: i64 = 13;
const FOLDER: i64 = 14;
const VERSIONS: i64 = 15;
const CREDIT: i64 = 16;

fn sheet(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    row: crate::catalog::Row<'_>,
    credit: &str,
    (items, main): (&[MenuItem<'_>], usize),
    lists: bool,
) -> (pxui::Chosen, Option<Rect>) {
    let name = if lists { "Add to list" } else { "Song actions" };
    let mut result = pxui::Chosen::default();
    let cap = (ui.content_rect().h * 0.88).floor();
    // Top rule, 73-point header, then four points above and below the actions.
    let height = (82.0 + action_menu::rows_height(&items[..main])).min(cap);
    let style = pxui::Overlay::DEFAULT
        .present(pxui::Presentation::Bottom)
        .max_h_px(cap)
        .dismiss(pxui::DismissOpts::DEFAULT.fraction(64.0 / height.max(64.0)))
        .name(name);
    action_menu::sheet_plate(ui);
    let mut pressed = None;
    let modal = ui.modal("song-actions", &style, |ui| {
        let menu = ui.node(
            "menu",
            Node::column().w(Size::Grow).h_px(height).role(Role::Menu),
        );
        ui.a11y_name(&menu, name);
        ui.within(&menu, &mut |ui| {
            rule(ui, "top", false);
            action_menu::grip(ui);
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(56.0)
                    .padding(Edges::new(16.0, 0.0, 16.0, 12.0))
                    .gap(12.0)
                    .align(Align::Center),
                |ui| {
                    let art = ui.node(
                        "cover",
                        Node::stack().w_px(44.0).h_px(44.0).look(PANEL_FILL),
                    );
                    paint_artwork(ui, &art, Some(row), 44.0, player.artwork);
                    ui.column(Node::column().w(Size::Grow).h(Size::Fit), |ui| {
                        ui.label(row.title, ROW_TITLE.weight(500));
                        ui.row(Node::row().w(Size::Grow).h_px(18.2).gap(10.0), |ui| {
                            ui.label(credit, ROW_NOTE);
                            if !row.marked() {
                                match row.availability {
                                    Some(lw_core::FileAvailability::OnDevice) => {
                                        ui.label(
                                            if row.pinned {
                                                "Kept offline"
                                            } else {
                                                "On this device"
                                            },
                                            CAPTION,
                                        );
                                    }
                                    _ => {}
                                }
                            }
                        });
                    });
                },
            );
            rule(ui, "line", false);
            pressed = action_menu::rows(ui, items, lists, &mut result);
        });
    });
    result.dismissed = !modal.open;
    (result, pressed)
}

/// LocalWave's context menus: 36-point rows from 200 points wide, 6 points above the first row and below the last.
/// A menu's rows on this screen: a phone's are 44 points, a finger's reach.
pub(in crate::shell) fn fitted<'a>(ui: &Ui, menu: Menu<'a>) -> Menu<'a> {
    if ui.view_size().width < crate::shell::compact::BREAKPOINT {
        menu.row_h(44.0)
    } else {
        menu
    }
}
pub(in crate::shell) const MENU: Menu<'static> = Menu::DEFAULT.row_h(36.0).w_px(200.0).padding(6.0);
/// An "Add to list" panel: at most eight rows tall, its edges included; the rest scroll.
pub(in crate::shell) const LISTS_MENU: Menu<'static> =
    MENU.name("Add to list").max_h(8.0 * 36.0 + 12.0);
/// The row id of "New list…" in an "Add to list" panel, whose other rows are keyed by playlist id.
pub(in crate::shell) const NEW_LIST: i64 = -1;
/// The most rows an "Add to list" panel holds; lists past it are not offered.
pub(in crate::shell) const LIST_ROWS: usize = 256;

/// Where an "Add to list" panel opens to stand on a deck key: its bottom edge on the key's top.
pub(in crate::shell) fn lists_over(
    ui: &Ui,
    catalog: &Catalog,
    key: (f32, f32),
    except: Option<i64>,
) -> (f32, f32) {
    let count = list_rows(&mut [MenuItem::new(""); LIST_ROWS], catalog, except);
    let menu = fitted(ui, LISTS_MENU);
    let height = count as f32 * menu.row_h.unwrap_or(36.0) + 2.0 * menu.padding + 2.0;
    (key.0, key.1 - height.min(menu.max_h.unwrap_or(height)))
}

fn desktop_menu(
    ui: &mut Ui,
    state: &ShellState,
    at: (f32, f32),
    rows: &[MenuItem<'_>],
    style: Menu<'_>,
) -> (pxui::Chosen, Option<Rect>) {
    let origin = state
        .popup_origin
        .unwrap_or_else(|| Rect::new(at.0 - 6.0, at.1 - 6.0, 12.0, 12.0));
    let plate = pxui::PopupPlate::menu(origin);
    ui.popup_plate_step(&plate, u64::from(state.song_lists), state.song_menu_step_y);
    let style = style.max_h(style.max_h.unwrap_or(540.0).min(ui.content_rect().h * 0.9));
    let menu = ui.menu("song-menu", pxui::Point::new(at.0, at.1), rows, &style);
    (
        menu,
        menu.chosen
            .and_then(|index| rows.get(..index))
            .and_then(|before| action_menu::menu_row(ui, "song-menu", style, before)),
    )
}

/// The song menu's "Add to list" panel: "New list…", then the other lists (or a note that there are none).
fn lists(
    ui: &mut Ui,
    catalog: &Catalog,
    (song, at): (i64, (f32, f32)),
    state: &ShellState,
    present: bool,
    list: Option<i64>,
    intent: &mut Option<Intent>,
) {
    let mut rows = [MenuItem::new(""); LIST_ROWS];
    let count = list_rows(&mut rows, catalog, list);
    for row in &mut rows[..count] {
        *row = row.disabled(!(row.enabled && present));
    }
    let (menu, pressed) = desktop_menu(ui, state, at, &rows[..count], LISTS_MENU);
    if pressed.is_some() {
        state.popup_pressed.set(pressed);
    }
    match menu.chosen_id {
        Some(NEW_LIST) => *intent = Some(Intent::NewList(Some(song))),
        Some(list) => *intent = Some(Intent::AddToList { song, list }),
        None => {}
    }
    if menu.dismissed && intent.is_none() {
        *intent = Some(Intent::CloseSongMenu);
    }
}

/// Fills `rows` with an "Add to list" panel: "New list…", then every list but `except` keyed by its id, or "No other lists" (disabled)
/// when there is none. Returns the number of rows.
pub(in crate::shell) fn list_rows<'a>(
    rows: &mut [MenuItem<'a>; LIST_ROWS],
    catalog: &'a Catalog,
    except: Option<i64>,
) -> usize {
    rows[0] = MenuItem::new("New list…").id(NEW_LIST);
    let mut count = 1;
    for collection in &catalog.collections {
        let lw_core::context::PlaybackContext::Playlist { id, .. } = &*collection.context else {
            continue;
        };
        if Some(*id) != except && count < LIST_ROWS {
            rows[count] = MenuItem::new(&collection.title).id(*id);
            count += 1;
        }
    }
    if count == 1 {
        rows[1] = MenuItem::new("No other lists").disabled(true);
        count = 2;
    }
    count
}

/// Prefill from the row; `None` when a field exceeds the packet, so saving cannot truncate it.
fn edit(row: &crate::catalog::Row<'_>) -> Option<crate::MetadataEdit> {
    let number = |n: Option<i64>| {
        let mut digits = [0u8; 20];
        let mut at = digits.len();
        if let Some(mut n) = n.map(|n| n.max(0) as u64) {
            while n > 0 || at == digits.len() {
                at -= 1;
                digits[at] = b'0' + (n % 10) as u8;
                n /= 10;
            }
        }
        browse::Query::new(std::str::from_utf8(&digits[at..]).ok()?)
    };
    Some(crate::MetadataEdit {
        song: row.id,
        title: browse::Query::new(row.title)?,
        artist: browse::Query::new(row.artist)?,
        album: browse::Query::new(row.album)?,
        album_artist: browse::Query::new(row.album_artist)?,
        year: number(row.release_year)?,
        track: number(row.track_number)?,
    })
}
