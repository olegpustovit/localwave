#!/usr/bin/env python3
"""Capture the app and approved prototype on the same logical canvas."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
from urllib.parse import parse_qsl, urlencode

from PIL import Image, ImageChops, ImageDraw
from parity_motion import PROTOTYPE_TRACKS, save_report

ROOT = Path(__file__).resolve().parent.parent
ROUTES = {
    "folders": {"r": "folders"}, "folder": {"r": "folders", "id": "src"},
    "favorites": {"r": "list", "id": "favorites"},
    "find-results": {"r": "find", "q": "cloud"},
    "commands": {"r": "albums", "ov": "search"},
    "shortcuts": {"r": "albums", "ov": "keys"},
    "onboarding": {"r": "albums", "ov": "start"},
    "privacy": {"r": "settings", "part": "privacy"},
    "add": {"r": "albums", "ov": "add"},
}
SAMPLES = (0, 30, 60, 90, 120, 180, 250, 400, 560)
DOM_LAYOUT = """
const candidates = document.querySelectorAll(
    'h1,h2,h3,h4,p,label,button,a,input,[role],[aria-label],.cut,.mono,.side-i>.n,.src,.tile,.row,.prow');
const result = [];
for (const el of candidates) {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height || r.right <= 0 || r.bottom <= 0 ||
        r.left >= innerWidth || r.top >= innerHeight ||
        el.closest('[aria-hidden=true]') || getComputedStyle(el).visibility !== 'visible') continue;
    const role = el.getAttribute('role');
    const inlineLink = el.matches('a.cut') && !el.matches('.prow');
    const box = !inlineLink && (el.matches('button,a,input,.src,.tile,.row,.prow') ||
        ['row','tab','button','group','switch','slider','img','dialog','listitem'].includes(role));
    const text = el.getAttribute('aria-label') || el.getAttribute('placeholder') ||
        (el.matches('.src,.tile,.row,.prow') ? el.querySelector('.hit,.title,.t15')?.innerText : '') ||
        (el.matches('.scope button,.chip') ? [...el.childNodes].find(n => n.nodeType === Node.TEXT_NODE)?.textContent.trim() : '') ||
        el.querySelector(':scope > .cut')?.innerText || el.innerText;
    if (!text?.trim() || text.length > 200) continue;
    result.push([box ? 'box' : 'text', text, r.x, r.y, r.width, r.height]);
}
return JSON.stringify(result);
"""


def capture_process(args, *, cwd, env, timeout):
    with subprocess.Popen(args, cwd=cwd, env=env, text=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, start_new_session=True) as child:
        try:
            stdout, stderr = child.communicate(timeout=timeout)
        except BaseException:
            try:
                os.killpg(child.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                child.communicate(timeout=3)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                child.communicate()
            raise
        return subprocess.CompletedProcess(args, child.returncode, stdout, stderr)


def app_crash(stderr):
    marker = "LOCALWAVE_PARITY_APP_STATUS="
    statuses = [line.removeprefix(marker) for line in stderr.splitlines() if line.startswith(marker)]
    if not statuses or not statuses[-1].isdigit():
        return None
    status = int(statuses[-1])
    if status == 101 and "panicked at" in stderr:
        return "panic"
    fatal = (signal.SIGABRT, signal.SIGBUS, signal.SIGFPE, signal.SIGILL,
             signal.SIGKILL, signal.SIGSEGV, signal.SIGSYS, signal.SIGTRAP)
    return next((sig.name for sig in fatal if status == 128 + sig), None)


def compare(app, prototype, output, size, stack=False):
    with Image.open(app) as a, Image.open(prototype) as p:
        if a.size != size or p.size != size:
            raise ValueError(f"Expected {size} pixels, got app {a.size} and prototype {p.size}")
        a, p = a.convert("RGB"), p.convert("RGB")
        pair = Image.new("RGB", (a.width, a.height + p.height) if stack else (a.width + p.width, a.height))
        pair.paste(a, (0, 0))
        pair.paste(p, (0, a.height) if stack else (a.width, 0))
        pair.save(output / "side-by-side.png")
        ImageChops.difference(a, p).save(output / "difference.png")


def layout_table(app_rows, prototype_rows, tolerance=1):
    def label(value):
        return " ".join(value.split()).casefold()

    def cell(value):
        return " ".join(value.split()).replace("|", "\\|")

    headings = ["| Type | Element | App x, y, w, h | Prototype x, y, w, h | Largest error (pt) |",
                "| --- | --- | --- | --- | ---: |"]
    prototype = {}
    for kind, text, *box in prototype_rows:
        candidates = prototype.setdefault((kind, label(text)), [])
        if box not in candidates:
            candidates.append(box)
    app_rows = sorted(app_rows, key=lambda row: (row[0], row[3], row[2]))
    app_groups = {}
    for i, (kind, text, *box) in enumerate(app_rows):
        app_groups.setdefault((kind, label(text)), []).append((i, box))
    paired = {}
    for key, app_boxes in app_groups.items():
        candidates = prototype.get(key, [])
        pairs = sorted((sum(abs(a - b) for a, b in zip(box, candidate)), i, j)
                       for i, box in app_boxes for j, candidate in enumerate(candidates))
        taken = set()
        for _, i, j in pairs:
            if i not in paired and j not in taken:
                paired[i] = candidates[j]
                taken.add(j)
        if taken:
            prototype[key] = [box for j, box in enumerate(candidates) if j not in taken]
    rows = []
    matched, mismatched = 0, 0
    coords = lambda box: ", ".join(f"{v:.2f}" for v in box)
    for i, (kind, text, *box) in enumerate(app_rows):
        closest = paired.get(i)
        if closest is None:
            rows.append(f"| {kind} | {cell(text)} | {coords(box)} | — | Unpaired |")
            continue
        error = max(abs(x - y) for x, y in zip(box, closest))
        matched += 1
        mismatched += error > tolerance
        grade = f"**{error:.2f}**" if error > tolerance else f"{error:.2f}"
        rows.append(f"| {kind} | {cell(text)} | {coords(box)} | {coords(closest)} | {grade} |")
    for (kind, text), candidates in prototype.items():
        for box in candidates:
            rows.append(f"| {kind} | {cell(text)} | — | {coords(box)} | Unpaired |")
    return "\n".join([f"{matched} paired labels. {mismatched} exceed {tolerance} pt.", "",
                      *headings, *rows, ""])


def montage(frames, output):
    args = ["magick", "montage"]
    for time, path in zip(SAMPLES, frames, strict=True):
        args.extend(["-label", f"{time} ms", str(path)])
    subprocess.run([*args, "-tile", "x1", "-geometry", "+8+8", "-background", "#999", output],
                   check=True, timeout=30)


def compact_strip(app, prototype, output):
    selected = (60, 120, 250)
    with Image.open(app) as a, Image.open(prototype) as p:
        if a.size != p.size or a.width % len(SAMPLES):
            raise ValueError(f"Unequal motion strips: {a.size} and {p.size}")
        pitch = a.width // len(SAMPLES)
        width = min(pitch, 566)
        height = round(a.height * width / pitch)
        header = 23
        compact = Image.new("RGB", (width * len(selected), (height + header) * 2), "#262626")
        labels = ImageDraw.Draw(compact)
        for side, image in enumerate((a, p)):
            for col, time in enumerate(selected):
                start = SAMPLES.index(time) * pitch
                frame = image.crop((start, 0, start + pitch, image.height))
                x, y = col * width, side * (height + header)
                labels.text((x + 8, y + 5), f"{('App', 'Prototype')[side]}  {time} ms", fill="white")
                compact.paste(frame.convert("RGB").resize((width, height), Image.Resampling.LANCZOS),
                              (x, y + header))
        compact.save(output, compress_level=2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("screen")
    parser.add_argument("size", help="width x height in points, e.g. 1440x900")
    parser.add_argument("theme", choices=("light", "dark"))
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--app", type=Path, default=ROOT / "target/debug/localwave")
    parser.add_argument("--state", default="", help="extra prototype hash parameters")
    fixtures = Path(os.environ["TF18"]) / "fixture"
    parser.add_argument("--fixture", type=Path, default=fixtures if fixtures.is_dir() else None)
    parser.add_argument("--bundled", action="store_true", help="use the app's bundled fixture")
    parser.add_argument("--layout", action="store_true", help="compare named accessibility and DOM boxes")
    parser.add_argument("--motion", type=Path, help="JSON with app events and the prototype action")
    args = parser.parse_args()
    try:
        width, height = (int(value) for value in args.size.split("x"))
        if not (320 <= width <= 1600 and 480 <= height <= 1000):
            raise ValueError
    except ValueError:
        parser.error("size must fit the private 1600x1000 point output (minimum 320x480)")
    design = Path(os.environ["DESIGN"])
    output = args.out.resolve()
    output.mkdir(parents=True, exist_ok=True)
    if subprocess.run(["git", "-C", output, "rev-parse", "--is-inside-work-tree"],
                      capture_output=True).stdout.strip() == b"true":
        parser.error("write private comparisons outside Git worktrees")
    app = output / "app.png"
    prototype = output / "prototype.png"
    motion = json.loads(args.motion.read_text()) if args.motion else None
    if motion and args.layout:
        parser.error("capture resting layout and motion separately")
    if motion:
        for name in ("app-motion.tsv", "motion-clock.tsv", "motion-layout.json", "motion-layout.md", "motion-movers.json", "compact.png", "worker-waits.tsv"):
            (output / name).unlink(missing_ok=True)
    mobile = width <= 620
    route = ROUTES.get(args.screen, {"r": args.screen})
    if args.screen in ("now", "queue"):
        route = {"r": "albums", **({"now": "1" if args.screen == "now" else "queue"}
                                   if mobile else {"panel": "queue"})}
    address = {"v": "phone" if mobile else "desktop", "theme": args.theme, "bare": "1", **route}
    if not args.bundled and args.fixture and args.screen in ("album", "artist"):
        address["id"] = "0"
    state = dict(parse_qsl(args.state))
    if args.screen == "list" and "id" not in state and args.fixture:
        lists = json.loads((args.fixture / "reference.json").read_text()).get("lists", [])
        if lists:
            address["id"] = lists[0]["id"]
    address.update(state)
    with tempfile.TemporaryDirectory(prefix="lw-parity-") as temporary:
        env = dict(os.environ, LW_AUDIO_FAKESINK="1", LOCALWAVE_HEADLESS_SCALE=str(args.scale),
                   LOCALWAVE_PARITY_SIZE=args.size, LOCALWAVE_PARITY_SCALE=str(args.scale),
                   LOCALWAVE_REFERENCE_CAPTURE=str(app), TMPDIR=temporary)
        for name in ("DATA", "CONFIG", "CACHE", "STATE"):
            directory = Path(temporary) / name.lower()
            directory.mkdir()
            env[f"XDG_{name}_HOME"] = str(directory)
        for key in ("LOCALWAVE_REFERENCE_MOBILE", "LOCALWAVE_REFERENCE_DARK", "FILM"):
            env.pop(key, None)
        env.pop("LOCALWAVE_PARITY_FIXTURE", None)
        if not args.bundled and args.fixture:
            env["LOCALWAVE_PARITY_FIXTURE"] = str(args.fixture.resolve(strict=True))
        for flag, key in {"SELECTION": "id", "POSITION": "t", "SONG": "song", "PANEL": "panel", "QUERY": "q",
                          "REDUCED": "reduced", "OFFLINE": "offline", "NOW": "now", "ABOUT": "about", "WIDE": "wide",
                          "ARTIST_SCOPE": "who", "ARTIST_PART": "part"}.items():
            name = f"LOCALWAVE_PARITY_{flag}"
            env.pop(name, None)
            if key in address:
                env[name] = address[key]
        if "ov.q" in address:
            env["LOCALWAVE_PARITY_QUERY"] = address["ov.q"]
        env.pop("LOCALWAVE_PARITY_EVENTS", None)
        env.pop("LOCALWAVE_PARITY_STARTUP", None)
        setup = ""
        if address.get("reduced") == "1":
            setup += 'LW.set.still = true; document.documentElement.setAttribute("data-still", "");\n'
        if address.get("offline") == "1":
            setup += '''const offline = document.createElement('button'); offline.hidden = true;
offline.dataset.act = 'set'; offline.dataset.arg = 'off'; document.querySelector('.win,.ph').append(offline);
offline.click(); offline.remove();\n'''
        script = setup + (DOM_LAYOUT if args.layout else "")
        if motion:
            events = Path(temporary) / "events.json"
            events.write_text(json.dumps(motion["app"]), encoding="utf-8")
            env["LOCALWAVE_PARITY_EVENTS"] = str(events)
            if motion.get("startup"):
                env["LOCALWAVE_PARITY_STARTUP"] = "1"
            env["FILM"] = ",".join(map(str, SAMPLES))
            prototype = output / "prototype-strip.png"
            script = setup + motion.get("prepare", "") + "\n" + """
for (const a of document.getAnimations()) if (Number.isFinite(a.effect?.getComputedTiming().endTime)) a.finish();
await new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok)));
""" + "await (async () => {\n" + motion["prototype"] + "\n})();\n"
            script += "const samples = " + json.dumps(SAMPLES) + ";\n"
            script += "const movers = " + json.dumps(motion.get("movers", [])) + ";\n" + PROTOTYPE_TRACKS
        if mobile:
            env["LOCALWAVE_REFERENCE_MOBILE"] = "1"
        if args.theme == "dark":
            env["LOCALWAVE_REFERENCE_DARK"] = "1"
        capture = capture_process(["tools/headless.sh", "sh", "-c",
                                  'export AT_SPI_BUS_ADDRESS="$DBUS_SESSION_BUS_ADDRESS"; "$@"; result=$?; '
                                  'printf "LOCALWAVE_PARITY_APP_STATUS=%s\\n" "$result" >&2; exit "$result"', "sh",
                                  args.app.resolve(), "--reference-screen", args.screen],
                                 cwd=ROOT, env=env, timeout=55)
        if crash := app_crash(capture.stderr):
            parser.exit(1, capture.stdout + capture.stderr + f"LOCALWAVE_PARITY_CRASH={crash}\n")
        if capture.returncode or "LOCALWAVE_REFERENCE_CAPTURED=" not in capture.stdout:
            parser.exit(1, capture.stdout + capture.stderr + f"App capture incomplete (status {capture.returncode}).\n")
        browser = capture_process(["node", "shot.mjs", str(prototype), urlencode(address), str(width), str(height),
                                   str(args.scale), script], cwd=design, env=dict(env, PROTO="proto-f"), timeout=30)
        if browser.returncode:
            parser.exit(1, browser.stdout + browser.stderr + "Prototype did not complete its capture.\n")
    if motion:
        app = output / "app-strip.png"
        frames = [output / f"app-{t:03}.png" for t in SAMPLES]
        app_poses = set()
        for frame in frames:
            with Image.open(frame) as image:
                if image.size != (width * args.scale, height * args.scale):
                    raise ValueError(f"Unexpected reference frame size {image.size} in {frame.name}")
                app_poses.add(hashlib.blake2b(image.tobytes()).hexdigest())
        montage(frames, app)
        with Image.open(app) as image:
            compare(app, prototype, output, image.size, stack=True)
        compact_strip(app, prototype, output / "compact.png")
        with Image.open(prototype) as image:
            w, h = width * args.scale, height * args.scale
            pitch = w + 16  # The same +8+8 montage border on each frame in shot.mjs.
            if image.width != pitch * len(SAMPLES):
                raise ValueError(f"Unexpected montage width {image.width}")
            prototype_poses = {hashlib.blake2b(image.crop((x + 8, 8, x + 8 + w, h + 8)).tobytes()).hexdigest()
                               for x in range(0, image.width, pitch)}
        (output / "motion-result.json").write_text(json.dumps({
            "samples_ms": SAMPLES, "distinct_app_frames": len(app_poses),
            "distinct_prototype_frames": len(prototype_poses),
        }), encoding="utf-8")
        measured = json.loads(browser.stdout)
        save_report(output, measured["poses"], motion.get("movers", []), (width, height))
        for frame in frames:
            frame.unlink()
    else:
        compare(app, prototype, output, (width * args.scale, height * args.scale))
    if args.layout:
        app_rows = []
        for row in (output / "app-layout.tsv").read_text().splitlines():
            role, x, y, w, h, text = row.split("\t", 5)
            # pxui accessibility Role::Label, Heading, Paragraph, Cell and ColumnHeader.
            kind = "text" if int(role) in (5, 6, 7, 25, 26) else "box"
            app_rows.append((kind, text, *map(float, (x, y, w, h))))
        if not app_rows:
            parser.exit(1, "The app did not publish any visible accessibility nodes.\n")
        prototype_rows = json.loads(browser.stdout)
        (output / "prototype-layout.json").write_text(json.dumps(prototype_rows), encoding="utf-8")
        (output / "layout.md").write_text(layout_table(app_rows, prototype_rows), encoding="utf-8")
    if motion:
        errors = [f"Prototype reached {m['actual']}, expected {m['expected']}." for m in measured["routeMismatches"]]
        if "expect" in motion or "before_route" in motion:
            clock = [line.split("\t") for line in (output / "motion-clock.tsv").read_text().splitlines()[1:]]

            def route_is(fields, want):
                route, title = want
                return len(fields) >= 5 and fields[3].partition("(")[0] == route and (not title or fields[4] == title)

            if "expect" in motion and not route_is(clock[-1], motion["expect"]):
                errors.append(f"App ended on {clock[-1][3:]}, expected {motion['expect']}.")
            if "before_route" in motion and not any(float(row[1]) < 0 and route_is(row, motion["before_route"]) for row in clock):
                errors.append(f"App preparation did not reach {motion['before_route']}.")
        if errors:
            parser.exit(1, "\n".join([*errors, f"See {output}.", ""]))
    print(output)


def terminate(_signal, _frame):
    raise SystemExit(143)


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, terminate)
    main()
