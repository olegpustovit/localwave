//! The compact navigation gesture keeps the active page and its origin in the same clip.
use super::*;
use crate::motion::Pose;
use pxui::{GestureOpts, ViewTransform};

pub(in crate::shell) fn target(
    ui: &Ui,
    state: &ShellState,
    files: Option<&crate::files::Snapshot>,
) -> Option<Intent> {
    if !state.shortcuts_available()
        || state.selecting
        || state.player_expanded
        || ui.text_input_focused()
        || ui.environment().keyboard_visible != 0
    {
        return None;
    }
    let target = super::super::back_intent(ui, files, state)?;
    if matches!(target, Intent::Files(crate::files::Request::Browse(_)))
        && (!cfg!(any(target_os = "ios", test)) || files?.parent_directory().is_none())
    {
        return None;
    }
    Some(target)
}

pub(super) fn page(
    ui: &mut Ui,
    player: &PlayerView<'_>,
    catalog: &Catalog,
    state: &ShellState,
    width: f32,
    intent: &mut Option<Intent>,
    target: Intent,
    viewport: &Handle,
) -> Handle {
    let waiting = state.compact_folder_pending.get().is_some_and(|revision| {
        matches!(target, Intent::Files(_))
            && player.files.is_some_and(|files| files.revision == revision)
    });
    let opts = if waiting {
        GestureOpts::DEFAULT
    } else {
        GestureOpts::DEFAULT.gliding_back()
    };
    let gesture = ui.gesture(viewport, &opts);
    let touch = ui.edge_back_travel(viewport);
    let progress = if gesture.back_committed || waiting {
        1.0
    } else {
        gesture.back
    };
    let showing_origin = gesture.back_active || gesture.back_committed || waiting;
    if showing_origin {
        let revision = library_revision(player, catalog, state);
        let under = ui.view_of("compact-back-origin", &revision, |ui| {
            let mut preview = ShellState {
                query: state.query,
                find_draft: state.find_draft,
                recent_searches: state.recent_searches,
                album_sort: state.album_sort,
                artist_controls: state.artist_controls,
                skip_compact_entry: true,
                ..ShellState::default()
            };
            match target {
                Intent::ClosePrivacy => {
                    preview.route = state.route;
                    preview.settings_visible = true;
                }
                Intent::CloseSettings => preview.route = state.route,
                Intent::Files(_) => {
                    preview.route = Route::Files;
                    preview.back_folder_origin = true;
                }
                Intent::Back if state.track_info.is_some() => {
                    preview.route = state.route;
                    navigation::Origin::capture(state).restore(&mut preview);
                }
                _ => {
                    preview.route = state.back_route().unwrap_or(state.route);
                    if let Some(origin) = state.history.last() {
                        origin.restore(&mut preview);
                    }
                }
            }
            state.library_tow.swipe_origin(&preview.library_tow, || {
                library_page(ui, player, catalog, &preview, width, &mut None, Key::Id(0));
            });
        });
        ui.paint_only_view(&under);
        let remaining = 1.0 - progress;
        let x = if ui.tokens().reduced_motion {
            0.0
        } else {
            -width * 0.26 * remaining
        };
        let opacity = 1.0 - 0.28 * remaining;
        ui.set_view(
            &under,
            &ViewTransform::DEFAULT.offset(x, 0.0).opacity(opacity),
        );
        #[cfg(debug_assertions)]
        crate::motion::name_reference_transform(
            "page-in",
            &under,
            Pose {
                x,
                opacity,
                ..Pose::REST
            },
        );
        if touch.released
            && touch.release_commits
            && target == Intent::Back
            && state.track_info.is_none()
        {
            state
                .library_tow
                .release_swipe(ui, state.route, ui.rect(viewport), touch.offset);
        }
        if !touch.held && state.library_tow.swiping_back() {
            state.library_tow.hollow(
                ui,
                &under,
                Pose {
                    x,
                    opacity,
                    ..Pose::REST
                },
                None,
            );
        }
    }
    let page = active_page(
        ui,
        player,
        catalog,
        state,
        (width, *viewport),
        intent,
        showing_origin.then_some(width * progress),
    );
    if touch.held {
        state.library_tow.catch_swipe(ui);
    }
    if gesture.back_committed && intent.is_none() {
        if matches!(target, Intent::Files(_)) {
            state
                .compact_folder_pending
                .set(player.files.map(|files| files.revision));
        } else {
            state.compact_back_committed.set(true);
        }
        *intent = Some(target);
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_back_moves_the_page_and_pops_history_once() {
        let catalog = super::super::tests::catalog(60);
        let mut state = ShellState::default();
        state.apply(Intent::Navigate(Route::Artist(0)));
        state.apply(Intent::Navigate(Route::Album(0)));
        let player = PlayerView {
            initialized: true,
            ..Default::default()
        };
        let mut ui = crate::test_ui(pxui::Platform::Apple, Some(18), &[crate::FONT, crate::MONO]);
        ui.set_a11y(true);
        let paint = |ui: &mut Ui, state: &ShellState, time: f64, sample: Option<(u32, f64)>| {
            let touch =
                sample.map(|(phase, x)| pxui::Touch::new(1, 1, [x, 180.0], time, 1.0, phase));
            let event = touch.as_ref().map(|touch| {
                let mut event = pxui::Event::new(pxui::Event::TOUCH);
                event.text.ptr = (touch as *const pxui::Touch).cast();
                event.text.len = std::mem::size_of::<pxui::Touch>();
                event
            });
            let mut intent = None;
            crate::testing::frame(
                ui,
                &pxui::FrameIn::new(390.0, 844.0)
                    .time(time)
                    .events(event.as_slice()),
                &mut |ui| {
                    view(ui, &player, 0.0, &catalog, state, &mut intent);
                },
            )
            .unwrap();
            intent
        };
        let x_of_back = |ui: &Ui| {
            ui.a11y_nodes()
                .iter()
                .rev()
                .find(|node| ui.a11y_name_of(node) == "Back")
                .unwrap()
                .rect
                .x
        };
        paint(&mut ui, &state, 0.0, None);
        paint(&mut ui, &state, 1.0, None);
        let initial_x = x_of_back(&ui);
        assert_eq!(paint(&mut ui, &state, 2.0, Some((0, 25.0))), None);
        assert_eq!(paint(&mut ui, &state, 2.02, Some((1, 29.0))), None);
        assert!((x_of_back(&ui) - initial_x).abs() < 1.0);
        assert_eq!(paint(&mut ui, &state, 2.1, Some((1, 107.0))), None);
        assert!((x_of_back(&ui) - initial_x - 78.0).abs() < 1.0);
        assert_eq!(paint(&mut ui, &state, 2.3, Some((2, 107.0))), None);
        assert_eq!(paint(&mut ui, &state, 3.0, None), None);
        assert_eq!(state.route, Route::Album(0));
        assert!((x_of_back(&ui) - initial_x).abs() < 1.0);
        assert_eq!(paint(&mut ui, &state, 4.0, Some((0, 25.0))), None);
        assert_eq!(paint(&mut ui, &state, 4.02, Some((1, 29.0))), None);
        assert_eq!(paint(&mut ui, &state, 4.1, Some((1, 263.0))), None);
        assert_eq!(paint(&mut ui, &state, 4.3, Some((2, 263.0))), None);
        let back = paint(&mut ui, &state, 5.0, None);
        assert_eq!(back, Some(Intent::Back));
        assert!(state.apply(back.unwrap()));
        assert_eq!(state.route, Route::Artist(0));
        assert!(state.skip_compact_entry);
        assert_eq!(paint(&mut ui, &state, 5.1, None), None);
    }
}
