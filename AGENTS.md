# Development guide

## Build and test

Read [README.md](README.md) for setup. Rust: `make build`, `make bundle`, `make check`;
`make performance` verifies signed release workloads.
`make sign` / `make notarize` (Developer ID) and `tools/migration-check.sh` (Swift-container copy check) cover phase S. `make ios-build` / `make ios-run` build
and run the full Rust iOS app. On Linux `make build`, `make install` and `make check` need no SDL or root, and
`tools/linux-e2e.py` drives the built program on a virtual KWin. Use focused `cargo t -p <crate> [filter]` while iterating.
The runner enforces 5 seconds per case and 60 seconds per run; never raise deadlines to hide failures.
Reuse shared `target/`, static SDL under `target/sdl` and the same `pxui/tools/cc-stack.sh`
linker in both workspaces. Keep the default executable stack and `PXUI_CONSUMER_DEFAULT_STACK=1`.

The project is Rust only; the former Swift app is archived on the `swift` branch.

| Loop | Command | Warm wall budget |
| --- | --- | --- |
| Rust | `cargo t -p lw_sqlite -p lw_core -p lw_apple_sys -p lw_ui -p lw_bin` | 60 s/run, 5 s/case |

Unit tests use injected clocks or short-deadline polling, no sleeps/network, and shared fixtures.
A case exceeding one second needs a reason comment or belongs in UI verification. Fix or move
slow cases before merging. Run verification directly on the owner's hosts, not on Actions
runners. Use the same reviewed revision on both, with `git submodule update --init pxui`.

### macOS (Xcode, pinned Rust, CMake, pkg-config, Python 3.11+ as python3)

Run in Bash from the root. `make check` includes the offline iOS tests and the pxui remote check.
`make bundle` here is ad-hoc only. Reserve Developer ID signing, notarization with a keychain
`NOTARY_PROFILE`, and any uploads for an explicitly authorized release; verification publishes nothing.

```bash
set -e
cargo fmt -p lw_sqlite -p lw_core -p lw_apple_sys -p lw_ui -p lw_bin --check
CODESIGN_IDENTITY=- make bundle
make check
cargo clippy --locked -p lw_sqlite -p lw_core -p lw_apple_sys -p lw_ui -p lw_bin --all-targets --features lw_apple_sys/interop-test -- -D warnings

# Check the pinned framework with the same static SDL, without opening Metal windows.
export CARGO_TARGET_DIR="$PWD/target" PKG_CONFIG="$PWD/tools/pkg-config-static.sh"
export PKG_CONFIG_PATH="$PWD/target/sdl/lib/pkgconfig" PXUI_CONSUMER_DEFAULT_STACK=1
cd pxui
cargo t -p pxui_render partial_equals_full_mock
cases=$(cargo t -p pxui_host --list | sed -n '/^pxui_host::window_/d; s/^pxui_host::\(.*\): test$/\1/p')
test -n "$cases"
for name in $cases; do cargo t -p pxui_host "$name"; done
cargo t -p pxui
for gate in shape deps tiers records abi-header abi-snapshot abi-exports abi-frozen abi-compat; do
    cargo run -q -p gate -- "$gate"
done
```

### Linux (ordinary user, README dependencies plus Mesa lavapipe, Vulkan validation, glslang and SPIR-V tools)

```sh
set -e
make install PREFIX="$PWD/target/prefix"
LW_AUDIO_FAKESINK=1 make check
cd pxui
VK_DRIVER_FILES=$(find /usr/share/vulkan/icd.d -name 'lvp_icd*.json' -print -quit)
test -f "$VK_DRIVER_FILES"
export VK_DRIVER_FILES
cargo t -p pxui_core --test pxui_all --test string_pool
cargo t -p pxui_render gpu_partial_equals_full
RAYS_SLOW=1 cargo t --profile default -p pxui_render gpu_partial_equals_full
```

## Source map

- `lw_sqlite`: system SQLite FFI, statement lifetimes and transaction rollback; no Apple dependency.
- `lw_core`: models, SQLite repositories, FTS5/BM25, import, cache and playback policy.
- `lw_apple_sys`: native Apple FFI, bookmarks, playback, preferences and coordinated file services. `src/linux` has the
  same C interface over GStreamer, GIO, libsecret, GdkPixbuf and libcurl.
- `lw_ui`: screens, app bodies, theme/motion tokens and navigation state through public pxui.
- `lw_bin`: executable, controller and library/files/artwork workers; GPU policy adapter. `host.rs` is
  the window host: pxui_sdl on Apple, pxui_wayland on Linux with the same callback contract.
- `pxui`: pinned framework submodule; read its AGENTS.md before editing it.
- `localwave/`: app resources (assets, fonts, demo library, reference fixture, entitlements);
  `Tests/LocalWaveDataTests/Fixtures`: shared media fixtures.

## Boundary

LocalWave owns music policy, screens, application bodies, decoded RGBA and source/size selection.
pxui owns reusable layout, widgets, editing, animation, text, rendering and touch physics.
`pxui_host::Graphics` owns GPU setup, frames, uploads, bounded caches and GPU-safe retirement;
`pxui_sdl::Chrome` owns generic native chrome. Never restore app-owned frame/texture machinery.

Allowed production dependencies (plus std):

- `lw_sqlite`: std only, linked to system sqlite3.
- `lw_core`: `lw_sqlite`; Apple import fixtures use `lw_apple_sys` only in dev-dependencies.
- `lw_apple_sys`: `file_access_sys`, `lw_sqlite` (existing public re-export); `cc` for native builds.
- `lw_ui`: `lw_core`, public `pxui`, `input`; no private engine/GPU imports or unsafe code.
- `lw_bin`: application crates including `lw_sqlite`, `pxui`, `pxui_host`, `input`, `mem_sys`, and
  `pxui_sdl` (Apple) or `pxui_wayland` (Linux).
  Keep `ogpu_*` out of every dependency section; native texture checks belong to pxui_host.

## Performance contract

Warm input/build/draw frames allocate zero Rust heap objects across app and libpxui; idle draws
zero frames. At 10,000 songs on the M1 reference machine keep build CPU p99 < 1.5 ms, frame CPU
p99 < 2.5 ms and frame work wall p99 (excluding drawable acquisition) < 8 ms. Preserve existing wall assertions
until the plan's explicit performance step changes them; CPU time never silently replaces wall time.
No per-frame formatting, sorting, string hashing, decoding or fresh resource wrappers. Use retained
views, virtualization, cached strings/widths, fixed-capacity messages and bounded caches/queues.
Workers own DB, filesystem and decoding work. Production fonts are Host Grotesk/Geist Mono.

Run performance checks after host/render changes and every PERF step. Preserve representative
workloads, failure evidence and allocator coverage on both sides of the ABI. Native/process
allocations are separate and require profiling; zero warm Rust allocations does not qualify them.
Never drop input or extend warm-up merely to pass an allocation check. Device/provider behavior
requires direct qualification, not synthetic or local-file fixtures.

## Threading

The initial thread owns UI, native player, window and GPU operations. Transfer worker-prepared
native items before installation; headless hosts service the main run loop. No I/O in frames.

- `LibraryWorker`: serialized database, playback preparation, preferences, waveforms and offline cache.
- `FilesWorker`: lazy independent library connection for browsing, scans, import and source mutations.
- `ArtworkWorker`: persistent bounded thumbnail decoding and worker-side pixel retirement.

Specific lifetime, cancellation, transaction and handoff contracts live in module `//!` comments.
Keep current library/player snapshots immutable across delivery and retire replaced storage on workers.

## Linux

Window tests need `LOCALWAVE_TEST_COMPOSITOR=1` inside `tools/headless.sh`; never open test windows on the desktop or play
audible sound (`LW_AUDIO_FAKESINK=1`). A hidden, minimised or covered window gets `Control` instead of `Frame`, so
playback and media keys must not depend on drawing. The app id is the window title and must match
`packaging/LocalWave.desktop`. Test builds link the counting libpxui; `make build` links pxui statically.

## Data compatibility

Preserve Swift-compatible SQLite schemas/date encodings, defaults keys, bookmarks, hashes and
source/account identity. Keep queue occurrence order, Favorites and playlist membership intact.
Foundation context conversion and native preferences belong on workers. Preserve unknown saved
context bytes until edited. Source access uses security-scoped grants and coordinated reads;
never rebuild an iOS provider capability from a portable path. Never delete original audio during
cache eviction, unpin or source removal. Validate complete external requests before side effects.
The Swift app is archived on the `swift` branch. The visual target stays the native Swift Mac app's layout (pxui text is
cross-platform cosmic-text with Apple-style positioning and macOS-style smoothing, never a platform rasteriser); the iOS Simulator goldens are a proxy, never a reason to diverge from native Mac.
Rust development packages use isolated containers. Smoke/performance fixtures never touch normal data or media sessions.

## Process

The [implementation plan](https://artifacts.microapps.space/a/w474jy87pnxg#plan) defines ordered
steps; [docs/rust-port.md](docs/rust-port.md) is the status. Finish C before B, B before P, P before F;
then follow shipping/iOS gates. The pxui API work follows the [pxui Unification
Plan](https://artifacts.microapps.space/a/nnhryen1cd09#plan) (packages U0–U6; it supersedes the open DX rows): one
implementer per package on branch `u<N>` in both repos, the orchestrator reviews and lands, and every pxui change is
judged against the ledger `pxui/docs/api.md` and the OS-grade criteria in `docs/dx-checkpoint/os_criteria.md`.
Owner sign-offs (2026-11-17): (1) no Swift work and no Swift/Xcode checks while the plan runs; S, I1, I2 and D wait,
and the Rust iOS build is still compiled and smoke-tested at checkpoints. (2) Per-commit checks are targeted (the plan's
Tier A); the full suite and `make check` run at each package end (Tier B); benchmarks run only at CP0–CP2 and the
plan's named targeted runs. (3) Within a package, LocalWave commits on `u<N>` may point at pxui commits not yet
published; the orchestrator publishes pxui before landing. R9 freezes stable pxui ABI major 2 at minor 13.
Tier B includes pxui's `abi-frozen` and `abi-compat` gates. Follow [pxui/docs/abi.md](pxui/docs/abi.md) for additive
minor releases and fixture retention. D28 retired the 1.x fixtures and 1.57 old-consumer check. Stop at a blocked step.

One step per commit; subjects include its ID. For framework steps publish pxui on `dev`
before staging its pointer in LocalWave, also on `dev` (U packages: at landing, sign-off 3); check remote
fetchability. Before committing, require the bounded Rust suite and `make check` green (U packages: at the package
end, sign-off 2). PERF steps also run
`make performance` and replace the status performance table. Record evidence in commit messages;
status holds one row per step, never checkpoint journals. ABI history lives in `pxui/docs/abi.md`.

Tier C runs `make performance`, release `abi_bench` in both link modes, `make ios-build`,
the energy scenarios, and the isolated `make soak-smoke`. Apple compositor changes also
run the signed `make compositor-smoke`.

Refactors move code verbatim and adjust paths/visibility only. Record discovered bugs for separate
fixes. Feature behavior precedes pixel polish. Read implementations/callers before changing behavior,
finish affected callers/tests/fixtures/config/exports, preserve trust-boundary validation, errors,
accessibility and ownership. Nontrivial logic needs a focused runnable check. No new dependencies,
abstractions or flexibility without a demonstrated requirement. Deferred platform checks stay explicit.

File and function length are review signals, not hard limits. Split when ownership, responsibility
or readability benefits; keep cohesive functions and tests together. Do not add line-count gates
or extract helpers solely to meet numeric caps. Performance and test-time gates still apply.
