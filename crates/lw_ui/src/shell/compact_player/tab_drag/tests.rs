use super::*;

struct Player {
    ui: Ui,
    state: ShellState,
    catalog: Catalog,
    size: (f32, f32),
    reduced: bool,
}

impl Player {
    fn new(reduced: bool) -> Self {
        let mut scene = Self {
            ui: crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]),
            state: ShellState::default(),
            catalog: crate::tests::prepared(vec![lw_core::Song {
                id: Some(1),
                title: "Sample track".into(),
                artist: "Example artist".into(),
                album: "Example album".into(),
                duration: Some(240.0),
                ..Default::default()
            }]),
            size: (390.0, 844.0),
            reduced,
        };
        scene.ui.set_a11y(true);
        scene.ui.verify_views(false);
        scene.frame(0.0, None);
        scene.state.apply(Intent::TogglePlayer);
        for time in [1.0, 1.7, 1.9] {
            scene.frame(time, None);
        }
        scene
    }

    fn frame(&mut self, time: f64, sample: Option<(TouchPhase, f64, f64)>) -> Option<Intent> {
        let native = sample.map(|(phase, x, y)| Touch {
            device: 1,
            finger: 1,
            point: (x, y),
            pressure: 1.0,
            time,
            phase,
        });
        let wire = native
            .map(|t| pxui::Touch::new(1, 1, [t.point.0, t.point.1], time, 1.0, t.phase.code()));
        let event = wire.as_ref().map(|t| {
            let mut event = pxui::Event::new(pxui::Event::TOUCH);
            event.text.ptr = (t as *const pxui::Touch).cast();
            event.text.len = std::mem::size_of::<pxui::Touch>();
            event
        });
        let player = PlayerView {
            current_id: Some(1),
            title: "Sample track",
            initialized: true,
            duration: 240.0,
            ..Default::default()
        };
        self.state
            .phone_player_input(native.map(Event::Touch).as_slice(), self.size.0);
        let mut intent = None;
        crate::testing::frame(
            &mut self.ui,
            &pxui::FrameIn::new(self.size.0, self.size.1)
                .time(time)
                .reduced_motion(self.reduced)
                .events(event.as_slice()),
            &mut |ui| shell(ui, &player, 42.0, &self.catalog, &self.state, &mut intent),
        )
        .unwrap();
        intent
    }

    fn touch(&mut self, time: f64, phase: TouchPhase, x: f64, y: f64) -> Option<Intent> {
        self.frame(time, Some((phase, x, y)))
    }

    fn swipe(
        &mut self,
        t: f64,
        left: bool,
        travel: f64,
        timing: (f64, f64),
        end: TouchPhase,
    ) -> Option<Intent> {
        let (x, dir) = if left { (320.0, -1.0) } else { (60.0, 1.0) };
        self.touch(t, TouchPhase::Began, x, 230.0);
        self.touch(t + timing.0 * 0.5, TouchPhase::Moved, x + dir * 9.0, 230.0);
        self.touch(
            t + timing.0,
            TouchPhase::Moved,
            x + dir * (9.0 + travel),
            230.0,
        );
        self.touch(
            t + timing.0 + timing.1,
            end,
            x + dir * (9.0 + travel),
            230.0,
        )
    }

    fn assert_tab(&self, label: &str) {
        assert!(
            self.ui
                .a11y_nodes()
                .iter()
                .any(|node| node.is_role(Role::Button) && self.ui.a11y_name_of(node) == label),
            "missing {label} tab control"
        );
    }
}

#[test]
fn phone_player_swipe_commits_cancels_and_carries_release_speed() {
    let mut scene = Player::new(false);
    let lyrics = Intent::Lyrics(LyricsAction::Phone(NowTab::Lyrics));
    let into = Intent::Lyrics(LyricsAction::Phone(NowTab::Info));
    assert_eq!(
        scene.swipe(2.0, true, 178.0, (0.25, 0.12), TouchPhase::Ended),
        Some(lyrics.clone())
    );
    scene.state.apply(lyrics);
    scene.frame(3.0, None);
    scene.assert_tab("Cover");
    scene.assert_tab("Info");

    scene.touch(3.2, TouchPhase::Began, 300.0, 230.0);
    scene.touch(3.32, TouchPhase::Moved, 291.0, 230.0);
    scene.touch(3.42, TouchPhase::Moved, 174.0, 230.0);
    let hand = scene
        .state
        .playback
        .phone_tab_drag
        .borrow()
        .hand
        .expect("horizontal drag");
    assert!((hand.marker().unwrap() - 1.3).abs() < 0.001);
    assert_eq!(scene.touch(3.55, TouchPhase::Ended, 174.0, 230.0), None);
    scene.frame(4.2, None);
    assert_eq!(scene.state.playback.phone, NowTab::Lyrics);
    assert_eq!(
        scene.swipe(4.4, true, 200.0, (0.1, 0.02), TouchPhase::Cancelled),
        None
    );
    scene.frame(5.2, None);
    assert_eq!(
        scene.swipe(5.4, true, 68.0, (0.027, 0.01), TouchPhase::Ended),
        Some(into.clone())
    );
    scene.state.apply(into);
    scene.frame(6.1, None);
    assert_eq!(scene.state.playback.phone, NowTab::Info);
    assert_eq!(
        scene.swipe(6.2, true, 200.0, (0.14, 0.02), TouchPhase::Ended),
        None
    );
    assert!(scene.state.playback.phone_tab_drag.borrow().hand.is_none());
}

#[test]
fn phone_player_tab_tap_takes_over_a_returning_swipe() {
    let mut scene = Player::new(false);
    scene
        .state
        .apply(Intent::Lyrics(LyricsAction::Phone(NowTab::Lyrics)));
    scene.frame(2.0, None);
    scene.frame(2.8, None);
    scene.swipe(3.0, true, 104.0, (0.2, 0.12), TouchPhase::Ended);
    scene.frame(3.42, None);
    scene
        .state
        .apply(Intent::Lyrics(LyricsAction::Phone(NowTab::Info)));
    scene.frame(3.46, None);
    let drag = scene.state.playback.phone_tab_drag.borrow();
    let settle = drag.settling.as_ref().expect("settling tab swipe");
    assert!(settle.commit && settle.pose.to == NowTab::Info);
    assert!(settle.glide.at(0.0).place > 0.0);
}

#[test]
fn phone_player_swipe_uses_the_same_release_distance_on_the_short_phone() {
    let mut scene = Player::new(false);
    scene.size = (375.0, 667.0);
    scene.frame(2.0, None);
    scene.frame(2.7, None);
    assert_eq!(
        scene.swipe(3.0, true, 172.0, (0.25, 0.12), TouchPhase::Ended),
        None
    );
    scene.frame(4.0, None);
    assert_eq!(
        scene.swipe(4.1, true, 176.0, (0.25, 0.12), TouchPhase::Ended),
        Some(Intent::Lyrics(LyricsAction::Phone(NowTab::Lyrics)))
    );
}

#[test]
fn phone_player_swipe_yields_to_vertical_travel_and_the_scrubber() {
    let mut scene = Player::new(false);
    scene.touch(2.0, TouchPhase::Began, 180.0, 230.0);
    scene.touch(2.12, TouchPhase::Moved, 171.0, 420.0);
    assert!(scene.state.playback.phone_tab_drag.borrow().hand.is_none());
    // The vertical gesture still closes the player even after a later sideways movement.
    scene.touch(2.22, TouchPhase::Moved, 45.0, 700.0);
    scene.touch(2.30, TouchPhase::Ended, 45.0, 700.0);
    assert_eq!(scene.frame(3.0, None), Some(Intent::TogglePlayer));

    let mut scene = Player::new(false);
    scene
        .state
        .apply(Intent::Lyrics(LyricsAction::Phone(NowTab::Lyrics)));
    scene.frame(2.0, None);
    scene.frame(2.8, None);
    // A touch in the system Back margin cannot select the preceding player tab.
    scene.touch(2.82, TouchPhase::Began, 12.0, 230.0);
    scene.touch(2.85, TouchPhase::Moved, 220.0, 230.0);
    assert_eq!(scene.touch(2.88, TouchPhase::Ended, 220.0, 230.0), None);
    assert!(scene.state.playback.phone_tab_drag.borrow().hand.is_none());
    let scrub = scene
        .ui
        .a11y_nodes()
        .iter()
        .find(|node| {
            node.is_role(Role::Slider) && scene.ui.a11y_name_of(node) == "Playback position"
        })
        .expect("lyrics scrubber")
        .rect;
    let y = f64::from(scrub.y + scrub.h / 2.0);
    let x = f64::from(scrub.x + scrub.w * 0.2);
    let end = f64::from(scrub.x + scrub.w * 0.8);
    scene.touch(3.0, TouchPhase::Began, x, y);
    scene.touch(3.12, TouchPhase::Moved, end, y);
    assert!(
        matches!(scene.touch(3.15, TouchPhase::Ended, end, y), Some(Intent::SeekFraction(p)) if p > 0.7)
    );
    assert!(scene.state.playback.phone_tab_drag.borrow().hand.is_none());
}

#[test]
fn phone_player_swipe_preserves_the_lyrics_scroll_on_cancel() {
    use std::sync::Arc;
    let mut scene = Player::new(false);
    Arc::make_mut(&mut Arc::make_mut(&mut scene.catalog.library).discovery)
        .lyrics
        .insert(
            1,
            Arc::new(lw_core::discovery::Lyrics::Plain(
                (0..80).map(|i| format!("Example lyric {i:02}\n")).collect(),
            )),
        );
    scene
        .state
        .apply(Intent::Lyrics(LyricsAction::Phone(NowTab::Lyrics)));
    scene.frame(2.0, None);
    scene.frame(2.7, None);
    let line = |ui: &Ui, name| {
        ui.a11y_nodes()
            .iter()
            .find(|node| ui.a11y_name_of(node) == name)
            .map(|node| node.rect.y)
    };
    assert!(line(&scene.ui, "Example lyric 00").is_some());
    scene.touch(3.0, TouchPhase::Began, 120.0, 540.0);
    scene.touch(3.2, TouchPhase::Moved, 115.0, 222.0);
    scene.touch(3.4, TouchPhase::Ended, 115.0, 222.0);
    scene.frame(4.0, None);
    assert!(line(&scene.ui, "Example lyric 00").is_none());
    let y = line(&scene.ui, "Example lyric 17").expect("lyrics scrolled");
    assert_eq!(
        scene.swipe(4.1, true, 104.0, (0.25, 0.12), TouchPhase::Ended),
        None
    );
    scene.frame(5.2, None);
    assert_eq!(line(&scene.ui, "Example lyric 17"), Some(y));
    assert!(line(&scene.ui, "Example lyric 00").is_none());
}

#[test]
fn phone_player_swipe_reduced_motion_and_warm_frames() {
    let mut reduced = Player::new(true);
    assert_eq!(
        reduced.swipe(2.0, true, 55.0, (0.02, 0.01), TouchPhase::Ended),
        None
    );
    let lyrics = Intent::Lyrics(LyricsAction::Phone(NowTab::Lyrics));
    assert_eq!(
        reduced.swipe(3.0, true, 66.0, (0.3, 0.15), TouchPhase::Ended),
        Some(lyrics.clone())
    );
    assert!(
        reduced
            .state
            .playback
            .phone_tab_drag
            .borrow()
            .settling
            .is_none()
    );

    mem_sys::set_peer(pxui::library_counter);
    let mut scene = Player::new(false);
    let sweeps = [
        (true, Some(NowTab::Lyrics)),
        (true, None),
        (true, Some(NowTab::Info)),
        (false, Some(NowTab::Lyrics)),
        (false, Some(NowTab::Cover)),
    ];
    for (round, (left, to)) in sweeps
        .into_iter()
        .cycle()
        .take(2 * sweeps.len())
        .enumerate()
    {
        let t = 4.0 + round as f64 * 2.0;
        let (x, sign) = if left { (300.0, -1.0) } else { (90.0, 1.0) };
        let travel = if to.is_some() { 195.0 } else { 110.0 };
        for (dt, sample) in [
            (0.0, Some((TouchPhase::Began, x, 230.0))),
            (0.16, Some((TouchPhase::Moved, x + sign * 10.0, 230.0))),
            (0.25, Some((TouchPhase::Moved, x + sign * travel, 230.0))),
            (0.37, Some((TouchPhase::Ended, x + sign * travel, 230.0))),
            (0.43, None),
            (0.49, None),
            (0.62, None),
            (0.99, None),
        ] {
            mem_sys::local_reset();
            let intent = scene.frame(t + dt, sample);
            assert_eq!(
                intent,
                sample
                    .filter(|(phase, _, _)| *phase == TouchPhase::Ended)
                    .and_then(|_| to.map(|tab| Intent::Lyrics(LyricsAction::Phone(tab))))
            );
            if let Some(intent) = intent {
                scene.state.apply(intent);
            }
            if round >= sweeps.len() {
                assert_eq!(
                    mem_sys::local_alloc_count(),
                    0,
                    "warm swipe frame {round} at {dt}"
                );
            }
        }
    }
}
