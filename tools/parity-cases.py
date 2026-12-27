#!/usr/bin/env python3
"""Run named TF18 motion cases or a resting layout matrix and make contact sheets."""

import argparse
import fnmatch
import json
import os
from pathlib import Path
import subprocess
import tempfile
from urllib.parse import urlencode

from PIL import Image, ImageDraw
from parity_motion import motion_table
from parity_movers import album_movers, artist_movers, case_movers, mover
from parity_status import Status

CAPTURE = Path(__file__).with_name("parity.py")
DESKTOP, NARROW, PHONE = "1440x900", "880x900", "390x844"
SCREENS = ("albums", "artists", "songs", "artist", "album", "lists", "list", "favorites", "folders",
           "folder", "find", "find-results", "commands", "shortcuts", "settings", "privacy", "add", "now",
           "queue", "onboarding")


class NotComparable(str):
    """The other platform has no equivalent interaction."""


def pointer(label, selector, *, touch=False, right=False, index=0, at=0, text=None, wait=False):
    start, end = ("touch-start", "touch-end") if touch else ("down", "up")
    events = [dict(ms=at - 1, kind=start, label=label, index=index, right=right),
              dict(ms=at, kind=end, label=label, index=index, right=right)]
    if not touch:
        events.insert(0, dict(ms=at - 40, kind="move", label=label, index=index))
    if wait:
        events[0]["wait"] = True
    target = f"document.querySelector({json.dumps(selector)})"
    if text:
        target = f"[...document.querySelectorAll({json.dumps(selector)})].find(el => el.textContent.trim() === {json.dumps(text)})"
    if touch:
        script = f"await tap({target});"
    else:
        script = f"await click({target}, {{button: '{'right' if right else 'left'}'}});"
    return events, script


def keys(key, modifier=None, *, at=0):
    events = [dict(ms=at, kind="key-down", key=key), dict(ms=at + 1, kind="key-up", key=key)]
    if modifier:
        events.insert(0, dict(ms=at - 1, kind="key-down", key=modifier))
        events.append(dict(ms=at + 1, kind="key-up", key=modifier))
    browser_key = " " if key == "Space" else key
    return events, f"await press({json.dumps(browser_key)}, {json.dumps((modifier or '').lower())});"


def swipe(x, y, dx, dy, lead=0, *, timed=False):
    events = [dict(ms=-120, kind="touch-start", x=x, y=y)]
    if lead:
        # The prototype subtracts the first move beyond its 3 pt slop.
        events.append(dict(ms=-116, kind="touch-move", x=x + lead, y=y))
    for i in range(1, 6):
        events.append(dict(ms=-120 + i * 20, kind="touch-move", x=x + dx * i / 5, y=y + dy * i / 5))
    events.append(dict(ms=0, kind="touch-end", x=x + dx, y=y + dy))
    return events, f"await swipe({x}, {y}, {dx}, {dy}, {lead}, {json.dumps(timed)});"


def queue_drag(touch):
    start, move, end = ("touch-start", "touch-move", "touch-end") if touch else ("down", "move", "up")
    events = [dict(ms=ms, kind=kind, label="Reorder queued track", index=index)
              for ms, kind, index in ((-140, start, 0), (-70, move, 1), (-25, move, 2), (0, end, 2))]
    if not touch:
        events.insert(0, dict(ms=-160, kind="move", label="Reorder queued track", index=0))
    script = f"""
const grips = document.querySelectorAll('.qr .grip');
const a = grips[0].getBoundingClientRect(), b = grips[2].getBoundingClientRect();
await {'swipe(a.x+a.width/2, a.y+a.height/2, b.x-a.x, b.y-a.y)' if touch else 'drag(grips[0], b.x-a.x, b.y-a.y)'};
"""
    return case("queue", (events, script))


TOUCH = """
const nextLayout = () => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok)));
const settle = async () => {
    await nextLayout();
    for (const a of document.getAnimations()) if (Number.isFinite(a.effect?.getComputedTiming().endTime)) a.finish();
    await nextLayout();
};
const touch = (type, x, y) => cdp('Input.dispatchTouchEvent', {
    type, touchPoints: type === 'touchEnd' ? [] : [{x, y, id: 1}]
});
const tap = async el => {
    if (!el) throw new Error('Prototype touch target unavailable');
    const r = el.getBoundingClientRect();
    await touch('touchStart', r.x + r.width / 2, r.y + r.height / 2);
    await touch('touchEnd');
};
const swipe = async (x, y, dx, dy, lead = 0, timed = false) => {
    const epoch = (performance.timeOrigin + performance.now() - 150) / 1000;
    const event = (type, ms, x, y) => timed ? cdp('Input.dispatchTouchEvent', {
        type, timestamp: epoch + ms / 1000,
        touchPoints: type === 'touchEnd' ? [] : [{x, y, id: 1}]
    }) : touch(type, x, y);
    await event('touchStart', 0, x, y);
    if (lead) {
        await sleep(4);
        await event('touchMove', 4, x + lead, y);
    }
    for (let i = 1; i <= 5; i++) {
        await sleep(i === 1 && lead ? 16 : 20);
        await event('touchMove', 20 * i, x + dx * i / 5, y + dy * i / 5);
    }
    if (timed) await sleep(20);
    await event('touchEnd', 120, x + dx, y + dy);
};
"""


def case(screen, action, state="", before=()):
    events, prototype = action
    return screen, state, dict(app=[event for step, _ in before for event in step] + events,
                               prototype=prototype, prepare=TOUCH + "\n".join(js + "\nawait settle();" for _, js in before))


def checked(action, route, wanted=None):
    events, script = action
    check = f"LW.state.r === {json.dumps(route)}"
    if wanted is not None:
        check += f" && String(LW.state.params.id) === {json.dumps(str(wanted))}"
    return events, f"""{script}
for (let frame = 0; frame < 5 && !({check}); frame++) await nextLayout();
if (!({check})) (window.parityRouteMismatches ??= []).push({{
    expected: {json.dumps(route)}, actual: LW.state.r, id: LW.state.params.id
}});
"""


def fenced(entry, fence, **expected):
    step = next(e for e in reversed(entry[2]["app"]) if e["kind"] in ("up", "touch-end", "text", "key-down"))
    step.update(fence=fence, **expected)
    return entry


def click(screen, label, selector, state="", **options):
    return case(screen, pointer(label, selector, **options), state)


def phone(screen, label, selector, state="", **options):
    return click(screen, label, selector, state, touch=True, **options)


def first_start():
    show = """LW.overlay.open('start');
await new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok)));
if (LW.state.ov !== 'start' || !document.querySelector('.ov .start')) {
    throw new Error('Prototype first start did not open');
}"""
    return "onboarding", "r=settings&ov=none", dict(app=[], startup=True, prototype=show)


def playlist_link(scope, state):
    return f'{scope} a[href*={json.dumps(state)}]'


def playlist_actions(playlist, state, touch, at=0):
    if touch:
        return pointer("List actions", '[data-act="list-menu"]', touch=True, at=at)
    return pointer(playlist["name"], playlist_link(".side", state), right=True, at=at)


def dismiss_menu(touch):
    if not touch:
        return keys("Escape")
    events = [dict(ms=ms, kind=kind, x=20, y=55)
              for ms, kind in ((-1, "touch-start"), (0, "touch-end"))]
    return events, 'await touch("touchStart", 20, 55); await touch("touchEnd");'


def list_dialog(playlist, touch=False, undo=False, close=False):
    state = urlencode({"id": playlist["id"]})
    start = playlist_actions(playlist, state, touch, at=-1800 if undo or close else -900)
    delete = pointer("Delete list", '.menu button,.sheet button,[role="dialog"] button',
                     text="Delete list", touch=touch, at=-1200 if undo or close else 0)
    if close:
        return case("list", cancel_dialog(touch), state, before=(start, delete))
    if not undo:
        return case("list", delete, state, before=(start,))
    confirm = pointer("Delete list", 'dialog[open] button', text="Delete List", touch=touch, at=-600)
    origin = "lists" if touch else "albums"
    history = ()
    if touch:
        open_list = pointer(playlist["name"], playlist_link(".page", state), touch=True, at=-2700)
        history = (checked(open_list, "list", playlist["id"]),)
    return case(origin, pointer("Undo", '.toast button', text="Undo", touch=touch, wait=True),
                before=history + (start, delete, confirm))


def cancel_dialog(touch):
    return pointer("Cancel", 'dialog[open] button', text="Cancel", touch=touch)


def source_menu(touch, at=0):
    return pointer("Options", '.src [data-act="src-menu"]', touch=touch, at=at)


def source_remove(touch=False, close=False):
    start = source_menu(touch, at=-1800 if close else -900)
    remove = pointer("Remove source", '.menu button,.sheet button,[role="dialog"] button',
                     text="Remove source", touch=touch, at=-900 if close else 0)
    if close:
        return case("folders", cancel_dialog(touch), before=(start, remove))
    return case("folders", remove, before=(start,))


# One row per motion marked done in proto-f/COVERAGE.md, in the same order.
# A missing variant carries a reason if the row applies to that device.
CASES = {
    "sidebar-section": {DESKTOP: click("albums", "Artists", '.side a[href*="r=artists"]')},
    "phone-tab": {PHONE: fenced(phone("albums", "Folders", '.nav a[href*="r=folders"]'), "sources")},
    "library-tab": {PHONE: phone("albums", "Artists", '.page a[href*="r=artists"]')},
    "list-navigation": dict.fromkeys((DESKTOP, PHONE), "Needs a playlist in the fixture"),
    "album-tow": {DESKTOP: "Needs a common visible release selected from the current fixture",
                  PHONE: "Needs a common visible release selected from the current fixture"},
    "folder-step": {DESKTOP: fenced(click("folders", "Music server", '.src a[href*="id=src"]'), "folder"),
                    PHONE: fenced(phone("folders", "Music server", '.src a[href*="id=src"]'), "folder")},
    "back": {DESKTOP: "Needs a visible album in the shared fixture",
             PHONE: "Needs a visible album in the shared fixture"},
    "edge-swipe-back": {PHONE: "Needs a visible album in the shared fixture"},
    "active-tab-back": {PHONE: "Needs a visible album in the shared fixture"},
    "sort-deal": {DESKTOP: click("songs", "Sort by Title", '.th [data-sort="title"]'),
                  PHONE: case("artists", pointer("Recently added", '.menu button,.sheet button,[role="dialog"] button',
                                                touch=True, text="Recently added"),
                              before=(pointer("Sort artists", '[data-act="cat-sorts"]', touch=True, at=-900),))},
    "sidebar-slide": {DESKTOP: click("albums", "Hide sidebar", '.bar-l [data-act="side"]')},
    "sidebar-overlay": {NARROW: click("albums", "Show sidebar", '.bar-l [data-act="side"]')},
    "panel-slide": {DESKTOP: click("songs", "Toggle now playing panel", '.modes [data-act="panel"]', 'panel=none')},
    "panel-tabs": {DESKTOP: fenced(click("queue", "Lyrics", '[data-act="panel-tab"][data-arg="lyrics"]'), "lyrics"),
                    PHONE: fenced(phone("now", "Lyrics", '.nowp [data-act="now"][data-arg="lyrics"]'), "lyrics")},
    "player-expand": {PHONE: phone("albums", "Open now playing", '.mini .open')},
    "large-lyrics": {DESKTOP: fenced(click("queue", "Full view", '[data-ly="large"]', 'panel=lyrics&t=42'), "lyrics")},
    "only-lyrics": {DESKTOP: fenced(click("lyrics", "Only lyrics", '[data-ly="wide"]', 'panel=queue&t=42'), "lyrics")},
    "lyrics-tools": {DESKTOP: click("queue", "Find", '[data-ly="find"]', 'panel=lyrics&t=42')},
    "play-key": {DESKTOP: case("albums", keys("Space")), PHONE: phone("albums", "Play", '.mini .pp')},
    "waiting-for-song": {DESKTOP: "Needs a local fake playback preparation delay",
                         PHONE: "Needs a local fake playback preparation delay"},
    "next-song": {DESKTOP: click("queue", "Next", '.ctl [data-act="next"]'),
                  PHONE: phone("now", "Next", '.pctl [data-act="next"]')},
    "clock-digits": {DESKTOP: click("queue", "Next", '.ctl [data-act="next"]', 't=42'),
                     PHONE: phone("now", "Next", '.pctl [data-act="next"]', 't=42')},
    "waveform-draw": {DESKTOP: case("queue", keys("Space")), PHONE: phone("now", "Play", '.pctl .pp', index=1)},
    "lyrics-line": {DESKTOP: "Needs a visible synced line target", PHONE: "Needs a visible synced line target"},
    "shuffle-key": {DESKTOP: click("queue", "Shuffle", '[data-act="mode"][data-arg="shuffle"]'),
                     PHONE: phone("now", "Shuffle", '.nowp [data-act="mode"][data-arg="shuffle"]')},
    "audio-output": dict.fromkeys((DESKTOP, PHONE), NotComparable("The Linux debug host has no native route picker")),
    "favorite-rays": {DESKTOP: click("queue", "Favorite current song", '[data-fav]'),
                      PHONE: phone("now", "Favorite current song", '.nowp [data-fav]')},
    "keep-offline": {DESKTOP: click("album", "Keep offline", '.page [data-act="offline"]'),
                     PHONE: phone("album", "Keep offline", '.page [data-act="offline"]')},
    "offline-banner": {DESKTOP: click("albums", "Go online", '.side .offl[data-act="net"]', 'offline=1'),
                        PHONE: phone("albums", "Go online", '.deck .offl [data-act="net"]', 'offline=1')},
    "select-row": {DESKTOP: click("songs", "Title", '.tbl .row[data-song]'),
                   PHONE: "Needs a preselected song list and Select mode state"},
    "select-mode": {PHONE: phone("album", "Select", '.page [data-act="pick-start"]')},
    "play-next": {DESKTOP: "Needs a common open song menu target", PHONE: "Needs a common open song menu target"},
    "add-to-list": {DESKTOP: "Needs a common song menu submenu", PHONE: "Needs a common song action sheet"},
    "drag-queue": {DESKTOP: queue_drag(False), PHONE: queue_drag(True)},
    "queue-remove": {DESKTOP: fenced(click("queue", "Remove from queue", '.upn-l [data-act="queue-remove"]'), "queue-remove"),
                     PHONE: fenced(phone("queue", "Remove from queue", '.sheet .q-l [data-act="queue-remove"]'), "queue-remove")},
    "row-swipe": {PHONE: case("songs", swipe(235, 239, -110, 0))},
    "list-dialog": {DESKTOP: click("albums", "New list", '.side [data-act="new-list"]'),
                    PHONE: phone("lists", "New list", '.page [data-act="new-list"]')},
    "queue-sheet": {PHONE: phone("now", "Show full queue", '.nowp [data-act="now"][data-arg="queue"]')},
    "search-open": {DESKTOP: click("artists", "Search", '.side-search'),
                    PHONE: phone("albums", "Find", '.nav a[href*="r=find"]')},
    "search-type": {DESKTOP: fenced(case("commands", ([dict(ms=0, kind="text", text="remix")], 'await cdp("Input.insertText", {text: "remix"});')), "search", query="remix"),
                    PHONE: fenced(case("find", ([dict(ms=0, kind="text", text="remix")], 'await cdp("Input.insertText", {text: "remix"});'),
                                before=(pointer("Search your library", '.s-in', touch=True, at=-800),)), "search", query="remix")},
    "search-activate": {DESKTOP: case("commands", keys("Enter"), 'ov.q=remix'),
                        PHONE: "Needs a common visible search result"},
    "menu-open": {DESKTOP: click("folders", "Source actions", '.src [data-act="src-menu"]'),
                  PHONE: phone("folders", "Source actions", '.src [data-act="src-menu"]')},
    "menu-submenu": {DESKTOP: "Needs a common open song menu", PHONE: "Needs a common open song menu"},
    "remove-dialog": dict.fromkeys((DESKTOP, PHONE), "Needs a playlist in the fixture"),
    "source-remove": {DESKTOP: source_remove(), PHONE: source_remove(True)},
    "add-music": {DESKTOP: click("folders", "Add music or server", '.side [data-act="add-music"]'),
                  PHONE: phone("folders", "Add music", '.page [data-act="add-music"]')},
    "first-start": {DESKTOP: first_start(), PHONE: first_start()},
    "shortcuts": {DESKTOP: case("artists", keys("?"))},
    "privacy-page": {DESKTOP: click("settings", "About & Privacy", '.sets a[href*="privacy"]'),
                     PHONE: phone("settings", "About & Privacy", '.sets a[href*="privacy"]')},
    "settings-switch": {DESKTOP: click("settings", "Reduce motion", '[data-act="set"][data-arg="still"]'),
                        PHONE: phone("settings", "Reduce motion", '[data-act="set"][data-arg="still"]')},
    "support-toast": {DESKTOP: click("privacy", "Support", '.webs button', text="Support"),
                      PHONE: phone("privacy", "Support", '.webs button', text="Support")},
    "toast-undo": dict.fromkeys((DESKTOP, PHONE), "Needs a playlist in the fixture"),
    "hover-press": {DESKTOP: case("artists", ([dict(ms=0, kind="move", label="Search")], 'await hover(".side-search");')),
                    PHONE: case("albums", ([dict(ms=0, kind="touch-start", label="Find")],
                                           'const r = document.querySelector(\'.nav a[href*="r=find"]\').getBoundingClientRect(); await touch("touchStart", r.x+r.width/2, r.y+r.height/2);'))},
    "escape-close": {DESKTOP: case("commands", keys("Escape")), PHONE: phone("queue", "Close queue", '.sheet [data-act="now"]')},
}


def shell_cases(theme):
    def by_size(make):
        return {size: make(touch) for size, touch in ((DESKTOP, False), (PHONE, True))}

    def list_name(touch, at=0):
        return pointer("New list", '[data-act="new-list"]', touch=touch, at=at)

    def add_music(touch, at=0):
        label = "Add music" if touch else "Add music or server"
        scope = ".page" if touch else ".side"
        return pointer(label, f'{scope} [data-act="add-music"]', touch=touch, at=at)

    def close_start(touch):
        screen, _, start = first_start()
        entry = case(screen, pointer("Explore the library", '.start [data-act="close-overlay"]', touch=touch),
                     "r=albums&ov=none", before=(([], start["prototype"]),))
        entry[2]["startup"] = True
        return entry

    def settings(touch):
        return pointer("Settings", '.page a[href*="r=settings"]' if touch else '.side a[href*="r=settings"]', touch=touch)

    def scroll_to_privacy(at):
        events, script = swipe(168, 628, 0, -475, timed=True)
        for step in events:
            step["ms"] += at
        return events, script + "\nawait sleep(350);"

    def privacy(touch, back=False):
        scroll = (scroll_to_privacy(-1800 if back else -900),) if touch else ()
        enter = pointer("About & Privacy", '.sets a[href*="privacy"]', touch=touch, at=-900 if back else 0)
        if back:
            leave = checked(pointer("Back", '.page [data-act="back"]', touch=touch), "settings")
            return case("settings", leave, before=scroll + (enter,))
        return case("settings", enter, before=scroll)

    def favorites(touch):
        scope = ".page" if touch else ".side"
        action = pointer("Favorites", f'{scope} a[href*="id=favorites"]', touch=touch)
        return case("lists" if touch else "albums", checked(action, "list", "favorites"))

    def folder_back(touch):
        events, script = pointer("Music server", '.src a[href*="id=src"]', touch=touch, at=-900)
        events[-1]["fence"] = "folder"
        back = checked(pointer("Back", '.page [data-act="back"]', touch=touch), "folders")
        return fenced(case("folders", back, before=((events, script),)), "sources")

    next_theme = "Light" if theme == "dark" else "Dark"
    return {
        "source-menu-open": by_size(lambda touch: case("folders", source_menu(touch))),
        "source-menu-close": by_size(lambda touch: case("folders", dismiss_menu(touch), before=(source_menu(touch, -900),))),
        "source-remove-close": by_size(lambda touch: source_remove(touch, close=True)),
        "list-dialog-close": by_size(lambda touch: case("lists" if touch else "albums", cancel_dialog(touch),
                                                        before=(list_name(touch, -900),))),
        "remove-dialog-close": dict.fromkeys((DESKTOP, PHONE), "Needs a playlist in the fixture"),
        "list-menu-open": dict.fromkeys((DESKTOP, PHONE), "Needs a playlist in the fixture"),
        "list-menu-close": dict.fromkeys((DESKTOP, PHONE), "Needs a playlist in the fixture"),
        "add-music-close": by_size(lambda touch: case("folders", pointer("Close", '.addm [data-act="close-overlay"]', touch=touch),
                                                       before=(add_music(touch, -900),))),
        "add-server-open": by_size(lambda touch: case("folders", pointer("A server…", '[data-act="add-step"][data-arg="server"]', touch=touch),
                                                       before=(add_music(touch, -900),))),
        "first-start-close": by_size(close_start),
        "shortcuts-close": by_size(lambda touch: case("artists", keys("Escape"), before=(keys("?", at=-900),))),
        "shortcuts": by_size(lambda touch: case("artists", keys("?"))),
        "settings-open": by_size(lambda touch: case("albums", checked(settings(touch), "settings"))),
        "privacy-page": by_size(privacy),
        "privacy-back": by_size(lambda touch: privacy(touch, back=True)),
        "theme-switch": by_size(lambda touch: click("settings", f"Use {next_theme.lower()} appearance",
                                                  f'[data-act="set"][data-arg="look:{next_theme.lower()}"]', touch=touch)),
        "favorites-open": by_size(favorites),
        "folder-back": by_size(folder_back),
        "lists-open": {PHONE: phone("albums", "Lists", '.nav a[href*="r=lists"]'),
                       DESKTOP: NotComparable("The prototype keeps the Lists index in the desktop sidebar")},
        "sidebar-show": {DESKTOP: case("albums", pointer("Show sidebar", '.bar-l [data-act="side"]'),
                                         before=(pointer("Hide sidebar", '.bar-l [data-act="side"]', at=-900),))},
        "sidebar-overlay-close": {NARROW: case("albums", pointer("Hide sidebar", '.bar-l [data-act="side"]'),
                                               before=(pointer("Show sidebar", '.bar-l [data-act="side"]', at=-900),))},
    }


def library_cases(data):
    """Use the fixture's own release and song labels for interactions with rows."""
    albums = data["albums"]
    album = min(albums, key=lambda a: (a["ar"].removeprefix("The ").casefold(), a["y"], a["t"]))
    album_selector = f'.page [data-album="{album["id"]}"] .hit'
    album_state = f'id={album["id"]}'
    track = next(t for t in data["tracks"] if t["al"] == album["id"])
    track_selector = f'.page [data-song="{track["id"]}"]'
    album_label = album["t"]
    artist = data["artists"][0]["n"]
    player = data["player"]
    track_titles = {t["id"]: t["t"] for t in data["tracks"]}
    playing = track_titles[player["queue"][player["i"]]]
    next_title = track_titles[player["queue"][(player["i"] + 1) % len(player["queue"])]]
    lyric = data.get("lyrics", {}).get(player["queue"][player["i"]], {})
    line = next(((i, line["text"]) for i, line in enumerate(lyric.get("lines", []))
                 if line.get("text") and 42 < line.get("t", 0) <= 55), None)
    inferred = {}
    for size, touch in ((DESKTOP, False), (PHONE, True)):
        menu = pointer(f'Actions for {track["t"]}', f'{track_selector} [data-act="menu"]', touch=touch, at=-900)
        def menu_item(text, at=0):
            return pointer(text, '.menu button,.sheet button,[role="dialog"] button', touch=touch, text=text, at=at)

        open_album = checked(pointer(album_label, album_selector, touch=touch, at=-900), "album", album["id"])

        def back_from_album(action):
            entry = case("albums", checked(action, "albums"), before=(open_album,))
            entry[2]["before_route"] = ("Album", album_label)
            entry[2]["movers"] = album_movers(album, (), touch, returning=True)
            entry[2]["expect"] = ("Albums", "")
            return entry

        next_key = '.pctl [data-act="next"]' if touch else '.ctl [data-act="next"]'
        deck = "now" if touch else "queue"
        waiting = fenced(click("album", "Play", '.page .keys .pri', album_state, touch=touch),
                         "waiting-for-song", song=track["t"])
        waiting[2]["prototype"] = """
const interval = window.setInterval;
// Keep the prototype's simulated download outstanding while FILM samples the play key.
window.setInterval = (fn, delay, ...args) => interval(delay === 800 ? () => {} : fn, delay, ...args);
""" + waiting[2]["prototype"] + """
window.setInterval = interval;
await nextLayout();
if (!document.documentElement.classList.contains('loading')) {
    throw new Error('Prototype did not hold playback preparation');
}
"""
        variants = {
            "album-tow": click("albums", album_label, album_selector, touch=touch),
            "next-song": fenced(click(deck, "Next", next_key, touch=touch), "playback", song=next_title, waveform=True),
            "waiting-for-song": waiting,
            "clock-digits": fenced(click(deck, "Next", next_key, 't=42', touch=touch), "playback", song=next_title),
            "waveform-draw": fenced(phone("now", "Play", '.pctl .pp', index=1) if touch else case("queue", keys("Space")),
                                    "playback", song=playing, playing=True, waveform=True),
            "back": back_from_album(pointer("Back", '.page:not(.was) [data-act="back"]', touch=touch)),
            "select-row": case("album", pointer(track["t"], track_selector, touch=touch), album_state,
                               before=(pointer("Select", '[data-act="pick-start"]', touch=True, at=-900),) if touch else ()),
            "menu-open": click("album", f'Actions for {track["t"]}', f'{track_selector} [data-act="menu"]', album_state, touch=touch),
            "play-next": case("album", menu_item("Play next"), album_state, before=(menu,)),
            "menu-submenu": case("album", menu_item("Add to list"), album_state, before=(menu,)),
        }
        if lists := data.get("lists"):
            playlist = lists[0]
            state = urlencode({"id": playlist["id"]})
            variants.update({
                "list-navigation": click("lists" if touch else "albums", playlist["name"],
                                         playlist_link(".page" if touch else ".side", state), touch=touch),
                "list-menu-open": case("list", playlist_actions(playlist, state, touch), state),
                "list-menu-close": case("list", dismiss_menu(touch), state,
                                        before=(playlist_actions(playlist, state, touch, at=-900),)),
                "remove-dialog": list_dialog(playlist, touch),
                "remove-dialog-close": list_dialog(playlist, touch, close=True),
                "toast-undo": list_dialog(playlist, touch, undo=True),
                "add-to-list": case("album", menu_item(playlist["name"]), album_state,
                                    before=(pointer(f'Actions for {track["t"]}', f'{track_selector} [data-act="menu"]', touch=touch, at=-1800),
                                            menu_item("Add to list", at=-900))),
            })
        variants["album-tow"][2]["movers"] = album_movers(album, [t for t in data["tracks"] if t["al"] == album["id"]], touch)
        folder_name = album["dir"].split("/", 2)[1] if album["dir"].count("/") >= 2 else artist
        folder_step = fenced(click("folders", "Music server", '.src a[href*="id=src"]', touch=touch), "folder")
        folder_step[2]["movers"] = [mover("folder row", '.page [data-dir]', text=folder_name, text_from=".hit",
                                           app=((20 if touch else 24, folder_name),), entity=folder_name)]
        variants["folder-step"] = folder_step
        if touch:
            variants["edge-swipe-back"] = back_from_album(swipe(4, 390, 240, 2, lead=4))
            variants["active-tab-back"] = back_from_album(pointer("Library", '.nav a[href*="r=albums"]', touch=True))
            variants["search-activate"] = phone("find-results", artist, '[data-do="go"]', urlencode({"q": artist}), text=artist)
        if lyric.get("kind") == "sync" and line:
            variants["lyrics-line"] = fenced(click(deck, line[1], f'.ly-list li[data-i="{line[0]}"]',
                                             'now=lyrics&t=42' if touch else 'panel=lyrics&t=42', touch=touch), "lyrics")
            variants["lyrics-line"][2]["movers"] = [
                mover("chosen line" if i == line[0] else f"line {i + 1}", f'.ly-list li[data-i="{i}"]',
                      text=lyric["lines"][i]["text"], text_from=".tx", within=("Lyrics",),
                      app=((9, lyric["lines"][i]["text"]),), entity=lyric["lines"][i]["text"])
                for i in range(max(0, line[0] - 1), min(line[0] + 2, len(lyric["lines"])))
                if lyric["lines"][i].get("text")
            ]
        for name, variant in variants.items():
            inferred.setdefault(name, {})[size] = variant
    return inferred


def artist_cases(data, names):
    artists, albums, songs = data["artists"], data["albums"], data["tracks"]
    owned = {}
    for album in albums:
        for artist in album["artists"]:
            owned.setdefault(artist, []).append(album)
    counts = {}
    for song in songs:
        for artist in set(song["artists"] + song["remixers"]):
            counts[artist] = counts.get(artist, 0) + 1
    by_name = {artist["n"].casefold(): i for i, artist in enumerate(artists)}
    rich = [by_name[name.casefold()] for name in names] or sorted(owned, key=lambda i: -counts.get(i, 0))[:2]
    small = next((i for i, records in owned.items() if len(records) == 1 and records[0]["cover"]
                  and 1 <= counts.get(i, 0) <= 3 and artists[i]["n"].isascii()
                  and artists[i]["n"].replace(" ", "").isalnum() and len(artists[i]["n"]) >= 5), None)
    song = next((s for s in songs[:12] if s["artists"]), None)
    if not rich or small is None or song is None or not any(a["cover"] for a in owned.get(rich[-1], [])):
        raise ValueError("artist-tow needs a small artist, a credited song near the top and artwork on the selected album")
    sources = [("list", rich[0]), ("list-small", small), ("songs", song["artists"][0]),
               ("album", rich[-1]), ("search", rich[0]), ("search-small", small)]
    back_key = keys("[", "Ctrl")
    build = "await nextLayout();"
    pause = f"""{build}
for (const a of document.getAnimations()) {{ a.pause(); a.currentTime = 130; }}
{build}
"""

    def shifted(action, delta):
        events, script = action
        return [dict(event, ms=event["ms"] + delta) for event in events], script

    def trigger(action):
        return next(event["ms"] for event in action[0] if event["kind"] in ("up", "touch-end")
                    or (event["kind"] == "key-down" and event["key"] == "["))

    result = {}
    for origin, artist in sources:
        label = artists[artist]["n"]
        key = f"artist-tow-{origin}"
        for viewport, touch in ((DESKTOP, False), (PHONE, True)):
            source = origin.split("-")[0]
            screen, address, back, expected = {
                "list": ("artists", urlencode({"q": label, "who": "all"}), "Artists", "Artists"),
                "songs": ("songs", "", "Songs", "Songs"),
                "album": ("album", "", "", "Album"),
                "search": ("find-results", urlencode({"q": label}), "Find", "Find"),
            }[source]
            href = f'a[href$="&id={artist}"]'
            if source == "list":
                selector = f'.page:not(.was) .cat-list [data-artist="{artist}"]'
                selector += '' if touch else ' a.hit'
            elif source == "songs":
                selector = f'.page:not(.was) [data-song="{song["id"]}"] .by {href}'
            elif source == "album":
                album = next(a for a in owned[artist] if a["cover"])
                address, back = f'id={album["id"]}', album["t"]
                selector = f'.page:not(.was) :is(.alb,.palb) .by {href}'
            else:
                selector = f'.page:not(.was) :is(.s-lead,.s-row,.prow)[data-artist="{artist}"]'
                selector += ' [data-do="go"]' if touch else ' [data-do="go"], ' + selector
            opened = checked(pointer(label, selector, touch=touch, wait=source == "search"), "artist", artist)
            restored = "find" if source == "search" else screen
            button = pointer(back if touch else "Back", '.page:not(.was) [data-act="cat-back"]', touch=touch)
            variants = {"": (opened, (), ("Artist", label)),
                        "-back-key": (checked(back_key, restored), (shifted(opened, -900),), (expected, "")),
                        "-back-button": (checked(button, restored), (shifted(opened, -900),), (expected, "")),
                        "-back-swipe": (checked(swipe(4, 390, 240, 2, lead=4, timed=source == "search"), restored), (shifted(opened, -900),), (expected, ""))}
            actions = (
                ("-interrupt-back", opened, checked(back_key, restored), (), (expected, "")),
                ("-interrupt-reopen", checked(back_key, restored), opened, (shifted(opened, -900),), ("Artist", label)),
            )
            for suffix, first, second, before, end in actions:
                events, js = shifted(first, trigger(second) - trigger(first) - 130)
                variants[suffix] = ((sorted(events + second[0], key=lambda event: event["ms"]),
                                     js + pause + second[1]), before, end)
            for suffix, (action, before, end) in variants.items():
                if touch and source == "search":
                    # Loading the Find hash directly skips the prototype's phone tab history.
                    enter_find = ([], 'LW.go("albums", {}, {replace: true}); await settle();\n'
                                      f'LW.go("find", {{q: {json.dumps(label)}}}, {{replace: true}});')
                    before = (enter_find, *before)
                entry = case(screen, action, address, before=before)
                entry[2]["expect"] = end
                entry[2]["movers"] = artist_movers(artist, label, returning=end[0] != "Artist",
                                                  list_origin=source == "list", album_origin=source == "album",
                                                  search_origin=source == "search")
                if suffix:
                    entry[2]["before_route"] = ("Artist", label)
                if touch and suffix == "-back-button":
                    # Wait for the settled artist's visible covers before retaining the outgoing page.
                    press = next(event for event in entry[2]["app"]
                                 if event["kind"] == "touch-start" and event["ms"] == -1)
                    press["fence"] = "artwork"
                if source == "songs" and touch:
                    entry = NotComparable("The prototype phone Songs byline is plain text and cannot open an artist")
                elif suffix == "-back-swipe" and not touch:
                    entry = NotComparable("The prototype only registers the edge swipe on its phone view")
                result.setdefault(key + suffix, {})[viewport] = entry
    first = artists[rich[0]]["n"]
    palette = case("commands", checked(keys("Enter"), "artist", rich[0]), urlencode({"ov.q": first}))
    palette[2]["expect"] = ("Artist", first)
    palette[2]["movers"] = artist_movers(rich[0], first)
    result["artist-tow-search-palette"] = {DESKTOP: palette}
    return result


def sheet(pairs, destination):
    if not pairs:
        return
    columns, width, height = 3, 475, 185
    sheet = Image.new("RGB", (columns * width, ((len(pairs) + columns - 1) // columns) * height), "#262626")
    draw = ImageDraw.Draw(sheet)
    for i, paths in enumerate(pairs):
        x, y = i % columns * width, i // columns * height
        draw.text((x + 8, y + 6), paths[0].parent.name, fill="white")
        available = (height - 28) // len(paths)
        for j, path in enumerate(paths):
            with Image.open(path) as image:
                image.thumbnail((width - 16, available))
                sheet.paste(image, (x + 8, y + 26 + j * available))
    sheet.save(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", action="append", default=[], help="name or glob, repeatable")
    parser.add_argument("--artist", action="append", default=[], help="artist names for artist-tow, repeatable")
    parser.add_argument("--list", action="store_true", help="list motion cases and their viewports")
    parser.add_argument("--rest", choices=("none", "quick", "all"), default="none")
    parser.add_argument("--screen", action="append", choices=SCREENS, help="restrict rest captures to these screens")
    parser.add_argument("--theme", choices=("dark", "light", "both"), default="light")
    parser.add_argument("--viewport", action="append", default=[], help="restrict either matrix to this viewport; repeatable")
    parser.add_argument("--reduced", action="store_true", help="compare reduced motion")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--app", type=Path)
    parser.add_argument("--status", action="store_true", help="update the shared TF18 parity status")
    parser.add_argument("--commit", help="LocalWave revision used to build the measured app")
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    args = parser.parse_args()
    selected = args.case or (["*"] if args.rest == "none" else [])
    fixture = Path(os.environ["TF18"]) / "fixture/reference.json"
    variants_from_data = {}
    artist_variants = {}
    data = None
    if fixture.is_file() and (selected or args.list):
        data = json.loads(fixture.read_text())
        variants_from_data = library_cases(data)
        if args.list or any(fnmatch.fnmatchcase("artist-tow-list", p) or "artist" in p
                            or fnmatch.fnmatchcase("search-activate", p) for p in selected):
            try:
                artist_variants = artist_cases(data, args.artist)
            except KeyError as error:
                parser.error(f"unknown fixture artist {error}")
            except ValueError as error:
                parser.error(str(error))
    cases = {**CASES, **artist_variants}
    cases.update(shell_cases("light"))
    if args.list:
        for name, variants in cases.items():
            variants = {**variants, **variants_from_data.get(name, {})}
            print(name, *(f"{size}{'*' if isinstance(case, str) else ''}" for size, case in variants.items()))
        return
    if args.out is None:
        parser.error("--out is required for captures")
    root = args.out.resolve()
    root.mkdir(parents=True, exist_ok=True)
    status = None
    if args.status:
        if not args.commit or not all(c in "0123456789abcdef" for c in args.commit) or not 7 <= len(args.commit) <= 40:
            parser.error("--status needs --commit with the revision of the measured app")
        status = Status(Path(os.environ["TF18"]), args.commit)
    if subprocess.run(["git", "-C", root, "rev-parse", "--is-inside-work-tree"],
                      capture_output=True).stdout.strip() == b"true":
        parser.error("write private comparisons outside Git worktrees")
    logs, rest, films, poses = [], [], [], []
    themes = ("light", "dark") if args.theme == "both" else (args.theme,)

    def run(name, screen, size, theme, state="", motion=None):
        target = root / name
        target.mkdir(exist_ok=True)
        if args.reduced:
            state = "&".join(filter(None, (state, "reduced=1")))
        command = [str(CAPTURE), screen, size, theme, "--scale", str(args.scale), "--out", str(target), "--state", state]
        if args.app:
            command.extend(["--app", str(args.app.resolve())])
        with tempfile.TemporaryDirectory(prefix="lw-case-") as temp:
            if motion is None:
                command.append("--layout")
            else:
                path = Path(temp) / "motion.json"
                path.write_text(json.dumps(motion), encoding="utf-8")
                command.extend(["--motion", str(path)])
            result = subprocess.run(command, text=True, capture_output=True)
            first = result.stdout + result.stderr
            if (result.returncode and "LOCALWAVE_PARITY_CRASH=" not in first
                    and "Library initialization timed out during qualification" in first):
                result = subprocess.run(command, text=True, capture_output=True)
                first += "\nRetry with a fresh private library and compositor.\n" + result.stdout + result.stderr
        log = target / "capture.log"
        log.write_text(first, encoding="utf-8")
        if motion and (target / "compact.png").is_file():
            films.append((target / "compact.png",))
            geometry = target / "motion-layout.json"
            if geometry.is_file():
                poses.append((name, json.loads(geometry.read_text(encoding="utf-8"))))
        if result.returncode:
            crashes = [line.partition("=")[2] for line in first.splitlines()
                       if line.startswith("LOCALWAVE_PARITY_CRASH=")]
            return f"CRASH ({crashes[-1]})" if crashes else f"failed ({log.relative_to(root)})"
        if motion:
            result = json.loads((target / "motion-result.json").read_text(encoding="utf-8"))
            return (f"captured ({result['distinct_app_frames']} app / "
                    f"{result['distinct_prototype_frames']} prototype poses)")
        rest.append((target / "side-by-side.png",))
        return (target / "layout.md").read_text(encoding="utf-8").splitlines()[0]

    def report(name, result):
        logs.append((name, result))
        print(name, result, flush=True)
        if status:
            status.record(name, result, root / name, reduced=args.reduced)

    if args.rest != "none":
        rest_sizes = (DESKTOP, PHONE) if args.rest == "quick" else (DESKTOP, "1024x900", NARROW, PHONE)
        for screen in args.screen or SCREENS:
            for size in args.viewport or rest_sizes:
                for theme in themes:
                    name = f"rest-{screen}-{size}-{theme}"
                    result = run(name, screen, size, theme)
                    report(name, result)
    ordered = dict.fromkeys(name for pattern in selected for name in cases if fnmatch.fnmatchcase(name, pattern))
    for name in ordered:
        variants = {**cases[name], **variants_from_data.get(name, {})}
        if name == "search-activate" and artist_variants:
            variants = {DESKTOP: artist_variants["artist-tow-search-palette"][DESKTOP],
                        PHONE: artist_variants["artist-tow-search"][PHONE]}
        for size, variant in variants.items():
            if args.viewport and size not in args.viewport:
                continue
            for theme in themes:
                if name == "theme-switch":
                    variant = shell_cases(theme)[name][size]
                full = f"motion-{name}-{size}-{theme}"
                if isinstance(variant, NotComparable):
                    result = f"not comparable ({variant})"
                elif isinstance(variant, str):
                    result = f"pending ({variant})"
                else:
                    variant[2].setdefault("movers", case_movers(name, size == PHONE, data))
                    result = run(full, variant[0], size, theme, variant[1], variant[2])
                report(full, result)
    sheet(rest + films, root / "contact.png")
    if poses:
        (root / "motion-layout.md").write_text(motion_table(poses), encoding="utf-8")
    rows = (f"| {name} | {result} |" for name, result in logs)
    (root / "results.md").write_text("| Case | Result |\n| --- | --- |\n" + "\n".join(rows) + "\n", encoding="utf-8")
    return int(any(result.startswith(("failed", "pending", "CRASH")) for _, result in logs))


if __name__ == "__main__":
    raise SystemExit(main())
