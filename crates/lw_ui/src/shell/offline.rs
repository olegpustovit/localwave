use super::*;

const INVERSE: States = States::of(INK_FILL);

pub(super) fn enter(ui: &mut Ui, bar: &Handle) {
    let timing = crate::motion::ENTER;
    if ui.state(bar, 0) != 0 {
        return;
    }
    ui.set_state(bar, 1);
    if !ui.tokens().reduced_motion {
        ui.animate_keys(
            bar,
            &[
                Keyframe::offset(0.0, 0.0, 12.0),
                Keyframe::opacity(0.0, 0.0),
                Keyframe::offset(timing.seconds, 0.0, 0.0).curve(timing.curve()),
                Keyframe::opacity(timing.seconds, 1.0).curve(timing.curve()),
            ],
            &pxui::Keyframes::DEFAULT,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Offline {
    Simulated,
    Server(crate::files::Location),
}

impl Offline {
    pub(super) fn from(player: &PlayerView<'_>) -> Option<Self> {
        if player.settings.simulate_no_network {
            return Some(Self::Simulated);
        }
        let files = player.files?;
        Some(Self::Server(crate::files::Location {
            user: files.account?,
            source: files.unreachable_server?,
            parent: None,
        }))
    }

    pub(super) fn text(self, compact: bool) -> &'static str {
        match (self, compact) {
            (Self::Simulated, true) => "You’re offline · cloud songs are skipped",
            (Self::Simulated, false) => "You’re offline",
            (Self::Server(_), true) => "Server unreachable · on-device songs still play",
            (Self::Server(_), false) => "Server unreachable",
        }
    }

    pub(super) fn action(self) -> (&'static str, Intent) {
        match self {
            Self::Simulated => (
                "Go online",
                Intent::Setting(lw_core::preferences::Change::ToggleNoNetwork),
            ),
            Self::Server(location) => (
                "Try again",
                Intent::Files(crate::files::Request::Rescan(location)),
            ),
        }
    }

    pub(super) fn recover(self, state: &ShellState, action: Intent, intent: &mut Option<Intent>) {
        state.network_recovery_pressed.set(self == Self::Simulated);
        *intent = Some(action);
    }

    pub(super) fn deck(self, ui: &mut Ui, state: &ShellState, intent: &mut Option<Intent>) {
        let (title, action) = self.action();
        let bar = ui.view_of("offline-deck", &self, |ui| {
            ui.row(
                Node::row()
                    .w(Size::Grow)
                    .h_px(44.0)
                    .align(Align::Center)
                    .padding(Edges::ZERO.l(16.0))
                    .gap(12.0)
                    .look(INK_FILL),
                |ui| {
                    ui.label(self.text(true), TEXT_13.grow().color(PAPER));
                    let link = pxui::Button::DEFAULT
                        .variant(variant::LINK)
                        .size(Size::Fit, Size::Px(44.0))
                        .pad(Edges::new(16.0, 0.0, 16.0, 0.0))
                        .label(TEXT_13.color(PAPER))
                        .look(&INVERSE);
                    if ui.button("retry-network", title, &link).clicked {
                        self.recover(state, action, intent);
                    }
                },
            );
        });
        enter(ui, &bar);
    }
}
