//! Drive the shipping shell through TF18 transitions on the signed 10k fixture.
use input::{Event, EventText, MouseButton, Touch, TouchPhase};
use lw_ui::{
    Intent, ShellState,
    browse::Sort,
    catalog::{ArtistSort, Catalog, Route},
};
use pxui::{A11yStates, Rect, Ui, ui::Role};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Artist,
    Album,
    Reverse,
    Sidebar,
    Panel,
    Search,
    Lyrics,
    PhonePlayer,
    PhonePage,
    SongsSort,
    ArtistsSort,
}

impl Case {
    pub const ALL: [Self; 11] = [
        Self::Artist,
        Self::Album,
        Self::Reverse,
        Self::Sidebar,
        Self::Panel,
        Self::Search,
        Self::Lyrics,
        Self::PhonePlayer,
        Self::PhonePage,
        Self::SongsSort,
        Self::ArtistsSort,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Artist => "motion-artist",
            Self::Album => "motion-album",
            Self::Reverse => "motion-reverse-130ms",
            Self::Sidebar => "motion-albums-sidebar",
            Self::Panel => "motion-panel-columns",
            Self::Search => "motion-search-panel",
            Self::Lyrics => "motion-lyrics-line",
            Self::PhonePlayer => "motion-phone-player-pull",
            Self::PhonePage => "motion-phone-page",
            Self::SongsSort => "motion-songs-sort",
            Self::ArtistsSort => "motion-artists-sort",
        }
    }

    pub const fn extent(self) -> (i64, i64) {
        if matches!(self, Self::PhonePlayer | Self::PhonePage) {
            (390, 844)
        } else {
            (1440, 872)
        }
    }

    pub fn prepare(self, state: &mut ShellState) {
        let route = match self {
            Self::Artist | Self::ArtistsSort => Route::Artists,
            Self::Album | Self::Reverse | Self::Sidebar | Self::PhonePage => Route::Albums,
            _ => Route::Songs,
        };
        state.apply(Intent::Navigate(route));
        if self == Self::PhonePlayer {
            state.apply(Intent::TogglePlayer);
        }
        if self == Self::Lyrics {
            state.apply(Intent::Lyrics(lw_ui::LyricsAction::Panel(
                lw_ui::NowTab::Lyrics,
            )));
        }
    }

    // Two initial layout frames, then 40-frame cycles. 8 steps put Back exactly 130 ms after
    // the forward movement's first build. Leave ordinary Back a settled forward pose.
    fn phase(index: usize) -> Option<usize> {
        index.checked_sub(2).map(|i| i % 40)
    }

    pub fn time(self, index: usize) -> f64 {
        let (round, phase) = (
            index.saturating_sub(2) / 40,
            Self::phase(index).unwrap_or(0),
        );
        let settle = match self {
            Self::Artist | Self::Album | Self::Panel | Self::Sidebar | Self::PhonePage => {
                2 * round + usize::from(phase >= 18) + usize::from(phase >= 38)
            }
            Self::Reverse => round + usize::from(phase >= 38),
            _ => 0,
        };
        1.0 + index as f64 * 0.01625 + settle as f64 * 0.28
    }

    fn back(self) -> usize {
        if self == Self::Reverse { 10 } else { 22 }
    }

    pub fn sidebar_hidden(self, index: usize) -> bool {
        Self::phase(index).is_some_and(|p| p < 20)
    }

    pub fn action(self, index: usize) -> Option<Intent> {
        let p = Self::phase(index)?;
        match self {
            Self::Artist | Self::Album | Self::Reverse if p == self.back() => Some(Intent::Back),
            Self::Panel if p == 0 || p == 20 => Some(Intent::TogglePanel),
            Self::Search if p == 0 => Some(Intent::ShowCommands),
            Self::Search if p == 32 => Some(Intent::CloseCommands),
            Self::PhonePage if p == 0 => Some(Intent::Navigate(Route::Find)),
            Self::PhonePage if p == 20 => Some(Intent::Navigate(Route::Albums)),
            Self::SongsSort if p == 0 || p == 20 => {
                Some(Intent::SortBy(Some((Sort::Title, p != 0))))
            }
            Self::ArtistsSort if p == 0 || p == 20 => Some(Intent::ArtistSort(
                if p == 0 {
                    ArtistSort::Added
                } else {
                    ArtistSort::Name
                },
                false,
            )),
            _ => None,
        }
    }

    pub fn events(self, index: usize, ui: &Ui, events: &mut Vec<Event>) -> Result<(), String> {
        let Some(p) = Self::phase(index) else {
            return Ok(());
        };
        match self {
            Self::Artist | Self::Album | Self::Reverse if p <= 1 => {
                let name = if self == Self::Artist {
                    "Artist 0"
                } else {
                    "Album 0"
                };
                let rect = node(ui, Role::Button, name)
                    .ok_or_else(|| format!("Motion fixture cannot click {name}"))?;
                // The card's centre lies in its artwork, clear of the separate artist credit link.
                let point = (
                    f64::from(rect.x + rect.w * 0.5),
                    f64::from(rect.y + rect.h * 0.5),
                );
                events.push(Event::PointerMoved(point));
                let button = MouseButton::LeftButton;
                events.push(if p == 0 {
                    Event::PointerPressed(button, point)
                } else {
                    Event::PointerReleased(button, point)
                });
            }
            Self::Search if (17..22).contains(&p) => {
                events.push(Event::TextInput(EventText::from(&"Track"[p - 17..p - 16])));
            }
            Self::PhonePlayer if p <= 10 => {
                events.push(Event::Touch(Touch {
                    device: 1,
                    finger: 1,
                    point: (195.0, 250.0 + 8.0 * p.min(8) as f64),
                    time: self.time(index),
                    pressure: 1.0,
                    phase: match p {
                        0 => TouchPhase::Began,
                        10 => TouchPhase::Cancelled,
                        _ => TouchPhase::Moved,
                    },
                }));
            }
            _ => {}
        }
        Ok(())
    }

    pub fn position(index: usize) -> f64 {
        index as f64 * 0.01625
    }

    // Several short lines cross the real lyric follower at normal playback speed. Even the
    // lyric clock's 150 ms lead crosses a line inside both the warm-up and measured intervals.
    pub const LYRIC_STEP_MS: u64 = 650;
    fn lyric(index: usize) -> usize {
        ((Self::position(index) * 1000.0 + 150.0) as u64 / Self::LYRIC_STEP_MS) as usize
    }

    pub fn first(self, index: usize) -> Option<&'static str> {
        let p = Self::phase(index)?;
        match self {
            Self::Artist | Self::Album | Self::Reverse if p == 2 => Some("open"),
            Self::Artist | Self::Album if p == self.back() => Some("back"),
            Self::Reverse if p == self.back() => Some("reverse"),
            Self::Sidebar | Self::Panel if p == 0 => Some("hide"),
            Self::Sidebar | Self::Panel if p == 20 => Some("show"),
            Self::Search if p == 0 => Some("open"),
            Self::Search if (17..22).contains(&p) => Some("type"),
            Self::Lyrics if Self::lyric(index) != Self::lyric(index - 1) => Some("line-change"),
            Self::PhonePlayer if p == 2 => Some("finger-pull"),
            Self::PhonePlayer if p == 10 => Some("release"),
            Self::PhonePage if p == 0 || p == 20 => Some("slide"),
            Self::ArtistsSort if p == 0 || p == 20 => Some("sort"),
            _ => None,
        }
    }

    pub fn check(
        self,
        index: usize,
        ui: &Ui,
        state: &ShellState,
        catalog: &Catalog,
    ) -> Result<bool, String> {
        let Some(p) = Self::phase(index) else {
            return Ok(false);
        };
        let checkpoint = match self {
            Self::Artist | Self::Album | Self::Reverse if p == 3 => Some((
                matches!(
                    (self, state.route),
                    (Self::Artist, Route::Artist(_))
                        | (Self::Album | Self::Reverse, Route::Album(_))
                ) && state.retains_outgoing_page(),
                "forward movement with the previous page retained",
            )),
            Self::Artist | Self::Album | Self::Reverse if p == self.back() + 1 => Some((
                state.route
                    == if self == Self::Artist {
                        Route::Artists
                    } else {
                        Route::Albums
                    }
                    && state.retains_outgoing_page(),
                "Back with the detail page retained",
            )),
            Self::PhonePage if matches!(p, 2 | 22) => Some((
                state.route == if p == 2 { Route::Find } else { Route::Albums }
                    && ui.output().repaint_at.is_finite(),
                "the slide between phone tabs",
            )),
            Self::PhonePlayer if p == 8 => Some((
                node(ui, Role::Button, "Close now playing").is_some_and(|r| r.y > 67.0),
                "expanded player following the finger",
            )),
            Self::Sidebar if matches!(p, 15 | 35) => Some((
                node(
                    ui,
                    Role::Button,
                    if p == 15 {
                        "Show sidebar"
                    } else {
                        "Hide sidebar"
                    },
                )
                .is_some()
                    && node(ui, Role::Button, "Album 0").is_some(),
                "the sidebar toggle and an Albums grid card",
            )),
            Self::Panel if matches!(p, 3 | 23) => Some((
                state.moving_song_columns(ui.now()),
                "the panel moving the song columns",
            )),
            Self::ArtistsSort if matches!(p, 15 | 35) => Some((
                node(
                    ui,
                    Role::Button,
                    if p == 15 {
                        "Artist 10000"
                    } else {
                        "Artist 00001"
                    },
                )
                .is_some(),
                "the first virtual artist row in the selected order",
            )),
            Self::Search if p == 29 => Some((
                catalog
                    .commands
                    .as_ref()
                    .is_some_and(|results| results.query.as_str() == "Track"),
                "latest typed search reaching the results",
            )),
            Self::Lyrics if self.first(index).is_some() => Some((
                state.followed_lyric() == Some(Self::lyric(index)),
                "synced lyrics displayed during playback",
            )),
            Self::SongsSort if matches!(p, 15 | 35) => Some((
                catalog.view.as_ref().is_some_and(|view| {
                    view.request.sort == Sort::Title && view.request.ascending == (p == 35)
                }),
                "sorted song rows from the catalog worker",
            )),
            _ => None,
        };
        match checkpoint {
            Some((true, _)) => Ok(true),
            Some((false, expected)) => Err(format!(
                "{} missed {expected} at frame {}",
                self.name(),
                index + 1
            )),
            None => Ok(false),
        }
    }
}

fn node(ui: &Ui, role: Role, name: &str) -> Option<Rect> {
    ui.a11y_nodes()
        .iter()
        .find(|node| {
            node.is_role(role)
                && node.states & A11yStates::VISIBLE.bits() != 0
                && ui.a11y_name_of(node) == name
        })
        .map(|node| node.rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_samples_repeat_and_reverse_at_130ms() {
        for case in Case::ALL
            .into_iter()
            .filter(|case| *case != Case::SongsSort)
        {
            let first = (super::super::WARMUP_FRAMES
                ..super::super::WARMUP_FRAMES + super::super::MEASURED_FRAMES)
                .filter(|&frame| case.first(frame).is_some())
                .count();
            assert!(
                first >= 2,
                "{} must measure several first frames",
                case.name()
            );
        }
        let case = Case::Reverse;
        assert_eq!(case.first(4), Some("open"));
        assert_eq!(case.action(12), Some(Intent::Back));
        assert!(((case.time(12) - case.time(4)) - 0.130).abs() < 1e-9);
    }
}
