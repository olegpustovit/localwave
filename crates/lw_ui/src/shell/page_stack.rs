//! Retains inert pages for history travel and compact tab switches.
use super::*;
use crate::motion::{Glide, Pose, REDUCED, SHORT, TOW, Timing, window};
use std::cell::Cell;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Place(
    Route,
    bool,
    bool,
    Option<(crate::files::Location, Option<i64>)>,
);

#[derive(Clone, Copy)]
struct Page {
    place: Place,
    slot: bool,
    view: Handle,
}

#[derive(Clone, Copy)]
struct Travel {
    outgoing: Page,
    at: f64,
    sheet: Glide,
    paper: Glide,
    back: bool,
    find_tab: bool,
}

#[derive(Default)]
pub(super) struct Pages {
    current: Cell<Option<Page>>,
    travel: Cell<Option<Travel>>,
    album_gallery: Cell<Option<Page>>,
    navigation: Cell<Option<bool>>,
    other_tab: Cell<Option<Page>>,
    live_pose: Cell<Option<Pose>>,
    folder: Cell<Option<(crate::files::Location, Option<i64>)>>,
    skip_folder: Cell<bool>,
    folder_entry: Cell<Option<u64>>,
    folder_overview_return: Cell<Option<u64>>,
    artist_filters: Cell<Option<Handle>>,
    artist_modes: Cell<Option<Handle>>,
}

impl Pages {
    pub(super) fn travelling(&self) -> bool {
        self.travel.get().is_some()
    }

    pub(super) fn navigate(&self, back: bool, swipe: bool) {
        self.navigation.set((!swipe).then_some(back));
    }

    pub(super) fn entering_find(&self) -> bool {
        self.travel.get().is_some_and(|travel| travel.find_tab)
    }

    pub(super) fn folder(&self, directory: Option<&crate::files::Directory>, swipe: bool) {
        self.folder.set(directory.map(|dir| (dir.location, dir.up)));
        self.skip_folder.set(swipe);
    }

    pub(super) fn print_folder_tab(&self, entry: u64) -> bool {
        self.folder_entry.get() != Some(entry)
    }

    pub(super) fn folder_overview_return(&self) -> Option<u64> {
        self.folder_overview_return.get()
    }

    pub(super) fn artist_filters(&self, ui: &mut Ui, view: Handle) {
        self.artist_filters.set(Some(view));
        ui.set_view(&view, &pxui::ViewTransform::DEFAULT.opacity(1.0));
    }

    pub(super) fn artist_modes(&self, ui: &mut Ui, view: Handle) {
        self.artist_modes.set(Some(view));
        ui.set_view(&view, &pxui::ViewTransform::DEFAULT.clip(None));
    }

    pub(super) fn live_pose(&self) -> Pose {
        self.live_pose.get().unwrap_or(Pose::REST)
    }

    pub(super) fn show(
        &self,
        ui: &mut Ui,
        state: &ShellState,
        viewport: (Option<(f32, Handle)>, Option<Rect>),
        held_offset: Option<f32>,
        mut body: impl FnMut(&mut Ui, Key) -> Handle,
    ) -> Handle {
        let (phone, clip) = viewport;
        let width = phone.map(|(width, _)| width);
        if width.is_none() {
            self.other_tab.set(None);
        }
        let folder = if width.is_some() && state.files_visible() {
            self.folder.get()
        } else {
            None
        };
        if folder.is_some() {
            self.folder_entry.set(Some(state.entry_revision));
        }
        let place = Place(
            state.route,
            state.settings_visible,
            state.privacy_visible,
            folder,
        );
        let now = ui.now();
        let still = ui.tokens().reduced_motion;
        let mut slot = false;
        let mut travel = self.travel.get();
        let navigation = self.navigation.take();
        if let Some(old) = self.current.get() {
            slot = old.slot;
            if old.place != place {
                let library =
                    |route| matches!(route, Route::Albums | Route::Artists | Route::Songs);
                let between_tabs = width.is_some()
                    && !old.place.1
                    && !place.1
                    && ((place.0 == Route::Find && library(old.place.0))
                        || (old.place.0 == Route::Find && library(place.0)));
                self.other_tab.set(between_tabs.then_some(old));
                self.album_gallery.set(
                    (phone.is_none()
                        && !still
                        && old.place.0 == Route::Albums
                        && !old.place.1
                        && matches!(place.0, Route::Album(_))
                        && !place.1)
                        .then_some(old),
                );
                let folder_step = old.place.0 == Route::Files
                    && place.0 == Route::Files
                    && !old.place.1
                    && !place.1
                    && old.place.3.map(|(at, _)| at) != place.3.map(|(at, _)| at);
                let overview = width.is_some() && folder_step && place.3.is_none();
                self.folder_overview_return
                    .set((overview && !self.skip_folder.get()).then(|| ui.frame_index()));
                let back_from_folder = folder_step
                    .then(|| {
                        old.place.3.is_some_and(|(previous, up)| {
                            place.3.is_none_or(|(next, _)| {
                                next.source == previous.source && next.parent == up
                            })
                        })
                    })
                    .filter(|_| !self.skip_folder.get());
                if overview && !self.skip_folder.get() {
                    // A Back press to the overview prints the sources in place. The edge gesture
                    // has already shown its destination when it commits.
                    slot = !old.slot;
                }
                let next = navigation.or(back_from_folder).filter(|_| !overview);
                travel = next.and_then(|back| {
                    let deep = folder_step
                        || navigation::parent(if back { old.place.0 } else { place.0 }).is_some();
                    let about = old.place.1 && place.1 && old.place.2 != place.2;
                    let find_tab = !still
                        && width.is_some()
                        && place.0 == Route::Find
                        && !old.place.1
                        && !place.1
                        && !deep
                        && !back;
                    if !deep
                        && !about
                        && !find_tab
                        && (width.is_none() || (old.place.1 == place.1 && old.place.2 == place.2))
                    {
                        return None;
                    }
                    if back
                        && width.is_some()
                        && matches!(old.place.0, Route::Artist(_) | Route::Album(_))
                    {
                        state.library_tow.remember_phone_detail(old.place.0);
                    }
                    if !between_tabs {
                        slot = !old.slot;
                    }
                    let end = if back { 0.0 } else { 1.0 };
                    let sheet = if still {
                        Timing::new(REDUCED, 0.0)
                    } else if find_tab {
                        SHORT
                    } else if back {
                        TOW.quicker(0.86)
                    } else {
                        TOW
                    };
                    let paper = if width.is_none() && !back && !still {
                        SHORT
                    } else {
                        sheet
                    };
                    let (sheet, paper) = match travel.filter(|t| t.outgoing.place == place) {
                        Some(t) => {
                            let elapsed = (now - t.at) as f32;
                            (
                                t.sheet.take_over(elapsed, sheet, end),
                                t.paper.take_over(elapsed, paper, end),
                            )
                        }
                        None => (
                            Glide::new(sheet, 1.0 - end, None, end),
                            Glide::new(paper, 1.0 - end, None, end),
                        ),
                    };
                    Some(Travel {
                        outgoing: old,
                        at: now,
                        sheet,
                        paper,
                        back,
                        find_tab,
                    })
                });
            }
        }
        if held_offset.is_some() {
            travel = None;
        }
        let mut poses = (Pose::REST, Pose::REST);
        if let Some(t) = travel {
            let age = (now - t.at) as f32;
            let p = t.sheet.at(age).place;
            let under = t.paper.at(age).place;
            let about = place.1 && t.outgoing.place.1 && place.2 != t.outgoing.place.2;
            let (low, high) = if t.find_tab {
                (
                    Pose {
                        x: if still {
                            0.0
                        } else {
                            -state.entry_side * 40.0 * p
                        },
                        opacity: 1.0 - window(p, 0.0, 0.4),
                        ..Pose::REST
                    },
                    Pose::REST,
                )
            } else {
                page_poses(width, still, t.back, about, p, under)
            };
            let done = age >= t.sheet.duration().max(t.paper.duration());
            if done {
                travel = None;
            } else {
                poses = if t.back { (high, low) } else { (low, high) };
                ui.request_frame();
            }
        }
        self.travel.set(travel);
        let set = |ui: &mut Ui, view: &Handle, pose: Pose| {
            ui.set_view(
                view,
                &pxui::ViewTransform::DEFAULT
                    .offset(pose.x, pose.y)
                    .opacity(pose.opacity)
                    .clip(clip),
            );
        };
        let old = |ui: &mut Ui, t: Travel| {
            let returning_gallery = self
                .album_gallery
                .get()
                .is_some_and(|page| !still && !t.back && page.place == t.outgoing.place);
            if (poses.0.opacity > 0.0 || returning_gallery)
                && let Some(view) = ui.paint_only_view(&t.outgoing.view)
            {
                set(ui, &view, poses.0);
                if poses.0.opacity <= 0.0 {
                    return;
                }
                if !t.back {
                    state
                        .library_tow
                        .hollow(ui, &view, poses.0, Some(t.outgoing.place.0));
                    if phone.is_some()
                        && t.outgoing.place.0 == Route::Artists
                        && matches!(place.0, Route::Artist(_))
                    {
                        if let Some(filters) = self.artist_filters.get() {
                            ui.set_view(&filters, &pxui::ViewTransform::DEFAULT.opacity(0.0));
                        }
                        if let Some(modes) = self.artist_modes.get() {
                            let mut bounds = ui.local_rect(&modes);
                            bounds.x = 0.0;
                            bounds.w = ui.view_size().width;
                            bounds.h = (bounds.h - 3.0).max(0.0);
                            ui.set_view(&modes, &pxui::ViewTransform::DEFAULT.clip(Some(bounds)));
                        }
                    }
                }
                if let Some((width, viewport)) = phone
                    && t.back
                    && poses.0.x > 0.0
                {
                    sheet_edge(ui, &viewport, poses.0.x);
                    state.library_tow.leave_phone_detail(
                        ui,
                        t.outgoing.place.0,
                        &viewport,
                        poses.0.x,
                        (1.0 - poses.0.x / width).clamp(0.0, 1.0),
                    );
                }
                #[cfg(debug_assertions)]
                crate::motion::name_reference_transform("page-out", &view, poses.0);
            }
        };
        if let Some(t) = travel.filter(|t| !t.back) {
            old(ui, t);
        }
        // Back can restore the same gallery after the outgoing paint has fully faded.
        if travel.is_none()
            && phone.is_none()
            && !still
            && let Some(gallery) = self.album_gallery.get()
            && let Some(view) = ui.paint_only_view(&gallery.view)
        {
            set(
                ui,
                &view,
                Pose {
                    opacity: 0.0,
                    ..Pose::REST
                },
            );
        }
        if let Some(tab) = self.other_tab.get()
            && (travel.is_none() || poses.0.opacity <= 0.0)
        {
            // Keep the inactive tab's paint buffers without exposing its controls.
            if let Some(view) = ui.paint_only_view(&tab.view) {
                set(
                    ui,
                    &view,
                    Pose {
                        opacity: 0.0,
                        ..Pose::REST
                    },
                );
            } else {
                self.other_tab.set(None);
            }
        }
        let key = if width.is_some() && place.0 == Route::Find && !place.1 {
            "compact-find"
        } else {
            match (width.is_some(), slot) {
                (true, false) => "compact-library",
                (true, true) => "compact-library-other",
                (false, false) => "library",
                (false, true) => "library-other",
            }
        };
        let view = body(ui, key.into());
        if let Some(x) = held_offset {
            poses.1.x = x;
            if width.is_some_and(|width| x >= width * 0.996) {
                poses.1.opacity = 0.0;
            }
        }
        set(ui, &view, poses.1);
        self.live_pose.set(Some(poses.1));
        if let Some((_, viewport)) = phone
            && poses.1.x > 0.0
            && poses.1.opacity > 0.0
        {
            sheet_edge(ui, &viewport, poses.1.x);
        }
        #[cfg(debug_assertions)]
        if travel.is_some() || held_offset.is_some() {
            let name = if held_offset.is_some() {
                "page-out"
            } else {
                "page-in"
            };
            crate::motion::name_reference_transform(name, &view, poses.1);
        }
        self.current.set(Some(Page { place, slot, view }));
        if travel.is_some_and(|t| t.back)
            || (held_offset.is_none() && state.library_tow.swiping_back())
        {
            state.library_tow.hollow(ui, &view, poses.1, None);
        }
        if let Some(t) = travel.filter(|t| t.back) {
            old(ui, t);
        }
        view
    }
}

fn sheet_edge(ui: &mut Ui, viewport: &Handle, x: f32) {
    // Draw over both retained sheets and inside their common clip.
    ui.canvas_over(viewport, move |paint, rect| {
        paint.fill(
            Rect::new(rect.x + x - 1.0, rect.y, 1.0, rect.h),
            Fill::new(Rgba::token(LINE)).fractional(),
        );
    });
}

fn page_poses(
    width: Option<f32>,
    reduced: bool,
    back: bool,
    about: bool,
    p: f32,
    under: f32,
) -> (Pose, Pose) {
    if reduced {
        let p = p.clamp(0.0, 1.0);
        return (
            Pose {
                opacity: 1.0 - p,
                ..Pose::REST
            },
            Pose {
                opacity: p,
                ..Pose::REST
            },
        );
    }
    if let Some(width) = width {
        return (
            Pose {
                x: -0.26 * width * under,
                opacity: 1.0 - 0.85 * window(under, 0.0, 0.75),
                ..Pose::REST
            },
            Pose {
                x: width * (1.0 - p),
                ..Pose::REST
            },
        );
    }
    (
        Pose {
            x: if about { -24.0 * under } else { 0.0 },
            y: if about { 0.0 } else { -30.0 * under },
            opacity: 1.0
                - if back {
                    window(under, 0.08, 0.55)
                } else {
                    window(under, 0.0, 0.6)
                },
            ..Pose::REST
        },
        Pose {
            x: if about && back { 32.0 * (1.0 - p) } else { 0.0 },
            opacity: if back { window(p, 0.62, 0.97) } else { 1.0 },
            ..Pose::REST
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delivered_folder_slides_on_phone_but_a_completed_swipe_does_not_repeat() {
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Files));
        let folder = crate::files::Directory {
            location: crate::files::Location {
                user: 1,
                source: 2,
                parent: Some(3),
            },
            ..Default::default()
        };
        let render = |ui: &mut Ui, time| {
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(390.0, 844.0).time(time),
                &mut |ui| {
                    let viewport = ui.node("viewport", Node::stack().w(Size::Grow).h(Size::Grow));
                    ui.within(&viewport, &mut |ui| {
                        state.pages.show(
                            ui,
                            &state,
                            (Some((390.0, viewport)), None),
                            None,
                            |ui, key| {
                                ui.view_of(key, &0, |ui| {
                                    ui.label("Folder", Label::BODY);
                                })
                            },
                        );
                    });
                },
            )
            .unwrap();
        };
        render(&mut ui, 1.0);
        state.pages.folder(Some(&folder), false);
        render(&mut ui, 2.0);
        assert_eq!(state.pages.live_pose().x, 390.0);
        render(&mut ui, 2.06);
        assert!((state.pages.live_pose().x - 390.0 * (1.0 - TOW.progress(0.06, 0.0))).abs() < 0.1);
        render(&mut ui, 2.8);
        state.pages.folder(None, false);
        render(&mut ui, 2.9);
        assert!(!state.pages.travelling());
        assert!(state.pages.folder_overview_return().is_some());
        state.pages.folder(Some(&folder), false);
        render(&mut ui, 2.95);
        state.pages.folder(None, true);
        render(&mut ui, 3.0);
        assert!(!state.pages.travelling());
        assert!(state.pages.folder_overview_return().is_none());
        assert_eq!(state.pages.live_pose().x, 0.0);
    }

    #[test]
    fn changing_to_the_phone_find_tab_keeps_the_old_page_at_zero_ms() {
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let render = |ui: &mut Ui, state: &ShellState, time: f64| {
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(390.0, 844.0).time(time),
                &mut |ui| {
                    let viewport = ui.node("viewport", Node::stack().w(Size::Grow).h(Size::Grow));
                    ui.within(&viewport, &mut |ui| {
                        state.pages.show(
                            ui,
                            state,
                            (Some((390.0, viewport)), None),
                            None,
                            |ui, key| {
                                ui.view_of(key, &0, |ui| {
                                    ui.label("Page", Label::BODY);
                                })
                            },
                        );
                    });
                },
            )
            .unwrap();
        };
        render(&mut ui, &state, 1.0);
        state.apply(Intent::Navigate(Route::Find));
        render(&mut ui, &state, 1.2);
        let travel = state.pages.travel.get().unwrap();
        assert!(travel.find_tab && travel.outgoing.place.0 == Route::Albums);
        assert_eq!(travel.sheet.at(0.0).place, 0.0);
        render(&mut ui, &state, 1.6);
        assert!(!state.pages.entering_find());
    }

    #[test]
    fn phone_history_draws_one_rule_over_the_sliding_sheet() {
        let mut ui = crate::test_ui(pxui::Platform::Apple, None, &[crate::FONT]);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Albums));
        let render = |ui: &mut Ui, state: &ShellState, time: f64, held| {
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(390.0, 844.0).time(time),
                &mut |ui| {
                    let viewport = ui.node("viewport", Node::stack().w_px(390.0).h_px(700.0));
                    ui.within(&viewport, &mut |ui| {
                        state.pages.show(
                            ui,
                            state,
                            (Some((390.0, viewport)), None),
                            held,
                            |ui, key| {
                                ui.view_of(key, &0, |ui| {
                                    ui.node(
                                        "paper",
                                        Node::stack().w(Size::Grow).h(Size::Grow).look(PAPER_FILL),
                                    );
                                })
                            },
                        );
                    });
                },
            )
            .unwrap();
            ui.layers()
                .flat_map(|layer| layer.instances)
                .filter_map(|instance| {
                    let [left, top, right, bottom] = instance.rect;
                    (top == 0.0 && bottom == 700.0 && (right - left - 1.0).abs() < 0.001)
                        .then_some(right)
                })
                .collect::<Vec<_>>()
        };
        assert!(render(&mut ui, &state, 1.0, None).is_empty());
        state.apply(Intent::Navigate(Route::Album(0)));
        render(&mut ui, &state, 2.0, None);
        let edges = render(&mut ui, &state, 2.12, None);
        assert_eq!(edges, [state.pages.live_pose().x]);
        assert!(render(&mut ui, &state, 3.0, None).is_empty());
        assert_eq!(render(&mut ui, &state, 3.1, Some(93.0)), [93.0]);
        assert!(render(&mut ui, &state, 3.2, Some(390.0)).is_empty());
        render(&mut ui, &state, 3.3, None);
        state.apply(Intent::Back);
        render(&mut ui, &state, 4.0, None);
        let edges = render(&mut ui, &state, 4.12, None);
        assert!(matches!(edges.as_slice(), [edge] if *edge > 0.0 && *edge < 390.0));
        assert!(render(&mut ui, &state, 5.0, None).is_empty());
    }

    #[test]
    fn about_steps_sideways_on_desktop_and_takes_the_phone_width() {
        let (settings, about) = page_poses(None, false, true, true, 0.8, 0.5);
        assert_eq!((settings.x, settings.y), (-12.0, 0.0));
        assert!(about.x > 0.0 && about.opacity > 0.0 && about.opacity < 1.0);
        let (settings, about) = page_poses(Some(390.0), false, false, true, 0.5, 0.5);
        assert_eq!(about.x, 195.0);
        assert!((settings.x + 50.7).abs() < 0.01);
    }
}
