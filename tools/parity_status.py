"""Update the shared list of the largest measured differences for each replay."""

from datetime import datetime
import json
from os.path import relpath
from urllib.parse import quote

from parity_motion import presence


def maxima(directory):
    motion = directory / "motion-layout.json"
    if not motion.is_file() or not (directory / "motion-movers.json").is_file():
        return [None, None, None], [], None
    rows = json.loads(motion.read_text())
    place, size, fade = [], [], []
    for ms, part, _, a, b, aa, ba, _ in rows:
        if a is not None and b is not None:
            for result, start in ((place, 0), (size, 2)):
                delta = [abs(x - y) for x, y in zip(a[start:start + 2], b[start:start + 2], strict=True)
                         if x is not None]
                if delta:
                    result.append((max(delta), part, int(ms)))
        if aa is not None and ba is not None:
            fade.append((abs(aa - ba) * 100, part, int(ms)))
    strongest = [max(group, key=lambda row: row[0], default=None) for group in (place, size, fade)]
    missing = {}
    for (ms, part, *_), only in zip(rows, presence(rows), strict=True):
        if only:
            missing.setdefault((part, only), ms)
    notes = [f"{part} {only} at {ms} ms" for (part, only), ms in missing.items()]
    return strongest, notes, motion.with_suffix(".md")


def worker_wait(directory):
    wait = directory / "worker-waits.tsv"
    if not wait.is_file():
        return None
    steps = wait.read_text().splitlines()[1:]
    return sum(float(row.split("\t")[2]) for row in steps) if steps else None


class Status:
    def __init__(self, tf18, commit):
        self.tf18 = tf18
        self.commit = commit
        self.ledger = tf18 / "PARITY-STATUS.json"
        self.rows = json.loads(self.ledger.read_text()) if self.ledger.is_file() else {}

    def record(self, name, result, directory, *, reduced=False, date=None):
        values, notes, chart = maxima(directory)
        if result.startswith(("failed", "CRASH")):
            values = [None, None, None]
            if result.startswith("CRASH"):
                notes, chart = [], None
        if notes:
            result += ". " + ", ".join(notes)
        case, width, theme = name.rsplit("-", 2)
        if case == "motion-next-song":
            result += " Deliberate difference: Next starts playback from pause in LocalWave."
        if reduced:
            case += " (reduced)"
        date = date or datetime.now().astimezone().date().isoformat()
        report = chart or directory / "capture.log"
        link = quote(relpath(report, self.tf18)) if report.is_file() else ""
        wait = worker_wait(directory)
        key = f"{case}/{width}/{theme}"
        previous = self.rows.get(key)
        if previous and not chart and not result.startswith("CRASH") and any(v is not None for v in previous[3:6]):
            previous[9] = f"{result}. The numbers are from the earlier capture." + (
                f" The latest worker wait was {wait:.1f} ms." if wait is not None else ""
            )
        else:
            self.rows[key] = [case, width, theme, *values, wait, date, self.commit, result, link]
        self.write()

    def write(self):
        temporary = self.ledger.with_suffix(".json.tmp")
        temporary.write_text(json.dumps(self.rows, ensure_ascii=False, indent=2) + "\n")
        temporary.replace(self.ledger)
        lines = ["# TF18 parity status", "", "Each row shows the largest paired x or y difference, width or height difference, and opacity difference across its available samples. Units are points and percentage points. Worker wait is real time spent on all fences while the app animation clock was frozen. A dash means no measurement. The date and revision identify the capture behind the measurements. Every maximum names its part and sample time. Older replays with a release at +1 ms, unknown provenance, or inferred pairs are excluded.", "",
                 "| Case | Width × height | Theme | Place Δ (pt) | Size Δ (pt) | Opacity Δ (pp) | Worker wait (ms) | Date | Commit | Result |",
                 "| --- | --- | --- | ---: | ---: | ---: | ---: | --- | --- | --- |"]
        for case, width, theme, place, size, fade, wait, date, commit, result, link in sorted(self.rows.values()):
            def number(value):
                return "—" if value is None else f"{value:.1f}"
            def measurement(value, tolerance):
                if value is None:
                    return "—"
                delta, part, ms = value
                text = f"{part}, {ms} ms, {delta:.1f}"
                return f"**{text}**" if delta > tolerance + 1e-6 else text

            result = result.replace("|", "\\|")
            if link:
                result = f"[{result}]({link})"
            lines.append(f"| {case} | {width} | {theme} | {measurement(place, 4)} | {measurement(size, 4)} | {measurement(fade, 10)} | {number(wait)} | {date} | {commit} | {result} |")
        destination = self.tf18 / "PARITY-STATUS.md"
        temporary = destination.with_suffix(".tmp")
        temporary.write_text("\n".join(lines) + "\n")
        temporary.replace(destination)
