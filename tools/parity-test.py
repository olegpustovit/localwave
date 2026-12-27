#!/usr/bin/env python3
"""Check geometry matching without a compositor or fixture."""

import os
from pathlib import Path
from runpy import run_path
import subprocess
import sys
import tempfile

from parity import capture_process, layout_table
from parity_motion import compare_motion, motion_table

app = [("box", "Songs", 232, 32, 888, 796),
       ("box", "Songs", 10, 230.8, 211, 32),
       ("text", "Songs", 264, 60, 824, 34)]
prototype = [("box", "Songs", 10, 231.8, 211, 32),
             ("text", "Songs", 264, 60, 824, 40.8)]
report = layout_table(app, prototype)
assert report.startswith("2 paired labels. 1 exceed 1 pt.")
assert "Songs | 232.00, 32.00, 888.00, 796.00 | — | Unpaired" in report
assert "Songs | 10.00, 230.80, 211.00, 32.00 | 10.00, 231.80, 211.00, 32.00 | 1.00" in report

movers = [{"name": "row text", "app": [(5, "Song")]}]
app = {"60": {"1": (9, "Song", (0, 170, 390, 40), None, []),
              "2": (5, "Song", (16, 200, 80, 20), 0.4, []),
              "3": (5, "Another title", (16, 194, 80, 20), 0.7, [])}}
prototype = {"60": {"row text": [16, 194, 80, 20, 0.7]}}
rows = compare_motion(app, prototype, movers)
report = motion_table([("select-row", rows)])
assert "16.0, 200.0, 80.0, 20.0" in report and "**6.0** | **30.0**" in report

# The same named case agrees with itself. Moving the prototype without changing its identity gives 5 pt.
identical = {"60": {"row text": [16, 200, 80, 20, 0.4]}}
assert compare_motion(app, identical, movers)[0][-1] == 0
identical["60"]["row text"][0] += 5
assert compare_motion(app, identical, movers)[0][-1] == 5
app["60"]["4"] = (5, "Song", (21, 200, 80, 20), 0.4, [])
assert compare_motion(app, identical, movers)[0][-1] is None

# Interrupted cases time their handoffs from the event that changes the route.
namespace = run_path(str(Path(__file__).with_name("parity-cases.py")))
make_artist_cases = namespace["artist_cases"]
for theme, target in (("light", "Dark"), ("dark", "Light")):
    shell = namespace["shell_cases"](theme)
    for size in ("1440x900", "390x844"):
        assert shell["theme-switch"][size][2]["app"][-1]["label"] == f"Use {target.lower()} appearance"
        for name in ("source-menu-close", "list-dialog-close", "add-music-close", "shortcuts-close"):
            replay = shell[name][size][2]
            assert min(event["ms"] for event in replay["app"]) < -850
            assert any(event["ms"] == 0 for event in replay["app"])
            assert "await settle();" in replay["prepare"]
        if size == "390x844":
            privacy = shell["privacy-page"][size][2]
            assert privacy["app"][-1]["label"] == "About & Privacy"
            assert any(e["kind"] == "touch-move" and e["ms"] < -900 for e in privacy["app"])
        close = shell["source-remove-close"][size][2]
        assert close["app"][-1]["label"] == "Cancel"
        assert any(e["ms"] == -900 and e["label"] == "Remove source" for e in close["app"])
playlist = {"name": "Evening & piano", "id": "mock/2"}
for touch in (False, True):
    screen, state, replay = namespace["list_dialog"](playlist, touch)
    assert (screen, state) == ("list", "id=mock%2F2")
    origin, _, undo = namespace["list_dialog"](playlist, touch, undo=True)
    assert origin == ("lists" if touch else "albums")
    assert "dialog[open] button" in undo["prepare"]
    if not touch:
        assert replay["app"][0]["label"] == playlist["name"]
        assert state in replay["prepare"]
probe, = namespace["case_movers"]("list-navigation", True, {"lists": [playlist]})
assert probe["text"] == playlist["name"] and (5, playlist["name"]) in probe["app"]
steps, _ = namespace["swipe"](4, 390, 240, 2)
assert steps[-2]["kind"] == "touch-move" and steps[-2]["x"] == steps[-1]["x"] == 244
edge, script = namespace["swipe"](4, 390, 240, 2, lead=4)
assert edge[1] == dict(ms=-116, kind="touch-move", x=8, y=390)
assert edge[2:] == steps[1:] and script == "await swipe(4, 390, 240, 2, 4, false);"
desktop_add = namespace["case_movers"]("add-music", False)[0]
phone_add = namespace["case_movers"]("add-music", True)[0]
assert desktop_add["track"] == ("over", "plate")
assert phone_add["track"] == ("over", "sheet") and phone_add["visible"]
queue = dict(player={"queue": ["0", "1", "2", "3"], "i": 1},
             tracks=[dict(id=str(i), t=f"Track {i}") for i in range(4)])
queue_movers = namespace["case_movers"]("drag-queue", True, queue)
assert [m["app"] for m in queue_movers] == [((20, "Track 2"),), ((20, "Track 3"),)]
assert all(m["text"] == m["entity"] and m["text_from"] == ".q b" for m in queue_movers)
removed = namespace["case_movers"]("queue-remove", True, queue)[0]
assert removed["track"] == ("queue", "gone") and removed["entity"] == "Track 2"
assert "fence" not in namespace["CASES"]["lyrics-tools"]["1440x900"][2]["app"][-1]
assert "LW.overlay.open('start')" in namespace["first_start"]()[2]["prototype"]
fixture = {
    "artists": [{"n": "Example Large"}, {"n": "Example Small"}],
    "albums": [dict(id=str(i), t=f"Album {i}", cover=True, artists=[artist]) for i, artist in enumerate((0, 0, 1))],
    "tracks": [{"id": "0", "artists": [0], "remixers": []}, {"id": "1", "artists": [1], "remixers": []}],
}
cases = make_artist_cases(fixture, ["Example Large"])
for size in ("1440x900", "390x844"):
    for suffix in ("back", "reopen"):
        replay = cases[f"artist-tow-list-interrupt-{suffix}"][size][2]
        steps = replay["app"]
        switches = [e["ms"] for e in steps if e["kind"] in ("up", "touch-end") or e.get("key") == "[" and e["kind"] == "key-down"]
        assert switches[-1] - switches[-2] == 130
        assert "a.currentTime = 130" in replay["prototype"]
assert isinstance(cases["artist-tow-songs"]["390x844"], str)
assert isinstance(cases["artist-tow-songs"]["390x844"], namespace["NotComparable"])
for origin, query in (("search", "Example Large"), ("search-small", "Example Small")):
    for suffix in ("", "-back-key", "-back-button", "-back-swipe", "-interrupt-back", "-interrupt-reopen"):
        name = f"artist-tow-{origin}{suffix}"
        prepare = cases[name]["390x844"][2]["prepare"]
        assert prepare.index('LW.go("albums"') < prepare.index(f'LW.go("find", {{q: "{query}"}}')
        if suffix != "-back-swipe":
            assert 'LW.go("albums"' not in cases[name]["1440x900"][2]["prepare"]
    swipe = cases[f"artist-tow-{origin}-back-swipe"]["390x844"][2]
    assert "await swipe(4, 390, 240, 2, 4, true);" in swipe["prototype"]
search_return = cases["artist-tow-search-back-key"]["390x844"][2]["movers"]
assert all(part['track'] and part['selector'] is None for part in search_return[:2])
assert all('.s-lead' in part['selector'] and part['pose'] is None for part in search_return[2:])
byline = cases["artist-tow-album-back-swipe"]["390x844"][2]["movers"][1]
assert byline["app"] == ((8, "Example Large"),) and " .by a" in byline["selector"]


# A timed-out program and its pipe-owning child are both cleaned up.
with tempfile.TemporaryDirectory() as temporary:
    args = [sys.executable, "-c", "import subprocess,sys,time; subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(20)']); time.sleep(20)"]
    try:
        capture_process(args, cwd=temporary, env=os.environ, timeout=0.2)
    except subprocess.TimeoutExpired:
        pass
    else:
        raise AssertionError("capture deadline ignored")

from parity_status import Status, maxima, worker_wait

with tempfile.TemporaryDirectory() as temporary:
    directory = Path(temporary)
    (directory / "motion-movers.json").write_text('[]')
    (directory / "motion-layout.json").write_text('[ ["0", "title", "X", [0,2,70,20], [5,3,68,24], 0.3,0.5,5] ]')
    (directory / "worker-waits.tsv").write_text("kind\tscript_ms\twait_ms\toutcome\nplayback\t0\t25.0\tready\n")
    assert maxima(directory)[0] == [(5, "title", 0), (4, "title", 0), (20, "title", 0)]
    assert worker_wait(directory) == 25
    status = Status(directory, "1234567")
    status.record("motion-example-390x844-light", "captured", directory, date="2026-12-27")
    report = (directory / "PARITY-STATUS.md").read_text()
    assert "| **title, 0 ms, 5.0** | title, 0 ms, 4.0 | **title, 0 ms, 20.0** | 25.0 | 2026-12-27 | 1234567 |" in report

steps, _ = namespace["pointer"]("Play", ".play")
assert steps[-2]["ms"] == -1 and steps[-1]["ms"] == 0

app_crash = run_path(str(Path(__file__).with_name("parity.py")))["app_crash"]
assert app_crash("Segmentation fault\nLOCALWAVE_PARITY_APP_STATUS=139\n") == "SIGSEGV"
assert app_crash("thread 'main' panicked at x\nLOCALWAVE_PARITY_APP_STATUS=101\n") == "panic"
assert app_crash("compositor crashed before the app was launched") is None
assert app_crash("Reference lyrics worker timed out\nLOCALWAVE_PARITY_APP_STATUS=1\n") is None

landed = {"560": {"pose:landed-title": (0, "title", (2.0, 3.0, 173.0, 24.0), 1.0, [])}}
rows = compare_motion(landed, {"560": {"title": [4.0, 3.0, 56.0, 20.0, 1.0]}},
                      [{"name": "title", "pose": "title", "landing": "landed-title"}])
assert rows[0][3] == (2.0, 3.0, None, None) and rows[0][-1] == 2.0
landing = dict(name="title", pose="title", landing="landed-title", app=[(5, "Song")], within=["Song"])
native_rows = {"pose:landed-title": (0, "title", (0, 0, 0, 0), 1.0, []),
               "unrelated": (5, "Song", (0, 0, 24, 16), None, [])}
prototype = {"560": {"title": [4, 3, 56, 20, 1.0]}}
assert compare_motion({"560": native_rows}, prototype, [landing])[0][3] is None
native_rows["row"] = (5, "Song", (2, 3, 173, 24), None, ["Song"])
settled = compare_motion({"560": native_rows}, prototype, [landing])[0]
assert settled[3] == (2, 3, None, None) and settled[-1] == 2

row_node = {"60": {"1": (5, "Song", (12, 30, 70, 20), None, [])}}
row_mover = [{"name": "row", "app": [(5, "Song")], "visible": True}]
rows = compare_motion(row_node, {"60": {"row": [12, 950, 70, 20, 1]}}, row_mover, (1440, 900))
assert rows[0][4] is None and rows[0][-1] is None
field = [{"name": "editor", "app": [(5, "Song")], "line_center": True}]
rows = compare_motion(row_node, {"60": {"editor": [12, 20, 200, 40, 1]}}, field)
assert rows[0][3] == rows[0][4] == (12, 40, None, None) and rows[0][-1] == 0
