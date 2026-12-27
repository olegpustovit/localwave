"""Compare only the moving parts identified by the case."""

import json

PROTOTYPE_TRACKS = """
const nextPaint = () => new Promise(ok => requestAnimationFrame(() => requestAnimationFrame(ok)));
await nextPaint();
const textOf = el => (el?.getAttribute('aria-label') || el?.textContent || '').replace(/\\s+/g, ' ').trim();
const measure = (el, prefix) => {
    if (!el?.isConnected) return null;
    let r = el.getBoundingClientRect();
    if (prefix) {
        const node = el.firstChild;
        if (node?.nodeType !== Node.TEXT_NODE || !node.data.startsWith(prefix)) return null;
        const range = document.createRange();
        range.setStart(node, 0); range.setEnd(node, prefix.length);
        r = range.getBoundingClientRect();
    }
    if (!r.width || !r.height) return null;
    let alpha = 1;
    for (let e = el; e; e = e.parentElement) {
        const style = getComputedStyle(e);
        if (style.visibility === 'hidden' || style.display === 'none') return null;
        alpha *= Number(style.opacity);
    }
    return [r.x, r.y, r.width, r.height, alpha];
};
const poses = {};
for (const t of samples) {
    for (const a of document.getAnimations()) { a.pause(); a.currentTime = t; }
    await nextPaint();
    poses[t] = {};
    for (const {name, selector, text, text_from, prefix, track} of movers) {
        const scene = track && LW.motion.scenes[track[0]];
        const inTrack = scene?.tracks.find(e => e.name === track[1])?.els.filter(el => el.isConnected) || [];
        const inPage = selector ? [...document.querySelectorAll(selector)].filter(el =>
            !el.closest('.was,[hidden]') && (!text || textOf(text_from ? el.querySelector(text_from) : el) === text) &&
            (!prefix || textOf(el).startsWith(prefix + ' · '))) : [];
        const chosen = inTrack.length === 1 ? inTrack[0] : inPage.length === 1 ? inPage[0] : null;
        poses[t][name] = measure(chosen, prefix);
    }
}
return JSON.stringify({poses, routeMismatches: window.parityRouteMismatches || []});
"""


def read_app(path):
    frames = {}
    for line in path.read_text().splitlines():
        ms, identity, alpha, role, x, y, w, h, label, *parents = line.split("\t")
        frame = frames.setdefault(ms, {})
        node = (int(role), label, (float(x), float(y), float(w), float(h)),
                None if alpha == "-" else float(alpha), parents)
        frame[identity] = node if identity not in frame or frame[identity] == node else None
    return frames


def app_node(frame, mover):
    def measured(node):
        return node is not None and node[2][2] > 0 and node[2][3] > 0

    def settled(node):
        role, label, box, alpha, parents = node
        # A landed title uses an allocated layout box, while the flying title uses the rendered copy.
        if mover.get("landing") == "landed-title":
            box = (*box[:2], None, None)
        return role, label, box, alpha, parents

    if mover.get("pose") and measured(pose := frame.get("pose:" + mover["pose"])):
        return pose
    if mover.get("landing") and measured(pose := frame.get("pose:" + mover["landing"])):
        return settled(pose)
    for role, name in mover.get("app", ()):
        parents = mover.get("within", ())
        matches = [node for node in frame.values() if measured(node) and node[0] == role and node[1] == name
                   and all(parent in node[4] for parent in parents)
                   and not any(parent in node[4] for parent in mover.get("outside", ()))]
        if matches:
            return settled(matches[0]) if len(matches) == 1 else None
    return None


def compare_motion(app, prototype, movers, viewport=None):
    rows = []
    for ms, measured in prototype.items():
        for mover in movers:
            name = mover["name"]
            app_sample = app_node(app.get(ms, {}), mover)
            b = measured.get(name)
            if b and viewport and mover.get("visible"):
                x, y, w, h, _ = b
                if x + w <= 0 or y + h <= 0 or x >= viewport[0] or y >= viewport[1]:
                    b = None
            a = app_sample[2] if app_sample else None
            aa = app_sample[3] if app_sample else None
            ba = b[4] if b else None
            box = b[:4] if b else None
            if mover.get("line_center"):
                # The editor exposes its text line in pxui and its full input in the browser.
                a = (a[0], a[1] + a[3] / 2, None, None) if a is not None else None
                box = (box[0], box[1] + box[3] / 2, None, None) if box is not None else None
            delta = (max((abs(x - y) for x, y in zip(a, box, strict=True) if x is not None), default=None)
                     if a is not None and box is not None else None)
            rows.append((ms, name, mover.get("entity", name), a, box, aa, ba, delta))
    return rows


def presence(rows):
    app_first, prototype_first = {}, {}
    for ms, name, _, a, b, _, _, _ in rows:
        if a is not None:
            app_first.setdefault(name, int(ms))
        if b is not None:
            prototype_first.setdefault(name, int(ms))
    statuses = []
    for ms, name, _, a, b, _, _, _ in rows:
        status = ""
        if a is None and b is not None:
            status = "late in app" if app_first.get(name, -1) > int(ms) else "missing in app"
        if b is None and a is not None:
            status = "early in app" if prototype_first.get(name, -1) > int(ms) else "app only"
        statuses.append(status)
    return statuses


def motion_table(cases):
    def coords(box):
        return ", ".join("—" if v is None else f"{v:.1f}" for v in box) if box is not None else "—"

    def text(value):
        return " ".join(str(value).split()).replace("|", "\\|")

    def opacity(value):
        return f"{value:.0%}" if value is not None else "—"

    lines = ["Only the moving parts named by the case are compared. Coordinates are in points. Flags use an x, y, width or height difference above 4 pt, or opacity above 10 percentage points. A dash means no comparable measurement. The settled title box supplies its position after the moving copy is gone. App opacity measures the authored view where available.", "",
             "| Case | ms | Part | App x, y, w, h | Prototype x, y, w, h | App opacity | Prototype opacity | Δ pt | Δ opacity | Presence |",
             "| --- | ---: | --- | --- | --- | ---: | ---: | ---: | ---: | --- |"]
    for case, rows in cases:
        for (ms, key, label, a, b, aa, ba, error), only in zip(rows, presence(rows), strict=True):
            alpha = None if aa is None or ba is None else abs(aa - ba)
            geom = "—" if error is None else f"**{error:.1f}**" if error > 4 else f"{error:.1f}"
            fade = "—" if alpha is None else f"**{100 * alpha:.1f}**" if alpha > 0.1 + 1e-6 else f"{100 * alpha:.1f}"
            part = key if key == label else f"{key} ({label})"
            lines.append(f"| {text(case)} | {ms} | {text(part)} | {coords(a)} | {coords(b)} | {opacity(aa)} | {opacity(ba)} | {geom} | {fade} | {only} |")
    return "\n".join(lines) + "\n"


def save_report(output, prototype, movers, viewport=None):
    native = output / "app-motion.tsv"
    if not native.is_file() or not movers:
        return
    (output / "motion-movers.json").write_text(json.dumps(movers, indent=2), encoding="utf-8")
    (output / "prototype-motion.json").write_text(json.dumps(prototype), encoding="utf-8")
    rows = compare_motion(read_app(native), prototype, movers, viewport)
    (output / "motion-layout.json").write_text(json.dumps(rows), encoding="utf-8")
    (output / "motion-layout.md").write_text(motion_table([(output.name, rows)]), encoding="utf-8")
