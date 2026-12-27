//! The actions of an artist, release or filtered artist page.
use super::*;

pub(in crate::shell) fn view(
    ui: &mut Ui,
    catalog: &Catalog,
    state: &ShellState,
    player: &PlayerView<'_>,
    intent: &mut Option<Intent>,
) {
    let Some((target, at)) = state.artist.menu else {
        return;
    };
    let filtered = state.artist.view.device;
    let page = match (target, state.route) {
        (Target::Page, Route::Artist(artist)) => Some(state.artist.page(catalog, artist)),
        (Target::Page, _) => return,
        _ => None,
    };
    let album = match target {
        Target::Album(i) => catalog.albums.get(i).map(|album| (i, album)),
        _ => None,
    };
    let group = match target {
        Target::Page => match state.route {
            Route::Artist(i) => catalog.artists.get(i),
            _ => None,
        },
        Target::Artist(i) => catalog.artists.get(i),
        _ => album.map(|(_, group)| group),
    };
    let rows = page.as_ref().map_or_else(
        || group.map_or(&[][..], |group| &group.rows),
        |page| page.rows.as_slice(),
    );
    let available = || {
        rows.iter()
            .copied()
            .filter(|&row| !filtered || model::on_device(catalog, row))
    };
    let first = available().next().map(|row| catalog.row(row));
    let at = ((at.0 - 200.0).max(0.0), at.1);
    if state.artist.menu_lists {
        let mut items = [MenuItem::new(""); songs::LIST_ROWS];
        let count = songs::list_rows(&mut items, catalog, None);
        let chosen = action_menu::show(ui, "artist-menu", at, &items[..count], &songs::LISTS_MENU);
        *intent = match chosen.chosen_id {
            Some(songs::NEW_LIST) => first.map(|row| Intent::NewAlbumList(row.id)),
            Some(id) => act(target, Act::AddToList(id)),
            None if chosen.dismissed && intent.is_none() => close(),
            None => return,
        };
        return;
    }
    let locate = album.and_then(|(_, album)| {
        album
            .folder
            .as_ref()
            .map(|folder| crate::files::Request::Browse(folder.location))
            .or_else(|| {
                let row = first.as_ref()?;
                row.source_id?;
                Some(crate::files::Request::Locate {
                    user: player.files?.account?,
                    song: row.id,
                })
            })
    });
    let filled = first.is_some();
    let kept = filled && available().all(|row| catalog.row(row).pinned);
    const ACTS: [(&str, Act); 4] = [
        ("Play", Act::Play),
        ("Shuffle", Act::Shuffle),
        ("Play next", Act::PlayNext),
        ("Add to queue", Act::Queue),
    ];
    const OFFLINE: i64 = 4;
    const DEVICE: i64 = 5;
    const LISTS: i64 = 6;
    const FOLDER: i64 = 7;
    const ARTIST: i64 = 32;
    let mut items = [MenuItem::new(""); 40];
    let mut used = 0;
    let mut add = |item| {
        items[used] = item;
        used += 1;
    };
    for (id, (label, action)) in ACTS.into_iter().enumerate() {
        if action != Act::Shuffle || available().nth(1).is_some() {
            add(MenuItem::new(label).id(id as i64).disabled(!filled));
        }
    }
    if let Some((album, _)) = album {
        add(MenuItem::new("Add to list").id(LISTS).disabled(!filled));
        add(MenuItem::new("Show in folder")
            .id(FOLDER)
            .disabled(locate.is_none()));
        if let Some(release) = catalog.discovery.releases.get(album)
            && let Some(index) = &catalog.artist_table
        {
            for &artist in release.artists.iter().take(32) {
                if !name(catalog, artist).eq_ignore_ascii_case("Various Artists") {
                    add(MenuItem::new(&index.rows[artist].go_to).id(ARTIST + artist as i64));
                }
            }
        }
    }
    add(MenuItem::new(if kept {
        "Stop keeping offline"
    } else {
        "Keep offline"
    })
    .id(OFFLINE)
    .disabled(!filled));
    if target == Target::Page {
        add(MenuItem::new(if filtered {
            "Show everything"
        } else {
            "Only on this device"
        })
        .id(DEVICE));
    }
    let style = songs::MENU.name(group.map_or("Actions", |group| &group.title));
    let chosen = action_menu::show(ui, "artist-menu", at, &items[..used], &style);
    *intent = match chosen.chosen_id {
        Some(DEVICE) => Some(Intent::Artist(ArtistAction::OnDevice(!filtered))),
        Some(OFFLINE) => act(target, Act::KeepOffline),
        Some(LISTS) => Some(Intent::Artist(ArtistAction::MenuLists)),
        Some(FOLDER) => locate.map(Intent::Files),
        Some(id) if id >= ARTIST => Some(Intent::Navigate(Route::Artist((id - ARTIST) as usize))),
        Some(id) => ACTS
            .get(id as usize)
            .and_then(|&(_, action)| act(target, action)),
        None if chosen.dismissed && intent.is_none() => close(),
        None => return,
    };
}

fn close() -> Option<Intent> {
    Some(Intent::Artist(ArtistAction::CloseMenu))
}
