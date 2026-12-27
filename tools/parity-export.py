#!/usr/bin/env python3
"""Export the running prototype's data to a private fixture directory."""

import argparse
from datetime import datetime, timezone
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from unicodedata import category, normalize

from PIL import Image

SNAPSHOT = """
const {db, player, lists} = LW;
return JSON.stringify({
    artists: db.artists.map(({n, s}) => ({n, s})),
    albums: db.albums.map(({t, a, c, y, k, g, c0, d, n}) => ({t, a, c, y, k, g, c0, d, n})),
    songs: db.songs.map(({t, al, a, r, c, tr, di, len, f, br, ly, y}, i) =>
        ({t, al, a, r, c, tr, di, len, f, br, ly, y, state: db.state(i),
          plays: db.plays(i), fav: db.favs.has(i)})),
    history: db.history,
    recent: [...document.querySelectorAll('[data-do="recent"]')].map(e => e.dataset.v),
    lists: lists.filter(l => !l.auto).map(l => ({id: l.id, name: l.name, tracks: l.songs.map(String)})),
    player: {queue: player.queue.map(String), i: player.i, t: player.time(), vol: 1, label: player.ctx.label},
    waveforms: Object.fromEntries(player.queue.map(i => [i, {mobile: LW.peaks(i, 96), desktop: LW.peaks(i, 200)}])),
    lyrics: Object.fromEntries([...new Set([...player.queue, ...db.songs.filter(s => s.ly).map(s => s.i)])]
        .map(i => [i, LW.lyrics.of(i)]).filter(([, doc]) => doc.kind !== 'none')),
});
"""


def name(value):
    return re.sub(r"[/:\x00]", "-", re.sub(r":\s", " - ", value)).strip() or "Unknown"


def added(value):
    if not value:
        return 0
    return datetime.fromisoformat(value).replace(tzinfo=timezone.utc).timestamp() * 1000


def sort_name(value):
    folded = "".join(char for char in normalize("NFD", value) if not category(char).startswith("M"))
    return re.sub(r"^the\s+", "", folded.lower())


def export(data, covers, output):
    folders, tracks, albums = [], [], []
    history = {h["song"]: h for h in data["history"]}
    paths, images = {}, {}
    artist_names = sorted(dict.fromkeys(name(album["c"]) for album in data["albums"]), key=sort_name)
    for i, artist in enumerate(artist_names):
        folder = f"src/{artist}"
        folders.append(dict(id=f"p{i}", path=folder, name=artist, parent=None))
        paths[artist] = folder
    for i, album in enumerate(data["albums"]):
        artist = paths[name(album["c"])]
        title = name(album["t"])
        folder = f"{artist}/{title}"
        existing = images.get(folder, 0)
        images[folder] = existing + 1
        if existing:
            title += f" ({album['y'] or i}) [{i}]"
            folder = f"{artist}/{title}"
        folders.append(dict(id=f"a{i}", path=folder, name=title, parent=artist))
        art = album["c0"]
        cover_ext = ""
        if art >= 0:
            large = covers / "big" / f"{art}.jpg"
            if large.exists():
                cover_ext = "jpg"
                shutil.copyfile(large, output / f"reference-{i}.jpg")
            else:
                cover_ext = "png"
                x, y = art % 8 * 240, art % 64 // 8 * 240
                with Image.open(covers / f"mid-{art // 64}.jpg") as sheet:
                    sheet.crop((x, y, x + 240, y + 240)).save(output / f"reference-{i}.png")
        albums.append(dict(id=str(i), t=album["t"], ar=album["c"], y=album["y"], dir=folder,
                           kind=album["k"], artists=album["a"], genres=album["g"],
                           cover=art >= 0, cover_ext=cover_ext, added=added(album["d"]), count=album["n"]))
    for i, song in enumerate(data["songs"]):
        album = albums[song["al"]]
        track = str(song["tr"]).zfill(2) + " " if song["tr"] else ""
        extension = song["f"]
        state = song["state"]
        tracks.append(dict(id=str(i), al=album["id"], dir=album["dir"],
                           file=f"{track}{name(song['t'])} [{i}].{extension}",
                           t=song["t"], ar=song["c"], ext=extension, n=song["tr"], disc=song["di"],
                           y=song["y"], dur=song["len"], added=album["added"],
                           size=song["len"] * song["br"] / 8 / 1024, bitrate=song["br"],
                           artists=song["a"], remixers=song["r"],
                           fav=song["fav"], state=state, pin=state == "pin", plays=song["plays"],
                           days=history.get(i, {}).get("days", 0), resume=history.get(i, {}).get("pos", 0)))
    manifest = dict(sources=[dict(id="src", name="Music server", root="Music server", kind="subsonic")],
                    albums=albums, artists=data["artists"], tracks=tracks, folders=folders,
                    order=[track["id"] for track in tracks], lists=data["lists"],
                    player=data["player"], waveforms=data["waveforms"], lyrics=data["lyrics"], recent=data["recent"])
    assert len(tracks) == len(data["songs"]) and len({t["id"] for t in tracks}) == len(tracks)
    (output / "reference.json").write_text(json.dumps(manifest, ensure_ascii=False), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.output.resolve()
    if (root / "reference.json").exists():
        parser.error("use a new fixture directory for a fresh export")
    root.parent.mkdir(parents=True, exist_ok=True)
    if subprocess.run(["git", "-C", root.parent, "rev-parse", "--is-inside-work-tree"],
                      capture_output=True).stdout.strip() == b"true":
        parser.error("export private fixtures outside Git worktrees")
    design = Path(os.environ["DESIGN"])
    result = subprocess.run(["node", "shot.mjs", "-", "v=phone&r=find&bare=1", "390", "844", "1", SNAPSHOT],
                            cwd=design, env=dict(os.environ, PROTO="proto-f"), capture_output=True, check=True, timeout=30)
    with tempfile.TemporaryDirectory(prefix="export-", dir=root.parent) as temp:
        staged = Path(temp) / "fixture"
        staged.mkdir(mode=0o700)
        export(json.loads(result.stdout), design / "proto-f/covers", staged)
        staged.rename(root)
    print(root)


if __name__ == "__main__":
    main()
