#!/usr/bin/env python3
"""End-to-end check of the Linux program on KDE's compositor, off the desktop.

  tools/linux-e2e.py [target/release/localwave] [--shots DIR]

A virtual kwin_wayland at 1.25 scale, a private session bus, temporary XDG directories and a silent audio
sink. The program is driven as a user's desktop would: a file-chooser portal answers "Add folder", AT-SPI presses
its controls, MPRIS moves playback, and KWin minimises and closes its window.
Needs kwin_wayland, kscreen-doctor, ffmpeg and python3-gobject.
"""
import argparse, os, pathlib, shutil, subprocess, sys, tempfile, threading, time
from gi.repository import Gio, GLib

PORTAL = "<node><interface name='org.freedesktop.portal.FileChooser'><method name='OpenFile'>" \
    "<arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='a{sv}' direction='in'/>" \
    "<arg type='o' direction='out'/></method></interface></node>"
MPRIS = "org.mpris.MediaPlayer2"
PLAYER = MPRIS + ".Player"
FORMATS = {"mp3": ["-c:a", "libmp3lame"], "flac": [], "m4a": ["-c:a", "aac"], "ogg": ["-c:a", "libvorbis"],
           "opus": ["-c:a", "libopus"]}
SECONDS = 8


def make_music(folder):
    folder.mkdir()
    cover = folder.parent / "cover.png"
    ffmpeg = ["ffmpeg", "-v", "error", "-y"]
    subprocess.run([*ffmpeg, "-f", "lavfi", "-i", "testsrc=s=300x300:d=1", "-frames:v", "1", cover], check=True)
    for track, (kind, codec) in enumerate(FORMATS.items(), 1):
        art = kind in ("mp3", "flac", "m4a")
        subprocess.run([
            *ffmpeg, "-f", "lavfi", "-i", f"sine=f={220 * track}:d={SECONDS}", *(["-i", cover] if art else []),
            "-map", "0:a", *(["-map", "1:v", "-c:v", "copy", "-disposition:v", "attached_pic"] if art else []), *codec,
            "-metadata", f"title=Tone {kind}", "-metadata", "artist=Test Artist", "-metadata", "album=Test Album",
            "-metadata", f"track={track}", folder / f"{track:02} {kind}.{kind}"], check=True)


def until(what, check, seconds=10.0):
    end = time.monotonic() + seconds
    while True:
        value = check()
        if value:
            return value
        assert time.monotonic() < end, f"timed out: {what}"
        time.sleep(0.05)


class Desktop:
    def __init__(self, root, program, shots):
        self.root, self.program, self.shots, self.app = root, program, shots, None
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION)
        self.music = root / "Music"
        loop = GLib.MainLoop.new(None, False)
        served = Gio.DBusNodeInfo.new_for_xml(PORTAL).interfaces[0]
        self.bus.register_object("/org/freedesktop/portal/desktop", served, self.choose, None, None)
        Gio.bus_own_name_on_connection(self.bus, "org.freedesktop.portal.Desktop", 0, None, None)
        threading.Thread(target=loop.run, daemon=True).start()
        environment = dict(os.environ, KWIN_SCREENSHOT_NO_PERMISSION_CHECKS="1")
        self.kwin = subprocess.Popen(
            ["kwin_wayland", "--virtual", "--width", "2000", "--height", "1250", "--no-lockscreen",
             "--no-global-shortcuts", "--socket", "lw-e2e"], env=environment, stdout=subprocess.DEVNULL,
            stderr=open(root / "kwin.log", "w"))
        until("KWin", lambda: self.owner("org.kde.KWin") and (root / "run/lw-e2e").exists())
        # KWin's virtual output ignores --scale.
        subprocess.run(["kscreen-doctor", "output.1.scale.1.25"], check=True, timeout=20, stdout=subprocess.DEVNULL,
                       env=dict(environment, WAYLAND_DISPLAY="lw-e2e", QT_QPA_PLATFORM="wayland"))

    def choose(self, bus, sender, path, interface, method, arguments, invocation):
        options = arguments.unpack()[2]
        assert options.get("directory"), options
        handle = f"/org/freedesktop/portal/desktop/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"
        invocation.return_value(GLib.Variant("(o)", (handle,)))
        chosen = {"uris": GLib.Variant("as", [self.music.as_uri()])}
        bus.emit_signal(sender, handle, "org.freedesktop.portal.Request", "Response", GLib.Variant("(ua{sv})", (0, chosen)))

    def call(self, name, path, interface, method, signature=None, *values):
        arguments = GLib.Variant(signature, values) if signature else None
        return self.bus.call_sync(name, path, interface, method, arguments, None, 0, 3000, None).unpack()

    def owner(self, name):
        return self.call("org.freedesktop.DBus", "/", "org.freedesktop.DBus", "NameHasOwner", "(s)", name)[0]

    def get(self, name, path, interface, property):
        return self.call(name, path, "org.freedesktop.DBus.Properties", "Get", "(ss)", interface, property)[0]

    # The program
    def start(self):
        before = set(self.names())
        environment = dict(os.environ, WAYLAND_DISPLAY="lw-e2e", LW_AUDIO_FAKESINK="1",
                           AT_SPI_BUS_ADDRESS=os.environ["DBUS_SESSION_BUS_ADDRESS"])
        self.app = subprocess.Popen([self.program], env=environment)
        self.tree = until("accessibility tree", lambda: next(filter(self.serves_tree, set(self.names()) - before), None))
        until("media controls", lambda: self.media_name() or self.app.poll() is not None)
        assert self.app.poll() is None, "the program ended at startup"

    def names(self):
        return self.call("org.freedesktop.DBus", "/", "org.freedesktop.DBus", "ListNames")[0]

    def serves_tree(self, name):
        try:
            return name.startswith(":") and self.get(name, "/org/a11y/atspi/accessible/root", "org.a11y.atspi.Accessible", "Name") == "LocalWave"
        except GLib.Error:
            return False

    def media_name(self):
        return next((name for name in self.names() if name.startswith(MPRIS)), None)

    def nodes(self, start="/org/a11y/atspi/accessible/root"):
        found, queue = [], [(self.tree, start)]
        while queue:
            name, path = queue.pop(0)
            try:
                found.append((self.get(name, path, "org.a11y.atspi.Accessible", "Name"), path))
                queue += self.call(name, path, "org.a11y.atspi.Accessible", "GetChildren")[0]
            except GLib.Error:
                pass  # a frame replaced the node meanwhile
        return found

    def find(self, label, inside=None):
        start = [self.find(inside)] if inside else []
        return next((path for name, path in self.nodes(*start) if name == label), None) if all(start) else None

    def shows(self, label):
        until(f"“{label}” on screen", lambda: self.find(label))

    def press(self, label, inside=None):
        def press_action():
            start = [self.find(inside)] if inside else []
            return all(start) and any(self.act(path) for name, path in self.nodes(*start) if name == label)
        until(f"press “{label}”", press_action)

    def act(self, path):
        try:
            action = "org.a11y.atspi.Action"
            return self.get(self.tree, path, action, "NActions") and self.call(self.tree, path, action, "DoAction", "(i)", 0)[0]
        except GLib.Error:
            return False

    # Its media controls
    def media(self, method, signature=None, *values):
        self.call(self.media_name(), "/org/mpris/MediaPlayer2", PLAYER, method, signature, *values)

    def state(self, property):
        return self.get(self.media_name(), "/org/mpris/MediaPlayer2", PLAYER, property)

    def title(self):
        return self.state("Metadata").get("xesam:title")

    def seconds(self):
        return self.state("Position") / 1e6

    # Its window
    def window(self, action):
        script = self.root / "window.js"
        script.write_text(f"for (const w of workspace.windowList()) if (w.caption === 'LocalWave') {{ {action} }}")
        name = f"lw{time.monotonic_ns()}"
        number = self.call("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", "loadScript", "(ss)", str(script), name)[0]
        self.call("org.kde.KWin", f"/Scripting/Script{number}", "org.kde.kwin.Script", "run")
        self.call("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", "unloadScript", "(s)", name)

    def close(self):
        self.window("w.closeWindow();")
        assert self.app.wait(10) == 0, f"exit code {self.app.returncode}"

    def screenshot(self, name):
        read, write = os.pipe()
        chunks = []
        reader = threading.Thread(target=lambda: chunks.extend(iter(lambda: os.read(read, 1 << 20), b"")))
        reader.start()
        fds = Gio.UnixFDList.new_from_array([write])
        reply = self.bus.call_with_unix_fd_list_sync(
            "org.kde.KWin", "/org/kde/KWin/ScreenShot2", "org.kde.KWin.ScreenShot2", "CaptureWorkspace",
            GLib.Variant("(a{sv}h)", ({"native-resolution": GLib.Variant("b", True)}, 0)), None, 0, 5000, fds, None)[0].unpack()[0]
        del fds
        reader.join()
        os.close(read)
        pixels = b"".join(chunks)
        if self.shots:
            size = f"{reply['stride'] // 4}x{reply['height']}"
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgr0", "-s", size, "-i", "-",
                            "-frames:v", "1", self.shots / f"{name}.png"], input=pixels, check=True)
        return pixels, reply["stride"], reply["height"]

    def light(self, name):
        pixels, stride, height = self.screenshot(name)
        middle = pixels[height // 2 * stride + stride // 2 :][:400]
        return sum(middle) / len(middle) > 128

    def welcome_painted(self):
        # Sample the center of the client area, clear of KWin decorations and the desktop.
        pixels, stride, height = self.screenshot("start")
        ink = paper = total = 0
        for y in range(height // 4, height * 3 // 4, 2):
            row = pixels[y * stride + stride * 3 // 8 : y * stride + stride * 5 // 8 : 4]
            ink += sum(value < 96 for value in row)
            paper += sum(value > 180 for value in row)
            total += len(row)
        return ink > 500 and paper > total * 0.8


def check(desktop):
    step = lambda text: print(f"ok  {text}", flush=True)
    playing = lambda title: lambda: desktop.state("PlaybackStatus") == "Playing" and desktop.title() == title

    desktop.start()
    until("Welcome ink paints without input", desktop.welcome_painted)
    step("Welcome paints on a fresh startup without input")
    desktop.press("Choose a folder")
    for kind in FORMATS:
        desktop.shows(f"Tone {kind}")
    step("the portal's folder is imported: " + ", ".join(FORMATS))

    desktop.press("Actions for Tone opus")
    desktop.shows("Show in file manager")
    assert not desktop.find("Share…"), "Linux has no share sheet"
    desktop.press("Play", "Song actions")
    until("playback", playing("Tone opus"))
    desktop.media("Seek", "(x)", 5_000_000)
    until("seek", lambda: desktop.seconds() >= 5, 1)
    step("plays, and seeks from the desktop's media controls")
    until("the next track", playing("Tone ogg"))
    until("its clock", lambda: 0.5 < desktop.seconds() < 3)
    step("the next track starts when one ends")

    desktop.window("w.minimized = true;")
    used = lambda: sum(map(int, open(f"/proc/{desktop.app.pid}/stat").read().rsplit(")", 1)[1].split()[11:13]))
    before = used()
    until("the next track while minimised", playing("Tone m4a"), SECONDS + 3)
    busy = (used() - before) / os.sysconf("SC_CLK_TCK") / SECONDS
    assert busy < 0.2, f"{busy:.0%} of a core while minimised"
    desktop.media("Next")
    until("Next while minimised", playing("Tone flac"))
    until("cover art for the desktop's controls", lambda: desktop.state("Metadata").get("mpris:artUrl"), 3)
    desktop.window("w.minimized = false;")
    step(f"keeps playing and answers media keys while minimised ({busy:.1%} of a core)")

    until("light appearance", lambda: desktop.light("light"))
    desktop.press("Search")
    desktop.press("Switch light / dark", "Search and commands")
    until("dark appearance", lambda: not desktop.light("dark"))
    desktop.media("Pause")
    until("pause", lambda: desktop.state("PlaybackStatus") == "Paused")
    title = desktop.title()
    queue = [name for name, _ in desktop.nodes() if name.startswith("Tone ")]
    desktop.close()
    step("the window's close button ends the program with code 0")

    desktop.start()
    until("the saved library and queue", lambda: [name for name, _ in desktop.nodes() if name.startswith("Tone ")] == queue)
    assert desktop.state("PlaybackStatus") == "Stopped", "a restored queue waits for Play"
    until("the saved appearance", lambda: not desktop.light("restored"))
    desktop.media("Play")
    until("restored playback", playing(title))
    step("a restart restores the library, current track, queue and appearance")
    desktop.press("Add music or server")
    desktop.press("A server…")
    desktop.shows("Server URL")
    desktop.light("server")
    desktop.press("Cancel")
    step("the sidebar opens the server form before Files was ever visited")
    desktop.close()
    step("closing while it plays also ends with code 0")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("program", nargs="?", default="target/release/localwave", type=pathlib.Path)
    parser.add_argument("--shots", type=pathlib.Path)
    parser.add_argument("--inside", type=pathlib.Path, help=argparse.SUPPRESS)
    options = parser.parse_args()
    if options.inside:
        desktop = Desktop(options.inside, options.program, options.shots)
        try:
            check(desktop)
        finally:
            for process in (desktop.app, desktop.kwin):
                if process and process.poll() is None:
                    process.kill()
        return
    root = pathlib.Path(tempfile.mkdtemp(prefix="lw-e2e-"))
    environment = {key: value for key, value in os.environ.items() if key not in ("DISPLAY", "WAYLAND_DISPLAY")}
    for key, name in (("RUNTIME_DIR", "run"), ("CONFIG_HOME", "config"), ("DATA_HOME", "data"), ("CACHE_HOME", "cache"),
                      ("STATE_HOME", "state")):
        (root / name).mkdir(mode=0o700)
        environment[f"XDG_{key}"] = str(root / name)
    try:
        make_music(root / "Music")
        arguments = [str(options.program.resolve()), "--inside", str(root)]
        if options.shots:
            options.shots.mkdir(parents=True, exist_ok=True)
            arguments += ["--shots", str(options.shots.resolve())]
        sys.exit(subprocess.run(["dbus-run-session", "--", sys.executable, __file__, *arguments], env=environment).returncode)
    finally:
        shutil.rmtree(root, ignore_errors=True)


main()
