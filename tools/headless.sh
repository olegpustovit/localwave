#!/bin/sh
# tools/headless.sh <command...>: run a command on its own Wayland compositor and session bus.
# Window tests then never open on the desktop, reach its portals or its media controls.
set -eu
command -v weston >/dev/null || { echo 'headless.sh: install weston to run the window tests' >&2; exit 1; }
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
weston --backend=headless --renderer=gl --width=1600 --height=1000 --scale="${LOCALWAVE_HEADLESS_SCALE:-1}" --idle-time=0 --no-config \
  --socket=localwave-test >"$XDG_RUNTIME_DIR/weston.log" 2>&1 &
weston=$!
trap 'kill "$weston" 2>/dev/null || :; wait "$weston" 2>/dev/null || :; rm -rf "$XDG_RUNTIME_DIR"' EXIT
trap 'exit 143' TERM
trap 'exit 130' INT
tries=0
until [ -S "$XDG_RUNTIME_DIR/localwave-test" ]; do
  tries=$((tries + 1))
  [ $tries -lt 50 ] || { cat "$XDG_RUNTIME_DIR/weston.log" >&2; exit 1; }
  sleep 0.1
done
unset DISPLAY
# Headless Weston stamps frames with CLOCK_MONOTONIC_RAW, but Mesa's FIFO mode schedules them by CLOCK_MONOTONIC. The two
# drift apart, and a frame is then held for that long. Mailbox sends no schedule; frame callbacks still pace the window.
export MESA_VK_WSI_PRESENT_MODE=mailbox
WAYLAND_DISPLAY=localwave-test LOCALWAVE_TEST_COMPOSITOR=1 dbus-run-session -- "$@"
