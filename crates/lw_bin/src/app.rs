//! Build/draw only on Signal::Frame. Resumed/LowMemory request a later frame; Paused/Control
//! service controller/files status without image uploads. The macOS control callback also drains SDL
//! events so a hidden window still reacts to close and dialog outcomes. Background
//! worker wakes use the framework run-loop source, never app polling or a second display link. A
//! source consumed by a nested native run loop must be re-posted after the control callback. Drop
//! application resources before Fixture and close GPU resources on Finish before UI/window teardown.
//! Set interactive QoS only on the initial UI thread, after spawning workers.
//!
//! One `pxui::TextWorker` (pxui's prepare-queue thread) is created at startup beside the other
//! workers, before the UI's QoS is raised, and attached to the one `Ui` between frames. The app
//! owns it for the process: it drops after the `Ui` (detaching does not wait) and joins after at
//! most one shaping call. Between frames the UI thread hands it the song table's next rows
//! (`lw_ui::song_text::Prewarm`); the `Ui` installs deliveries before a frame builds.
//!
//! Main-thread application state. Window/GPU integration stays in pxui_host/pxui_sdl.
use crate::{events, gpu, perf, reference, smoke, wake};
use ::input::Event as HostEvent;
use lw_bin::{
    controller::{Command, Controller},
    host::{self, Schedule, Signal, Window},
    library::LibraryWorker,
};
use pxui::{FontData, FrameIn, Platform, Ui, UiDesc};
mod actions;
mod frame_reasons;
mod input;
mod reference_capture;

fn graphics_error(ui: &Ui, error: pxui::Error) -> String {
    if matches!(error, pxui::Error::Host(_)) {
        return error.to_string();
    }
    let detail = ui.last_error();
    if detail.is_empty() {
        error.to_string()
    } else {
        format!("{error}: {detail}")
    }
}

// A playback-only update can share a nearby loop tick or another position update.
fn progress_deadline(now: f64, repaint: Option<f64>, pending: Option<f64>) -> f64 {
    pending
        .unwrap_or(now + 0.05)
        .min(repaint.unwrap_or(f64::INFINITY))
}

fn step_due(replay: bool, changed: bool, repaint_due: bool) -> bool {
    !replay && !changed && repaint_due
}

fn files_redraw_needed(
    polled: bool,
    files_visible: bool,
    source_menu_open: bool,
    banner_before: bool,
    banner_after: bool,
) -> bool {
    polled && (files_visible || source_menu_open || banner_before || banner_after)
}

struct Fixture(Option<std::path::PathBuf>);
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(path) = &self.0 {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

pub(crate) struct App {
    // Native GPU resources and themes retire before the UI.
    graphics_slot: Option<gpu::Graphics>,
    themes: lw_bin::appearance::Themes,
    ui: Ui,
    // Held for its lifetime, after `ui`: the Ui detaches first, then the worker's thread joins.
    _text_worker: pxui::TextWorker,
    #[cfg(target_os = "macos")]
    chrome: pxui_host::Chrome,
    #[cfg(not(target_os = "ios"))]
    accessibility: host::Accessibility,
    environment: host::Preferences,
    preferences: host::PreferencesSnapshot,
    pub(super) player: Controller,
    artwork: lw_bin::library::ArtworkWorker,
    text: lw_ui::song_text::Prewarm,
    pub(super) files: lw_bin::files::FilesWorker,
    top_inset: f64,
    perf: Option<perf::Perf>,
    energy: Option<perf::energy::Run>,
    soak: Option<perf::soak::Run>,
    pub(super) smoke: bool,
    trace_frames: bool,
    frame_reasons: Option<frame_reasons::Report>,
    extent: host::Extent,
    events: Vec<HostEvent>,
    encoded: pxui_host::Events,
    platform: pxui_host::Platform,
    first: bool,
    intent_pending_build: bool,
    repaint: Option<f64>,
    progress_draw_at: Option<f64>,
    revision: u64,
    frames: usize,
    draws: usize,
    smoke_check: smoke::Smoke,
    smoke_finished: bool,
    /// Reference-golden mode: (last draw count, time it changed, READY printed).
    reference: Option<(usize, f64, bool)>,
    reference_capture: Option<std::path::PathBuf>,
    reference_canvas: Option<(i64, i64, i64)>,
    reference_startup: Option<f64>,
    /// Reference overlay screen still to open once the page below it has drawn.
    reference_overlay: Option<String>,
    /// The folder golden asked the FilesWorker for its directory: the capture waits until the directory has arrived.
    reference_directory: bool,
    /// Goldens' system appearance: 2 (dark) with LOCALWAVE_REFERENCE_DARK, else 1 (Swift's light canvas).
    reference_appearance: u32,
    /// Reference position still to seek to once the prepared item reports its duration.
    reference_seek: Option<f64>,
    pub(super) shell_state: lw_ui::ShellState,
    restored_searches: bool,
    command_error: Option<&'static str>,
    error_revision: u64,
    folder_picker: Option<(i64, events::FolderPurpose)>,
    audio_picker: Option<(i64, i64)>,
    lyrics_picker: Option<(i64, i64)>,
    lyrics_requested: Option<i64>,
    pending_source_picker: Option<(bool, u64)>,
    file_drop: events::FileDrop,
    files_catalog_revision: u64,
    files_selection_revision: u64,
    // Workers stop before their isolated files are removed.
    _fixture: Fixture,
}

pub(super) fn open(
    window: &mut Window,
    workload: Option<perf::Workload>,
    (energy, soak): (Option<perf::energy::Scenario>, Option<perf::soak::Config>),
    smoke: bool,
    trace_frames: bool,
    reference: Option<String>,
    reference_capture: Option<std::path::PathBuf>,
    reference_canvas: Option<(i64, i64, i64)>,
) -> Result<Box<App>, String> {
    if cfg!(not(target_os = "macos")) && workload.is_some() {
        return Err("The signed 1440x872 performance matrix requires the macOS host".into());
    }
    if workload.is_some() && !mem_sys::COUNTING {
        return Err("--performance-check needs the counting build (make performance)".into());
    }
    if energy.is_some() && (cfg!(debug_assertions) || mem_sys::COUNTING) {
        return Err(
            "Energy measurement needs the non-counting release bundle (make bundle)".into(),
        );
    }
    if soak.is_some() && (cfg!(debug_assertions) || !mem_sys::COUNTING) {
        return Err("Soak needs the counting release bundle (make soak)".into());
    }
    mem_sys::set_peer(pxui::library_counter);
    #[cfg(target_os = "macos")]
    let chrome = {
        window.set_resizable(true)?;
        let chrome = pxui_host::Chrome::open(window.token()?, (320.0, 480.0))
            .map_err(|error| error.to_string())?;
        // Goldens compare the 1440x872 content area; tools/reference-goldens.sh crops the titlebar inset.
        let extra = if reference.is_some() {
            chrome
                .snapshot()
                .map_err(|error| error.to_string())?
                .top_inset
                .ceil() as i64
        } else {
            0
        };
        // LOCALWAVE_REFERENCE_MOBILE=1 (goldens only) opens the 390x778 compact canvas.
        let (width, height) = if let Some((width, height, _)) = reference_canvas {
            (width, height)
        } else if reference.is_some() && std::env::var_os("LOCALWAVE_REFERENCE_MOBILE").is_some() {
            (390, 778)
        } else {
            workload.map_or((1440, 872), perf::Workload::extent)
        };
        window.resize(width, height + extra)?;
        chrome
    };
    #[cfg(target_os = "linux")]
    // LOCALWAVE_REFERENCE_MOBILE=1 (goldens only) opens the 390x778 compact canvas.
    if reference_canvas.is_none()
        && reference.is_some()
        && std::env::var_os("LOCALWAVE_REFERENCE_MOBILE").is_some()
    {
        window.resize(390, 778)?;
    }
    #[cfg(not(target_os = "ios"))]
    let accessibility = host::Accessibility::open(window).map_err(|error| error.to_string())?;
    #[cfg(target_os = "macos")]
    let top_inset = chrome
        .snapshot()
        .map_err(|error| error.to_string())?
        .top_inset;
    #[cfg(not(target_os = "macos"))]
    let top_inset = 0.0;
    let environment = window.preferences(wake)?;
    let preferences = environment.snapshot();
    let desc = UiDesc::new(if cfg!(target_os = "linux") {
        Platform::Other
    } else {
        Platform::Apple
    })
    .font_size(if cfg!(target_os = "ios") { 18.0 } else { 15.0 })
    .fonts(&[FontData(lw_ui::FONT), FontData(lw_ui::MONO)]);
    let mut ui = Ui::new(&desc).map_err(|error| format!("UI creation failed ({error})"))?;
    let fixture_workload = soak.map(|_| perf::Workload::ListDialogs).or(workload);
    perf::setup::configure_ui(&mut ui, fixture_workload);
    lw_ui::fonts::enable(&mut ui)
        .map_err(|code| format!("System fonts failed ({code}): {}", ui.last_error()))?;
    let mut themes = lw_bin::appearance::Themes::new(&mut ui)
        .map_err(|error| format!("Theme setup failed ({error}): {}", ui.last_error()))?;
    themes.apply(
        &mut ui,
        &lw_core::preferences::Settings::default(),
        preferences,
    );
    if trace_frames {
        ui.set_timing(true);
    }
    let graphics =
        gpu::Graphics::open(window, &mut ui).map_err(|error| graphics_error(&ui, error))?;
    let playback_fixture = energy.is_some() || soak.is_some();
    let temporary =
        if smoke || fixture_workload.is_some() || reference.is_some() || playback_fixture {
            Some(
                lw_apple_sys::preferences::AppPaths::load()
                    .map_err(|error| error.to_string())?
                    .temporary,
            )
        } else {
            None
        };
    let fixture = Fixture(temporary.map(|temporary| {
        temporary.join(format!(
            "lw-gui-check-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ))
    }));
    let seeded = reference.is_some();
    // the catalog worker measures table text with styles resolved here, on the UI thread
    let table_styles = lw_ui::catalog::TableStyles::resolve(&ui);
    let screen = reference.clone().unwrap_or_default();
    let mut player = if let Some(base) = fixture.0.clone() {
        Controller::open(
            move || {
                if seeded {
                    reference::library(&base, &screen, table_styles)
                } else {
                    perf::setup::library(&base, fixture_workload, playback_fixture, table_styles)
                }
            },
            wake,
        )
    } else {
        Controller::open(move || LibraryWorker::current(table_styles), wake)
    }
    .map_err(|error| error.to_string())?;
    let artwork = lw_bin::library::ArtworkWorker::open(
        fixture.0.as_ref().map(|base| base.join("Documents")),
        wake,
    )
    .map_err(|error| error.to_string())?;
    let files_base = fixture.0.clone();
    let files = lw_bin::files::FilesWorker::open(
        move || {
            if let Some(base) = files_base {
                let mut library = LibraryWorker::open(
                    &base.join("library.sqlite"),
                    lw_apple_sys::preferences::Preferences::open(Some(&format!(
                        "com.olegpustovit.localwave.{}",
                        base.file_name().unwrap().to_string_lossy()
                    )))?,
                    lw_apple_sys::preferences::AppPaths {
                        documents: base.join("Documents"),
                        caches: base.join("Caches"),
                        temporary: base.join("tmp"),
                        test_database: None,
                    },
                    table_styles,
                )?;
                // Reference fixtures store availability; probing their few real audio files would differ from Swift.
                library.trust_stored_availability = seeded;
                if seeded {
                    library.reference_sources = reference::source_display()?;
                }
                Ok(library)
            } else {
                LibraryWorker::current(table_styles)
            }
        },
        wake,
    )
    .map_err(|error| error.to_string())?;
    let text_worker = pxui::TextWorker::new().map_err(|error| error.to_string())?;
    ui.set_text_worker(Some(&text_worker))
        .map_err(|error| error.to_string())?;
    let text = lw_ui::song_text::Prewarm::default();
    // Workers do not inherit the UI's interactive QoS.
    host::profile::ui_thread_priority().map_err(|error| error.to_string())?;
    let indicator_song = perf::setup::wait_ready(
        window,
        &mut player,
        smoke || seeded || playback_fixture,
        workload,
    )?;
    let energy = energy
        .map(|scenario| scenario.start(window.time(), &mut player))
        .transpose()?;
    let soak = soak
        .map(|config| perf::soak::Run::new(config, window.time(), &mut player))
        .transpose()?;
    let extent = window.extent();
    let events: Vec<HostEvent> = Vec::with_capacity(256);
    let encoded = pxui_host::Events::default();
    let platform = pxui_host::Platform::default();
    let first = true;
    let repaint = None;
    let revision = u64::MAX;
    let (frames, draws) = (0, 0);
    let perf = workload.map(|workload| perf::Perf::new(workload, indicator_song));
    let smoke_check = smoke::Smoke::new(window.time());
    let smoke_finished = false;
    let reference_state = reference.as_ref().map(|_| (0, window.time(), false));
    let mut shell_state = lw_ui::ShellState::default();
    let startup_searches = player.take_startup_searches();
    let restored_searches = startup_searches.is_some();
    if let Some(searches) = startup_searches {
        shell_state.restore_recent_searches(searches);
    }
    if let Some(version) = lw_apple_sys::preferences::bundle_version() {
        shell_state.set_app_version(version);
    }
    let command_error: Option<&'static str> = None;
    let error_revision = 0;
    let folder_picker = None;
    let audio_picker = None;
    let pending_source_picker = None;
    let file_drop = events::FileDrop::default();
    let files_catalog_revision = 0;
    let files_selection_revision = 0;
    let graphics_slot = Some(graphics);
    let mut app = Box::new(App {
        graphics_slot,
        themes,
        ui,
        _text_worker: text_worker,
        #[cfg(target_os = "macos")]
        chrome,
        #[cfg(not(target_os = "ios"))]
        accessibility,
        environment,
        preferences,
        player,
        artwork,
        text,
        files,
        top_inset,
        perf,
        energy,
        soak,
        smoke,
        trace_frames,
        frame_reasons: frame_reasons::Report::from_env(window.time()),
        extent,
        events,
        encoded,
        platform,
        first,
        intent_pending_build: false,
        repaint,
        progress_draw_at: None,
        revision,
        frames,
        draws,
        smoke_check,
        smoke_finished,
        reference: reference_state,
        reference_capture,
        reference_canvas,
        reference_startup: (reference_canvas.is_some() && reference::replay::startup())
            .then(|| window.time()),
        reference_seek: reference
            .as_ref()
            .map(|_| reference::position())
            .transpose()?,
        reference_overlay: reference
            .clone()
            .filter(|screen| reference::is_overlay(screen)),
        reference_directory: false,
        reference_appearance: if std::env::var_os("LOCALWAVE_REFERENCE_DARK").is_some() {
            2
        } else {
            1
        },
        shell_state,
        restored_searches,
        command_error,
        error_revision,
        folder_picker,
        audio_picker,
        lyrics_picker: None,
        lyrics_requested: None,
        pending_source_picker,
        file_drop,
        files_catalog_revision,
        files_selection_revision,
        _fixture: fixture,
    });
    if let Some(workload) = workload {
        perf::setup::prepare(&mut app, workload, window)?;
    } else if app.energy.is_none() && app.soak.is_none() {
        if let Some(screen) = &reference {
            reference::route(&mut app, screen, false)?;
        }
        app.player
            .enable_media_controls(!smoke && !seeded)
            .map_err(|error| error.to_string())?;
    }
    Ok(app)
}

impl App {
    fn draw(
        &mut self,
        window: &mut Window,
        now: f64,
        frame: &mut perf::Frame,
        live_resize: bool,
    ) -> Result<(Option<lw_ui::Intent>, f64), String> {
        let Self {
            graphics_slot,
            ui,
            #[cfg(target_os = "macos")]
            accessibility,
            themes,
            player,
            files,
            file_drop,
            error_revision,
            command_error,
            preferences,
            extent,
            platform,
            encoded,
            artwork,
            text,
            frames,
            draws,
            repaint,
            reference_canvas,
            revision,
            smoke,
            shell_state,
            perf,
            energy,
            soak,
            events,
            ..
        } = self;
        let smoke = *smoke;
        let graphics = graphics_slot
            .as_mut()
            .ok_or("App graphics have already closed")?;
        lw_ui::commands::keep_space(ui, events);
        let wire = encoded.encode(events);
        let clock = frame.begin(ui)?;
        let scale = window.scale() as f32;
        gpu::configure_artwork(
            graphics,
            extent.logical.0 as f32,
            extent.logical.1 as f32,
            scale,
        )?;
        if !live_resize {
            player
                .sync_media_artwork(graphics.images().epoch(), artwork.ready_images())
                .map_err(|error| error.to_string())?;
        }
        let mut intent = None;
        let status = player.status();
        shell_state.confirm_skip(status.processed_command, status.current);
        shell_state.confirm_sidebar(status.processed_command);
        frame.require_waveform(status.waveform.is_some())?;
        let mut settings = status.settings;
        if let Some((_, accent)) = soak.as_ref().and_then(perf::soak::Run::theme) {
            settings.signal = accent;
        }
        themes.apply(ui, &settings, *preferences);
        let mut view = lw_ui::PlayerView {
            downloads: status.downloads,
            files: Some(files.snapshot()),
            file_dragging: file_drop.hovered(),
            settings,
            cache_usage: &status.cache_usage,
            settings_message: lw_ui::clip(&status.settings_message),
            sharing: status.sharing,
            artwork: Some(graphics.images()),
            waveform: status.waveform.as_ref(),
            revision: status.stable_revision + (*error_revision),
            title: lw_ui::clip(&status.title),
            context: lw_ui::clip(status.context.title()),
            queue_from: lw_ui::clip(&status.queue_from),
            message: lw_ui::clip((*command_error).unwrap_or(&status.message)),
            toast: status
                .toast
                .as_ref()
                .map(|(id, text, undo)| (*id, lw_ui::clip(text), *undo)),
            playing: status.wants_playback,
            waiting: status.wants_playback
                && matches!(
                    status.phase,
                    lw_core::playback::Phase::Loading | lw_core::playback::Phase::Buffering
                ),
            initialized: status.initialized,
            current_id: status.current.map(|entry| entry.song_id),
            artist: lw_ui::clip(&status.artist),
            album: lw_ui::clip(&status.album),
            volume: status.volume,
            shuffled: status.shuffled,
            repeat: status.repeat,
            route: lw_apple_sys::window::ROUTE_PICKER,
            duration: status.duration,
        };
        let replay = energy.as_ref().and_then(|run| run.replay_sample());
        let mut input = FrameIn::new(extent.logical.0 as f32, extent.logical.1 as f32)
            .scale(scale)
            .time(replay.map_or(now, |(time, _)| time))
            .environment(
                platform
                    .environment()
                    .overlay_scrollers(preferences.overlay_scrollers != 0),
            )
            .keyboard(platform.keyboard())
            .reduced_motion(preferences.reduced_motion != 0 || status.settings.reduce_motion);
        input.wire.appearance = preferences.appearance;
        input = input.events(wire);
        let mut position = replay.map_or(status.position, |(_, position)| position);
        frame.view(&mut view, &mut position, &mut input);
        // A window resize changes the table's wrap widths. The list prepares rows for the new layout.
        let previous = ui.view_size();
        let same_extent = (previous.width, previous.height)
            == (input.wire.width, input.wire.height)
            && ui.density() == scale.round().max(1.0);
        let catalog = player.catalog();
        let lookahead = if same_extent {
            shell_state.song_text_window(catalog)
        } else {
            None
        };
        text.request(ui, catalog, lookahead);
        let seek_duration = view.duration;
        // VoiceOver follows the real client; workloads keep their own a11y setting.
        #[cfg(target_os = "macos")]
        if perf.is_none() && soak.is_none() {
            accessibility.frame(ui, input.wire.surface);
        }
        if reference_canvas.is_some() {
            ui.set_a11y(true);
        }
        shell_state.begin_cover_frame(catalog, view.current_id);
        shell_state.phone_player_input(events, input.wire.width);
        ui.frame(&input, &mut |ui| {
            lw_ui::shell(ui, &view, position, catalog, shell_state, &mut intent)
        })
        .map_err(|code| format!("Frame failed ({code})"))?;
        shell_state.capture_scroll(ui);
        files.prioritize_covers(shell_state.cover_priority(catalog));
        frame.check_intent(&intent, &status.settings)?;
        let mut image_requests = lw_ui::artwork::Request::default();
        graphics.images().requests(Some(ui), &mut image_requests);
        if let Some(media) = player.media_controls() {
            media.request_artwork(&mut image_requests);
        }
        frame.finish_build(clock, &image_requests, ui)?;
        artwork
            .request(&image_requests)
            .map_err(|error| error.to_string())?;
        frame.check_capture(ui, &intent)?;
        let before_output = frame.allocations();
        let output_cpu = frame.cpu_time()?;
        if !live_resize {
            platform
                .apply(window, ui)
                .map_err(|error| error.to_string())?;
        }
        frame.finish_output(output_cpu)?;
        frame.output_allocations = frame.allocations() - before_output;
        (*frames) += 1;
        let output = ui.output();
        *repaint = output.repaint_at.is_finite().then_some(output.repaint_at);
        window.set_repaint_rate(output.repaint_hz);
        if perf.is_some()
            || replay.is_some()
            || output.draw_revision != *revision
            || graphics.surface_changed(window)
            || graphics.needs_present()
        {
            let draw_cpu = frame.cpu_time()?;
            let drawn = if perf.is_some() || replay.is_some() {
                graphics.draw_forced(window, ui, frame.gpu_trace())
            } else {
                graphics.draw(window, ui, frame.gpu_trace())
            }
            .map_err(|error| graphics_error(ui, error))?;
            frame.finish_frame(ui, draw_cpu, graphics.acquire_wall())?;
            frame.audit(ui, artwork, player, shell_state)?;
            if drawn {
                (*draws) += 1;
                if replay.is_some()
                    && let Some(energy) = energy
                {
                    energy.record_replay();
                }
                (*revision) = ui.draw_revision();
                if smoke && (*draws) == 1 {
                    println!(
                        "LocalWave first frame: size={}x{} appearance={} reduced_motion={}",
                        extent.logical.0,
                        extent.logical.1,
                        preferences.appearance,
                        preferences.reduced_motion
                    );
                }
            } else if graphics.needs_present() {
                (*repaint) = Some(now + 1.0 / 60.0);
            } else {
                *revision = ui.draw_revision();
            }
        }
        Ok((intent, seek_duration))
    }

    fn update_extent(&mut self, window: &Window) -> Result<bool, String> {
        let current = window.extent();
        if current == self.extent {
            return Ok(false);
        }
        self.extent = current;
        #[cfg(target_os = "macos")]
        {
            self.top_inset = self
                .chrome
                .snapshot()
                .map_err(|error| error.to_string())?
                .top_inset;
        }
        Ok(true)
    }

    fn update_shell_inset(&mut self) {
        let native = self.top_inset as f32;
        let width = self.extent.logical.0 as f32;
        let top = if cfg!(target_os = "ios") || lw_ui::compact_width(width) {
            native
        } else {
            native.max(32.0)
        };
        self.shell_state.set_window_inset(top);
    }
}

impl App {
    /// Draws a frame `Ui::step` advanced: no build, so no intent, images, platform output or accessibility change.
    fn step_draw(&mut self, window: &mut Window, now: f64) -> Result<(), String> {
        self.frames += 1;
        let output = self.ui.output();
        self.repaint = output.repaint_at.is_finite().then_some(output.repaint_at);
        window.set_repaint_rate(output.repaint_hz);
        if output.draw_revision == self.revision {
            return Ok(());
        }
        let graphics = self
            .graphics_slot
            .as_mut()
            .ok_or("App graphics have already closed")?;
        if graphics
            .draw(window, &self.ui, None)
            .map_err(|error| graphics_error(&self.ui, error))?
        {
            self.draws += 1;
            self.revision = self.ui.draw_revision();
        } else if graphics.needs_present() {
            self.repaint = Some(now + 1.0 / 60.0);
        } else {
            self.revision = self.ui.draw_revision();
        }
        Ok(())
    }

    pub(super) fn frame(
        &mut self,
        window: &mut Window,
        signal: Signal,
    ) -> Result<Schedule, String> {
        if signal == Signal::Finish {
            if let Some(graphics) = self.graphics_slot.take() {
                graphics.close().map_err(|error| error.to_string())?;
            }
            return Ok(Schedule::Exit);
        }
        if matches!(signal, Signal::Resumed | Signal::LowMemory) {
            if signal == Signal::Resumed
                && self._fixture.0.is_none()
                && self.player.status().initialized
            {
                self.files.sync_servers();
            }
            self.first = true;
            return Ok(Schedule::NextFrame);
        }
        #[cfg(target_os = "ios")]
        if signal == Signal::Paused {
            self.shell_state.cancel_scroll_to_top();
        }
        #[cfg(target_os = "macos")]
        if signal == Signal::LiveResize {
            let resized = self.update_extent(window)?;
            if resized
                || self
                    .graphics_slot
                    .as_ref()
                    .is_some_and(|graphics| graphics.needs_present())
            {
                self.update_shell_inset();
                self.events.clear();
                let now = window.time();
                let mut frame = perf::Frame::new(self.frames, self.trace_frames);
                self.draw(window, now, &mut frame, true)?;
            }
            return Ok(Schedule::WaitUntil(self.repaint));
        }
        let mut frame = if let Some(p) = &mut self.perf {
            p.inject(self.frames, self.trace_frames)
        } else {
            perf::Frame::new(self.frames, self.trace_frames)
        };
        let desktop_control = cfg!(not(target_os = "ios")) && signal == Signal::Control;
        let soak_frame = (self.soak.is_some() && signal == Signal::Frame)
            .then(perf::soak::Frame::start)
            .transpose()?;
        let (previous_frames, previous_draws) = (self.frames, self.draws);
        let mut soak_input = false;
        if desktop_control
            || signal == Signal::Frame
                && self
                    .graphics_slot
                    .as_ref()
                    .ok_or("App graphics have already closed")?
                    .can_draw()
        {
            if !desktop_control {
                frame.begin_frame()?;
            }
            self.events.clear();
            if !host::pump(&mut self.platform, window, &mut self.events)
                .map_err(|error| error.to_string())?
            {
                if self.perf.is_some()
                    || self.soak.is_some()
                    || (self.smoke && !self.smoke_finished)
                {
                    return Err("Window closed before qualification finished".into());
                }
                return Ok(Schedule::Exit);
            }
            if let Some(error) = window.take_failure() {
                return Err(error);
            }
            if !desktop_control {
                frame.external_input(&mut self.events);
                if let Some(energy) = &mut self.energy {
                    energy.input(window.time(), &mut self.events);
                }
            }
            if let Some(soak) = &mut self.soak {
                soak_input =
                    soak.input(window, &mut self.ui, &mut self.events, !desktop_control)?;
            }
            self.input(window)?;
        }
        #[cfg(target_os = "linux")]
        {
            self.first |= self.accessibility.frame(window, &mut self.ui);
        }
        let mut next_preferences = self.environment.snapshot();
        // goldens (Swift's iOS canvas) and workloads keep one scroller style whatever this Mac's pointing device sets
        if self.reference.is_some() || self.perf.is_some() || self.soak.is_some() {
            next_preferences.overlay_scrollers = 1;
        }
        // goldens render Swift's canvas appearance (light, or dark with LOCALWAVE_REFERENCE_DARK) whatever this Mac's
        if self.reference.is_some() {
            next_preferences.appearance = self.reference_appearance;
        }
        if let Some((appearance, _)) = self.soak.as_ref().and_then(perf::soak::Run::theme) {
            next_preferences.appearance = appearance;
        }
        let preferences_changed = next_preferences != self.preferences;
        self.preferences = next_preferences;
        if let Some(appearance) = self
            .perf
            .as_ref()
            .and_then(|perf| perf.appearance(self.frames))
        {
            self.preferences.appearance = appearance;
        }
        let mut library_changed = false;
        let mut catalog_changed = false;
        let shown = self.player.status().shown();
        let initialized = self.player.status().initialized;
        let mut player_changed = self
            .player
            .poll_with_catalog(&mut |previous, next| {
                catalog_changed = true;
                library_changed |= !std::sync::Arc::ptr_eq(&previous.library, &next.library);
                self.shell_state.refresh(previous, next)
            })
            .map_err(|error| error.to_string())?;
        let extent = window.extent().logical;
        let lyric_song = self
            .shell_state
            .lyrics_visible(extent.0 as f32, extent.1 as f32)
            .then(|| self.player.status().current.map(|entry| entry.song_id))
            .flatten();
        if self.lyrics_requested != lyric_song {
            if let Some(song) = lyric_song
                && !self.player.catalog().discovery.lyrics.contains_key(&song)
            {
                let _ = self.player.request_lyrics(song, false);
            }
            self.lyrics_requested = lyric_song;
        }
        if !self.restored_searches && self.player.status().initialized {
            self.restored_searches = true;
            if let Some(searches) = self.player.take_startup_searches() {
                self.shell_state.restore_recent_searches(searches);
                player_changed = true;
            }
        }
        // The controller adopts upgraded sources before publishing its initial catalog.
        if !initialized && self.player.status().initialized {
            if !self.reference_directory && self.files.snapshot().account.is_none() {
                let _ = self.files.request(lw_ui::files::Request::Roots);
            }
            if self._fixture.0.is_none() {
                self.files.sync_servers();
            }
        }
        // Kept/availability labels come from the FilesWorker; re-read them when songs or pins change.
        // A Roots refresh would replace the reference capture's pending Browse in the worker inbox.
        if library_changed
            && self.shell_state.files_visible()
            && self.files.snapshot().account.is_some()
            && (!self.reference_directory || self.files.snapshot().directory.is_some())
        {
            let request = self
                .files
                .snapshot()
                .directory
                .as_ref()
                .map_or(lw_ui::files::Request::Roots, |directory| {
                    lw_ui::files::Request::Browse(directory.location)
                });
            let _ = self.files.request(request);
        }
        let banner_before = self.files.snapshot().banner_text().is_some();
        let unreachable_before = self.files.snapshot().unreachable_server;
        let files_polled = self.files.poll();
        let banner_after = self.files.snapshot().banner_text().is_some();
        let files_changed = files_redraw_needed(
            files_polled,
            self.shell_state.files_visible(),
            self.shell_state.source_menu_open(),
            banner_before,
            banner_after,
        ) || unreachable_before != self.files.snapshot().unreachable_server;
        let now = self.reference_startup.unwrap_or_else(|| window.time());
        match actions::ready_source_picker(
            &mut self.pending_source_picker,
            self.files.snapshot().account,
            self.files.snapshot().revision,
        ) {
            Ok(Some(intent)) => {
                if let Some(schedule) = self.intent(intent, window, now, 0.0)? {
                    return Ok(schedule);
                }
            }
            Ok(None) => {}
            Err(()) => {
                self.command_error = Some("Could not load the library account. Try again.");
                self.error_revision += 1;
                self.repaint = Some(now);
            }
        }
        if self.files.snapshot().catalog_revision != self.files_catalog_revision
            && self.player.command(Command::RefreshCatalog).is_ok()
        {
            self.files_catalog_revision = self.files.snapshot().catalog_revision;
        }
        if let Some(selection) = &self.files.snapshot().selection
            && selection.revision != self.files_selection_revision
            && (selection.songs.is_empty()
                || self
                    .player
                    .command(Command::Configure {
                        songs: selection.songs.clone(),
                        start: 0,
                        autoplay: true,
                        context: Some(selection.context.clone()),
                    })
                    .is_ok())
        {
            self.files_selection_revision = selection.revision;
            if selection.dropped {
                self.shell_state.apply(lw_ui::Intent::CloseQueue);
                self.shell_state
                    .apply(lw_ui::Intent::Navigate(lw_ui::catalog::Route::Files));
            }
        }
        if signal == Signal::Control
            || signal == Signal::Paused
            || !self
                .graphics_slot
                .as_ref()
                .ok_or("App graphics have already closed")?
                .can_draw()
        {
            self.first = true;
            window.set_repaint_rate(0);
            // MPRIS shows the next track's cover while the window is minimised; frames request it otherwise.
            #[cfg(target_os = "linux")]
            if let Some(graphics) = &self.graphics_slot {
                self.artwork.poll();
                self.player
                    .sync_media_artwork(graphics.images().epoch(), self.artwork.ready_images())
                    .map_err(|error| error.to_string())?;
                let mut request = lw_ui::artwork::Request::default();
                if let Some(media) = self.player.media_controls() {
                    media.request_artwork(&mut request);
                }
                self.artwork
                    .request(&request)
                    .map_err(|error| error.to_string())?;
            }
            if desktop_control && let Some(energy) = &mut self.energy {
                return energy.advance(window, self.player.status(), self.draws, &self.ui);
            }
            return Ok(Schedule::WaitUntil(
                self.soak.as_ref().map(perf::soak::Run::deadline),
            ));
        }
        let artwork_changed = self.artwork.poll();
        let artwork_updated = gpu::sync_artwork(
            self.graphics_slot
                .as_mut()
                .ok_or("App graphics have already closed")?,
            // A restored file can have the same content-addressed ID as a cached miss.
            self.files.artwork_namespace(),
            self.artwork.ready_images(),
        )?;
        frame.artwork_updated = artwork_updated;
        frame.input(&self.ui, &mut self.events)?;
        frame.state_input(&mut self.shell_state);
        if let Some(intent) = frame.motion_action()
            && let Some(schedule) = self.intent(intent, window, now, 0.0)?
        {
            return Ok(schedule);
        }
        let next_shown = self.player.status().shown();
        if player_changed
            && !catalog_changed
            && shown.0 == next_shown.0
            && shown.1 != next_shown.1
            && self.player.status().wants_playback
        {
            self.progress_draw_at =
                Some(progress_deadline(now, self.repaint, self.progress_draw_at));
            player_changed = false;
        }
        player_changed |= self.progress_draw_at.is_some_and(|at| now >= at);
        let current = window.extent();
        if current.drawable.0 <= 0 || current.drawable.1 <= 0 {
            return Ok(Schedule::WaitUntil(
                self.player
                    .poll_interval()
                    .map(|wait| window.time() + wait.as_secs_f64()),
            ));
        }
        let resized = self.update_extent(window)?;
        self.update_shell_inset();
        frame.require_extent(self.extent)?;
        self.first |= self
            .graphics_slot
            .as_ref()
            .is_some_and(|graphics| graphics.surface_changed(window));
        let replay = self.energy.as_ref().and_then(|e| e.replay_due(now));
        let changed = self.first
            || self.intent_pending_build
            || self.perf.is_some()
            || soak_input
            || resized
            || !self.events.is_empty()
            || player_changed
            || files_changed
            || artwork_changed
            || artwork_updated
            || preferences_changed;
        #[cfg(target_os = "ios")]
        let navigation = pxui_sdl::ios::take_navigation();
        #[cfg(target_os = "ios")]
        let changed = {
            let interrupted = resized
                || navigation.edge_back
                || !navigation.scroll_to_top
                    && self.events.iter().any(|event| {
                        matches!(
                            event,
                            HostEvent::Touch(_)
                                | HostEvent::PointerPressed(..)
                                | HostEvent::Scrolled(_)
                                | HostEvent::TrackpadScrolled { .. }
                        )
                    });
            let scrolling = if interrupted {
                self.shell_state.cancel_scroll_to_top();
                false
            } else {
                self.shell_state.scroll_to_top(
                    &mut self.ui,
                    now,
                    navigation.scroll_to_top,
                    self.preferences.reduced_motion != 0
                        || self.player.status().settings.reduce_motion,
                )
            };
            changed || scrolling || navigation.edge_back
        };
        let repaint_due = self.repaint.is_some_and(|time| now >= time);
        let step_due = step_due(replay.is_some(), changed, repaint_due);
        let step_cpu = (step_due
            && self
                .energy
                .as_ref()
                .is_some_and(perf::energy::Run::measuring))
        .then(host::profile::thread_cpu_time_ns)
        .transpose()
        .map_err(|error| error.to_string())?;
        // Step view poses in place while the application state is unchanged.
        if step_due && self.ui.step(now) {
            let step_cpu = step_cpu.filter(|_| {
                let damage = self.ui.damage_list();
                damage.count == 0 && damage.full == 0 && !self.ui.promoted().is_empty()
            });
            let draws = self.draws;
            self.step_draw(window, now)?;
            if let (Some(start), Some(energy)) = (step_cpu, &mut self.energy)
                && draws != self.draws
            {
                let end = host::profile::thread_cpu_time_ns().map_err(|error| error.to_string())?;
                energy.record_composite_cpu(end.saturating_sub(start));
            }
        } else if replay.unwrap_or(changed || repaint_due) {
            if let Some(report) = &mut self.frame_reasons {
                report.build(
                    self.first || resized || preferences_changed,
                    !self.events.is_empty(),
                    player_changed,
                    files_changed || artwork_changed || artwork_updated,
                    self.perf.is_some(),
                );
            }
            self.first = false;
            self.intent_pending_build = false;
            self.progress_draw_at = None;
            let (intent, duration) = self.draw(window, now, &mut frame, false)?;
            #[cfg(target_os = "ios")]
            let intent = {
                let back = self.shell_state.ios_back(&self.ui, self.files.snapshot());
                let native_back = !self
                    .shell_state
                    .ios_interactive_back(&self.ui, self.files.snapshot())
                    && back.is_some();
                pxui_sdl::ios::set_navigation(pxui_sdl::ios::Navigation {
                    scroll_to_top: self.shell_state.can_scroll_to_top(&self.ui),
                    edge_back: native_back,
                });
                intent.or(back.filter(|_| native_back && navigation.edge_back))
            };
            if let Some(intent) = intent
                && let Some(schedule) = self.intent(intent, window, now, duration)?
            {
                return Ok(schedule);
            }
            if let Some(p) = &mut self.perf
                && let Some(schedule) = p.record(
                    frame,
                    &self.ui,
                    &self.artwork,
                    self.file_drop.hovered(),
                    &mut self.graphics_slot,
                    (self.frames, self.draws),
                )?
            {
                if self.frame_reasons.is_some() {
                    p.check_song_indicator_scheduler(self.player.catalog())?;
                }
                return Ok(schedule);
            }
        }
        if let Some(report) = &mut self.frame_reasons {
            report.print(now, self.draws, &self.ui);
        }
        let energy_deadline = if let Some(energy) = &mut self.energy {
            match energy.advance(window, self.player.status(), self.draws, &self.ui)? {
                Schedule::Exit => return Ok(Schedule::Exit),
                Schedule::WaitUntil(at) => at,
                Schedule::NextFrame => Some(now),
            }
        } else {
            None
        };
        let soak_deadline = if let (Some(soak), Some(clock)) = (&mut self.soak, soak_frame) {
            let built = self.frames != previous_frames;
            let drew = self.draws != previous_draws;
            let graphics = self
                .graphics_slot
                .as_mut()
                .ok_or("App graphics have already closed")?;
            let acquire = if drew {
                graphics.acquire_wall()
            } else {
                std::time::Duration::ZERO
            };
            let composited = drew && !self.ui.promoted().is_empty();
            if soak.record(clock, built, drew, composited, acquire)? {
                let matches = graphics
                    .verify_canvas(&self.ui, window.scale() as f32)
                    .map_err(|error| graphics_error(&self.ui, error))?;
                soak.oracle(matches)?;
            }
            match soak.advance(window.time(), self.player.status(), self.draws)? {
                Schedule::Exit => return Ok(Schedule::Exit),
                Schedule::WaitUntil(at) => at,
                Schedule::NextFrame => Some(now),
            }
        } else {
            None
        };
        if replay.is_some() {
            return Ok(Schedule::WaitUntil(energy_deadline));
        }
        let observed_at = if self.smoke { window.time() } else { now };
        if self.smoke
            && !self.player.status().initialized
            && observed_at >= self.smoke_check.deadline()
        {
            return Err("Library initialization timed out during qualification".into());
        }
        if self.smoke
            && self.player.status().initialized
            && !self.player.status().message.is_empty()
        {
            return Err(self.player.status().message.to_string());
        }
        if self.smoke
            && self.player.status().initialized
            && self.smoke_check.observe(
                observed_at,
                self.frames,
                self.draws,
                self.repaint.is_some(),
            )?
        {
            let (frames, draws) = (self.frames, self.draws);
            println!(
                "LocalWave smoke: frames={frames} draws={draws} size={}x{} idle_ms={:.1}",
                self.extent.logical.0,
                self.extent.logical.1,
                self.smoke_check.idle_ms(observed_at)
            );
            self.smoke_finished = true;
            return Ok(Schedule::Exit);
        }
        if self.perf.is_some() {
            return Ok(Schedule::NextFrame);
        }
        #[cfg(target_os = "ios")]
        if self.shell_state.scrolling_to_top() {
            return Ok(Schedule::NextFrame);
        }
        let mut settle = None;
        // a page that went idle in fewer frames (the phone's full-screen player) has drawn too
        let page_idle = self.reference.as_ref().is_some_and(|(draws, changed, _)| {
            *draws == self.draws && observed_at >= *changed + 1.0
        });
        if self.reference_overlay.is_some()
            && (self.draws >= 10 || page_idle)
            && self.player.status().initialized
            && (self.reference_overlay.as_deref() != Some("folder")
                || self.files.snapshot().account.is_some())
        {
            let screen = self.reference_overlay.take().unwrap_or_default();
            self.reference_directory = screen == "folder";
            reference::route(self, &screen, true)?;
            self.intent_pending_build = true;
            self.repaint = Some(now);
            if let Some((_, changed, _)) = &mut self.reference {
                *changed = observed_at;
            }
        }
        if self.reference_seek.is_some() && self.player.status().duration > 0.0 {
            let at = self.reference_seek.take().unwrap_or_default();
            self.player
                .command(Command::Seek(at))
                .map_err(|error| error.to_string())?;
            self.repaint = Some(now);
        }
        let mut reference_ready = false;
        if let Some((draws, changed, printed)) = &mut self.reference {
            if !*printed
                && self.reference_startup.is_some()
                && self.draws > 0
                && self
                    .reference_canvas
                    .is_some_and(|(_, _, scale)| self.ui.density() == scale as f32)
            {
                *printed = true;
                reference_ready = true;
            } else if *draws != self.draws {
                (*draws, *changed) = (self.draws, observed_at);
            } else if !*printed
                && self.reference_startup.is_none()
                && self.draws > 0
                && observed_at >= *changed + 2.0
                && self.reference_overlay.is_none()
                && (!self.reference_directory || self.files.snapshot().directory.is_some())
            {
                *printed = true;
                reference_ready = true;
            }
            settle = (!*printed).then_some(*changed + 2.0);
        }
        if reference_ready {
            if let Some(path) = self.reference_capture.clone() {
                self.capture_reference(window, &path, now)?;
                if self.reference_canvas.is_some() {
                    return Ok(Schedule::Exit);
                }
            }
            println!(
                "LOCALWAVE_REFERENCE_READY={}x{} inset={}",
                self.extent.logical.0,
                self.extent.logical.1,
                self.top_inset.ceil()
            );
        }
        let deadline = if self.smoke {
            let deadline = self.smoke_check.deadline();
            Some(self.repaint.unwrap_or(deadline).min(deadline))
        } else {
            [self.repaint, settle, self.progress_draw_at]
                .into_iter()
                .flatten()
                .reduce(f64::min)
        };
        let progress = self
            .player
            .poll_interval()
            .map(|wait| window.time() + wait.as_secs_f64());
        Ok(Schedule::WaitUntil(
            [deadline, progress, energy_deadline, soak_deadline]
                .into_iter()
                .flatten()
                .min_by(f64::total_cmp),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{files_redraw_needed, progress_deadline, step_due};

    #[test]
    fn files_redraw_gate_wakes_for_banner_transitions_without_idle_redraws() {
        assert!(!files_redraw_needed(false, false, false, true, true));
        assert!(!files_redraw_needed(true, false, false, false, false));
        assert!(files_redraw_needed(true, false, false, false, true));
        assert!(files_redraw_needed(true, false, false, true, true));
        assert!(files_redraw_needed(true, false, false, true, false));
        assert!(files_redraw_needed(true, true, false, false, false));
        assert!(files_redraw_needed(true, false, true, false, false));
    }

    #[test]
    fn playback_updates_share_a_nearby_repaint_and_keep_the_earliest_cutoff() {
        assert_eq!(progress_deadline(1.0, Some(1.03), None), 1.03);
        assert_eq!(progress_deadline(1.02, Some(1.04), Some(1.03)), 1.03);
        assert_eq!(progress_deadline(1.0, Some(1.2), None), 1.05);
        assert_eq!(progress_deadline(1.0, Some(1.0), None), 1.0);
    }

    #[test]
    fn an_applied_intent_requires_a_build_instead_of_a_pose_step() {
        assert!(
            step_due(false, false, true),
            "unchanged animated views may step"
        );
        assert!(
            !step_due(false, true, true),
            "a state change after draw must be built before stepping"
        );
        assert!(!step_due(true, false, true), "replay frames always build");
    }
}
