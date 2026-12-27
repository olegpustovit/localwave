//! The window host under one set of names: pxui_sdl on Apple, pxui_wayland on Linux.
//!
//! The Linux loop keeps pxui_sdl's callback contract. It sends `Frame` only when the compositor
//! invites one (no wl_surface.frame callback in flight) and `Control` while the window is hidden or
//! gets no callbacks, so an idle or covered window draws nothing. Input that arrives while a frame is
//! in flight is buffered: the native wait returns at once while events are queued.
#[cfg(any(target_os = "macos", target_os = "ios"))]
pub use apple::*;
#[cfg(target_os = "linux")]
pub use linux::*;

/// Picker grants for tests. Only Apple selections carry an access scope whose use can be counted.
#[cfg(test)]
pub(crate) mod test_grants {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub use sdl3_sys::test_util::file_selection;

    #[cfg(target_os = "linux")]
    pub fn file_selection(
        path: &std::path::Path,
    ) -> std::io::Result<(pxui_host::FileSelection, usize)> {
        Ok((path.to_owned().into(), 0))
    }

    /// The last grant used was `identity`, after `calls` balanced uses in all.
    pub fn assert_used(identity: usize, calls: u32) {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        {
            let (seen, used, starts, stops) = sdl3_sys::test_util::file_selection_status();
            assert_eq!((seen, used), (identity, calls));
            assert_eq!(starts, stops);
        }
        #[cfg(target_os = "linux")]
        let _ = (identity, calls);
    }

    pub fn assert_unused() {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        assert_eq!(sdl3_sys::test_util::file_selection_status().1, 0);
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
mod apple {
    pub use mem_sys::profile;
    #[cfg(target_os = "macos")]
    pub use pxui_host::Accessibility;
    pub use pxui_sdl::app::{Schedule, Signal, run_with_density};
    pub use pxui_sdl::{
        DialogFilter, DialogKind, Extent, Preferences, PreferencesSnapshot, Window, wake,
    };

    pub fn pump(
        platform: &mut pxui_host::Platform,
        window: &mut Window,
        events: &mut Vec<input::Event>,
    ) -> Result<bool, pxui::Error> {
        platform.pump(window, events)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use input::Event;
    pub use pxui_wayland::{DialogFilter, DialogKind, Extent};
    use std::{cell::Cell, rc::Rc, sync::Mutex};

    /// How long a frame callback may be late before the window counts as covered.
    const STALLED_AFTER: f64 = 0.25;

    static WAKER: Mutex<Option<pxui_wayland::Waker>> = Mutex::new(None);

    /// Interrupts the open window's wait from any thread; false without a window.
    pub fn wake() -> bool {
        let waker = WAKER.lock().unwrap_or_else(|error| error.into_inner());
        waker.as_ref().map(pxui_wayland::Waker::wake).is_some()
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Signal {
        Initialize,
        Frame,
        Paused,
        Resumed,
        LowMemory,
        Finish,
        /// Services workers and deadlines while drawing is suspended.
        Control,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Schedule {
        NextFrame,
        WaitUntil(Option<f64>),
        Exit,
    }

    pub type Callback = dyn FnMut(&mut Window, Signal) -> Result<Schedule, String>;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct PreferencesSnapshot {
        pub appearance: u32,
        pub reduced_motion: u32,
        pub overlay_scrollers: u32,
    }
    impl Default for PreferencesSnapshot {
        fn default() -> Self {
            Self {
                appearance: 0,
                reduced_motion: 0,
                overlay_scrollers: 1,
            }
        }
    }

    /// The desktop portal's settings, refreshed by each pump.
    pub struct Preferences(Rc<Cell<PreferencesSnapshot>>);
    impl Preferences {
        pub fn snapshot(&self) -> PreferencesSnapshot {
            self.0.get()
        }
    }

    /// The AT-SPI bridge. pxui_host's own hides whether an action arrived, which an idle app must build
    /// for, and names every application "pxui_host".
    pub struct Accessibility {
        bridge: Option<pxui::A11yBridge>,
        revision: Option<u64>,
    }
    impl Accessibility {
        /// Without an accessibility bus the app runs with the tree off.
        pub fn open(window: &mut Window) -> Result<Self, pxui::Error> {
            let bridge = pxui::A11yBridge::connect("LocalWave");
            if let Some(bridge) = &bridge {
                window.native.set_wake_fd(bridge.fd());
            }
            Ok(Self {
                bridge,
                revision: None,
            })
        }

        /// Publishes the last built tree and injects the client's actions. True when they need a frame.
        /// Call for every signal: unread requests keep the window awake.
        pub fn frame(&mut self, window: &mut Window, ui: &mut pxui::Ui) -> bool {
            let surface = pxui::A11yAction::default().surface;
            let Some(bridge) = &mut self.bridge else {
                return false;
            };
            ui.set_a11y(true);
            let tree = ui.output().a11y;
            if self.revision != Some(tree.revision) && bridge.update(surface, &tree) {
                self.revision = Some(tree.revision);
            }
            let mut acted = false;
            let alive = bridge.pump(&mut |mut action| {
                action.surface = surface;
                ui.inject_a11y(&[action]);
                acted = true;
            });
            if !alive {
                window.native.set_wake_fd(-1);
                ui.set_a11y(false);
                self.bridge = None;
            }
            acted
        }
    }

    /// shortcut: no CPU clock, so the performance workloads stay on macOS; add one to qualify Linux.
    pub mod profile {
        use std::io;
        pub fn thread_cpu_time_ns() -> io::Result<u64> {
            Err(io::Error::from(io::ErrorKind::Unsupported))
        }
        pub fn ui_thread_priority() -> io::Result<()> {
            Ok(())
        }
        pub struct FrameInterval;
        impl FrameInterval {
            pub fn begin(_: u64) -> Self {
                Self
            }
            pub fn finish(self, _: u64, _: u64) {}
        }
    }

    pub struct Window {
        native: pxui_wayland::Window,
        queued: Vec<Event>,
        open: bool,
        stalled: bool,
        dialogs: Vec<(i64, Vec<String>)>,
        preferences: Rc<Cell<PreferencesSnapshot>>,
    }
    impl std::ops::Deref for Window {
        type Target = pxui_wayland::Window;
        fn deref(&self) -> &Self::Target {
            &self.native
        }
    }
    impl std::ops::DerefMut for Window {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.native
        }
    }

    impl Window {
        pub fn open_with(
            title: &str,
            width: i64,
            height: i64,
            vsync: bool,
            hidden: bool,
            high_density: bool,
        ) -> Result<Self, String> {
            let native =
                pxui_wayland::Window::open_with(title, width, height, vsync, hidden, high_density)?;
            *WAKER.lock().unwrap_or_else(|error| error.into_inner()) = Some(native.waker());
            Ok(Self {
                native,
                queued: Vec::with_capacity(input::EVENT_RESERVE),
                open: true,
                stalled: false,
                dialogs: Vec::new(),
                preferences: Rc::default(),
            })
        }

        /// The portal monitor wakes the window itself.
        pub fn preferences(&mut self, _: extern "C" fn()) -> Result<Preferences, String> {
            self.refresh_preferences();
            Ok(Preferences(self.preferences.clone()))
        }

        fn refresh_preferences(&mut self) {
            let (appearance, reduced_motion) = self.native.system_preferences();
            self.preferences.set(PreferencesSnapshot {
                appearance,
                reduced_motion: reduced_motion.into(),
                ..Default::default()
            });
        }

        /// A chosen dialog's files, once. The portal's paths are the grants.
        pub fn take_dialog_selection(
            &mut self,
            id: i64,
        ) -> Result<Vec<pxui_host::FileSelection>, String> {
            let index = self
                .dialogs
                .iter()
                .position(|(chosen, _)| *chosen == id)
                .ok_or("Dialog selection is missing, expired or already consumed")?;
            Ok(self
                .dialogs
                .swap_remove(index)
                .1
                .into_iter()
                .map(Into::into)
                .collect())
        }

        pub fn wait(&mut self, deadline: Option<f64>) {
            self.native.wait(deadline);
        }

        /// A lost connection closes the window through `pump`; nothing else fails later.
        pub fn take_failure(&mut self) -> Option<String> {
            None
        }

        /// `repaint_at` already spaces ambient frames.
        pub fn set_repaint_rate(&mut self, _: u32) {}

        /// Wayland cannot unmap a live toplevel; minimised windows get no frames either.
        pub fn hide(&mut self) -> Result<(), String> {
            self.native.minimize()
        }

        /// Waits out the frame in flight. False while the compositor shows nothing.
        fn presentable(&mut self) -> Result<bool, String> {
            let limit = self.time() + STALLED_AFTER;
            while self.open && self.visible()? {
                if self.frame_ready() {
                    self.stalled = false;
                    return Ok(true);
                }
                if self.stalled || self.time() >= limit {
                    self.stalled = true;
                    break;
                }
                self.open &= self.native.pump(&mut self.queued);
                self.native.wait(Some(limit));
            }
            Ok(false)
        }
    }

    pub fn pump(
        platform: &mut pxui_host::Platform,
        window: &mut Window,
        events: &mut Vec<Event>,
    ) -> Result<bool, pxui::Error> {
        events.append(&mut window.queued);
        window.open &= platform.pump(&mut window.native, events)?;
        window.refresh_preferences();
        window.dialogs.clear();
        for event in events.iter() {
            if let Event::FileDialog {
                id,
                result: Ok(paths),
            } = event
            {
                window.dialogs.push((*id, paths.clone()));
            }
        }
        Ok(window.open)
    }

    /// Finish and captured resource destruction precede window destruction, including callback errors.
    pub fn run_with_density(
        title: &str,
        width: i64,
        height: i64,
        high_density: bool,
        callback: Box<Callback>,
    ) -> Result<(), String> {
        let mut window = Window::open_with(title, width, height, true, false, high_density)?;
        // Callback-owned graphics must unwind before the Wayland window and connection.
        let mut callback = callback;
        let result = run(&mut window, &mut *callback);
        let finish = callback(&mut window, Signal::Finish);
        drop(callback);
        let destroyed = window.destroy();
        result.and(finish.map(|_| ())).and(destroyed)
    }

    fn run(window: &mut Window, callback: &mut Callback) -> Result<(), String> {
        let mut next = callback(window, Signal::Initialize)?;
        loop {
            match next {
                Schedule::Exit => return Ok(()),
                Schedule::WaitUntil(Some(at)) if !at.is_finite() => {
                    return Err("Repaint deadline must be finite".into());
                }
                Schedule::WaitUntil(at) => window.wait(at),
                Schedule::NextFrame => {}
            }
            if window.presentable()? {
                next = callback(window, Signal::Frame)?;
                continue;
            }
            next = callback(window, Signal::Control)?;
            if next == Schedule::Exit {
                return Ok(());
            }
            // A Control callback can consume the wake that made the window visible.
            if window.visible()? && window.frame_ready() {
                next = Schedule::NextFrame;
            } else if next == Schedule::NextFrame {
                next = Schedule::WaitUntil(None);
            }
        }
    }

    #[cfg(test)]
    #[test]
    fn callback_resources_drop_before_wayland_even_during_unwind() {
        if std::env::var_os("LOCALWAVE_TEST_COMPOSITOR").as_deref() != Some("1".as_ref()) {
            println!(
                "RAYS_TEST_SKIP: set LOCALWAVE_TEST_COMPOSITOR=1 inside a headless compositor"
            );
            return;
        }
        struct WindowUser {
            layer: Option<pxui_wayland::Token>,
            live_at_drop: Rc<Cell<Option<bool>>>,
        }
        impl WindowUser {
            fn attach(&mut self, layer: pxui_wayland::Token) {
                self.layer = Some(layer);
            }
        }
        impl Drop for WindowUser {
            fn drop(&mut self) {
                self.live_at_drop
                    .set(self.layer.as_ref().map(pxui_wayland::Token::alive));
            }
        }
        let live_at_drop = Rc::new(Cell::new(None));
        let mut resource = WindowUser {
            layer: None,
            live_at_drop: live_at_drop.clone(),
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_with_density(
                "Wayland teardown test",
                320,
                480,
                false,
                Box::new(move |window, signal| {
                    if signal == Signal::Initialize {
                        resource.attach(window.token()?);
                        return Ok(Schedule::NextFrame);
                    }
                    panic!("test callback unwinding");
                }),
            )
        }));
        assert_eq!(
            result.unwrap_err().downcast_ref::<&str>(),
            Some(&"test callback unwinding")
        );
        assert_eq!(
            live_at_drop.get(),
            Some(true),
            "the callback's surface must retire before the window invalidates its token"
        );
    }
}
