"""The two identities to observe for each measured part of a named replay."""


def mover(name, selector=None, *, app=(), pose=None, landing=None, track=None, text=None, text_from=None, prefix=None, entity=None, within=(), outside=(), visible=False):
    return dict(name=name, selector=selector, app=app, pose=pose, landing=landing, track=track, text=text,
                entity=entity or name, within=within, outside=outside, prefix=prefix, text_from=text_from, visible=visible)


def album_movers(album, tracks, phone, returning=False):
    album_id, title, artist = album["id"], album["t"], album["ar"]
    grid = f'.page [data-album="{album_id}"].tile'
    head = '.page :is(.alb,.palb)'
    art = mover("cover", f'{grid} .cv' if returning else f'{head} .cv',
                pose="cover", landing="landed-cover" if returning else None, track=("page", "cover"), entity=title,
                app=((39, "Album artwork"),), within=(title,) if returning else ())
    name = mover("title", f'{grid} .hit' if returning else f'{head} h1', text=title,
                 pose="title", landing="landed-title" if returning else None, track=("page", "name"), entity=title,
                 app=((5, title),) if returning else ((6, title), (5, title)), within=(title,) if returning else ())
    if returning:
        return [art, name]
    year = f'{album["y"]} · ' if album["y"] else ''
    count = len(tracks)
    minutes = int(sum(t["dur"] for t in tracks) / 60 + 0.5)
    facts = f'{year}{count} {"song" if count == 1 else "songs"} · {minutes} min'
    rows = [art, name,
            mover("byline", f'{head} .by a', text=artist, app=((8, artist),), entity=artist, visible=True),
            mover("facts", f'{head} .sum', app=((5, facts),), entity=facts, visible=True,
                  **({"text": facts} if phone else {"prefix": facts})),
            mover("key row", '.page .palb ~ .keys' if phone else '.page .alb .keys', pose="album-keys"),
            ]
    for i, track in enumerate(tracks[:3], 1):
        rows.append(mover(f"row {i}", f'.page [data-song="{track["id"]}"]', pose=f"album-row-{i}",
                          app=((20, track["t"]),), entity=track["t"]))
    return rows


def artist_movers(artist, name, returning=False, list_origin=False, album_origin=False, search_origin=False):
    head = '.page .ahead'
    row = f'.page .cat-list [data-artist="{artist}"]'
    if returning and search_origin:
        row = f'.page :is(.s-lead,.s-row,.prow)[data-artist="{artist}"]'
        return [mover("travelling cover", pose="cover", track=("page", "cover"), entity=name),
                mover("travelling title", pose="title", track=("page", "name"), entity=name),
                mover("result cover", f'{row} .cv', landing="landed-cover", entity=name),
                mover("result title", f'{row} :is(.s-name,.s-t .cut,button.hit)', text=name,
                      landing="landed-title", app=((5, name),), within=(name,), entity=name)]
    title = ((6, name), (5, name))
    title_box = f'{head} h1'
    if returning:
        title = ((5, name),) if list_origin else ((8, name),) if album_origin else ()
        title_box = (f'.page :is(.alb,.palb) .by a[href$="&id={artist}"]'
                     if album_origin else f'{row} :is(.hit,.t15)')
    return [mover("cover", f'{row} .cv' if returning else f'{head} .cv', pose="cover",
                  landing="landed-cover" if returning else None, track=("page", "cover"), entity=name),
            mover("title", title_box, text=name,
                  pose="title", landing="landed-title" if returning else None, track=("page", "name"), entity=name,
                  app=title,
                  within=(name,) if returning and list_origin else ())]


def case_movers(name, phone, data=None):
    panel = mover("playback panel", '.now-side', pose="playback")
    sidebar = mover("sidebar", '.side', pose="sidebar", track=("shelf", "shelf"))
    now = mover("Now Playing sheet", '.nowp', app=((2, "Now playing"),), pose="player-sheet", track=("now", "sheet"))
    menu = mover("song menu", '.menu.up' if phone else '.menu', app=((31, "Song actions"),),
                 track=("sheet", "sheet") if phone else None)
    search = mover("search plate", '.s-over', app=((2, "Search and commands"),), pose="plate", track=("over", "plate"))
    field = mover("search field", '.s-in', app=((16, "Search your library"),))
    if name == "sort-deal" and data:
        if phone:
            added = {}
            for album in data["albums"]:
                for artist in album["artists"]:
                    added[artist] = max(added.get(artist, 0), album["added"])
            names = data["artists"]
            chosen = sorted(added, key=lambda a: (-added[a], names[a]["s"].casefold()))[:3]
            return [mover(f"sorted artist {i}", f'.cat-list [data-artist="{key}"] .t15',
                          text=names[key]["n"], app=((5, names[key]["n"]),), entity=names[key]["n"], visible=True)
                    for i, key in enumerate(chosen, 1)]
        songs = (track for track in data["tracks"] if track["t"][:1] in tuple("123456789"))
        return [mover(f"sorted song {i}", f'.page [data-song="{song["id"]}"] .title',
                      text=song["t"], app=((5, song["t"]),), within=(song["t"],), entity=song["t"], visible=True)
                for i, song in enumerate(sorted(songs, key=lambda s: s["t"].casefold())[:3], 1)]
    if name == "phone-tab":
        return [mover("source card", '.page .src:has(a[href*="id=src"])', app=((9, "Music server"),),
                      entity="Music server")]
    if name == "library-tab":
        return [mover("artist scope control", '.page [data-act="cat-who"][data-arg="main"]',
                      app=((11, "Main artists"),), entity="Main artists")]
    if name in ("sidebar-section", "privacy-page"):
        title = "Artists" if name == "sidebar-section" else "About & Privacy"
        return [mover("heading", '.page h1', text=title, entity=title, app=((6, title), (5, title)),
                      outside=("Library",) if name == "sidebar-section" else ())]
    if name == "list-navigation" and data and data.get("lists"):
        title = data["lists"][0]["name"]
        return [mover("list heading", '.page h1', text=title, entity=title,
                      app=((5, title), (6, title)), within=("songs",))]
    if name in ("sidebar-slide", "sidebar-show", "sidebar-overlay", "sidebar-overlay-close"):
        return [sidebar]
    if name == "panel-slide":
        return [panel]
    if name == "only-lyrics":
        return [sidebar]
    if name == "lyrics-tools":
        return [dict(mover("lyrics search field line", '.ly-q', app=((16, "Find in lyrics"),)), line_center=True)]
    if name == "large-lyrics" and data:
        player = data["player"]
        track_id = player["queue"][player["i"]]
        title = next(t["t"] for t in data["tracks"] if t["id"] == track_id)
        return [mover("lyrics title", '.ly-large .ly-head h1', text=title, entity=title,
                      pose="title", track=("page", "name"), app=((6, title), (5, title)))]
    if name in ("drag-queue", "queue-remove") and data:
        player = data["player"]
        tracks = {t["id"]: t["t"] for t in data["tracks"]}
        return [mover("leaving row" if name == "queue-remove" and i == 1 else f"queue row {i}",
                      '.sheet .qr' if phone else '.now-side .qr',
                      text=tracks[track_id], text_from='.q b', app=((20, tracks[track_id]),),
                      track=("queue", "gone") if name == "queue-remove" and i == 1 else None,
                      entity=tracks[track_id], visible=True)
                for i, track_id in enumerate(player["queue"][player["i"] + 1:player["i"] + 4], 1)]
    if name == "select-mode":
        return [mover("selection toolbar", '.pickbar', app=((4, "Selection actions"),))]
    if name in ("add-music", "add-music-close"):
        return [mover("Add music sheet" if phone else "Add music paper", '.addm',
                      app=((2, "Add music"),), track=("over", "sheet" if phone else "plate"), visible=phone)]
    if name in ("shortcuts", "shortcuts-close"):
        return [mover("Keyboard card", '.card.help', app=((2, "Keyboard shortcuts"),))]
    if name in ("menu-open", "menu-submenu", "play-next", "add-to-list"):
        rows = [menu]
        item = "Add to list" if name in ("menu-open", "menu-submenu") else "Play next"
        rows.append(mover("menu item", '.menu.up button' if phone else '.menu button', text=item,
                          app=((9, item), (32, item)), entity=item))
        return rows
    if name in ("search-open", "search-type", "escape-close") and not phone:
        return [search]
    if name in ("search-open", "search-type") and phone:
        return [field]
    if name == "queue-sheet" or name == "escape-close" and phone:
        return [mover("queue sheet", '.sheet', app=((2, "Playback queue"),), track=("sheet", "sheet"))]
    if name in ("panel-tabs", "player-expand", "waveform-draw", "next-song", "clock-digits"):
        rows = [now if phone else panel]
        if name in ("waveform-draw", "next-song", "clock-digits"):
            rows.append(mover("waveform", '.nowp .wave' if phone else '.tr .wave', app=((13, "Playback position"),)))
        if name in ("player-expand", "next-song", "clock-digits") and data:
            player = data["player"]
            index = player["i"] + (name in ("next-song", "clock-digits"))
            song = player["queue"][index % len(player["queue"])]
            title = next(t["t"] for t in data["tracks"] if t["id"] == song)
            if name == "player-expand":
                rows.append(mover("current cover", '.nowp .nowp-a .cv', track=("now", "cover"),
                                  app=((39, "Current track artwork"),), entity=title))
            rows.append(mover("current title", '.nowp h2' if phone else '.now-side h2', text=title,
                              app=((5, title), (6, title)), within=("Now playing",) if phone else (), entity=title,
                              track=("now", "name") if name == "player-expand" else None))
        return rows
    if name == "first-start":
        return [mover("Explore key", '.start [data-act="close-overlay"]', app=((9, "Explore the library"),))]
    if name.removesuffix("-close") in ("list-dialog", "remove-dialog", "source-remove"):
        title = {"list-dialog": "New list", "remove-dialog": "Delete list?", "source-remove": "Remove server?"}[name.removesuffix("-close")]
        return [mover("dialog", 'dialog[open]', app=((2, title),), track=("over", "plate"), entity=title)]
    return []
