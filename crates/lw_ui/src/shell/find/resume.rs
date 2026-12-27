//! Keep the last real positions observed while this player session was running.
use super::super::*;
use std::cell::Cell;

#[derive(Clone, Copy, Default)]
pub(in crate::shell) struct Listening {
    pub song: i64,
    pub position: f64,
    pub duration: f64,
    age_days: u32,
    stamp: [u8; 24],
    stamp_len: u8,
    stopped: [u8; 32],
    stopped_len: u8,
}

impl Listening {
    pub fn stopped(&self) -> &str {
        std::str::from_utf8(&self.stopped[..self.stopped_len as usize]).unwrap_or_default()
    }

    pub fn remaining(&self) -> &str {
        std::str::from_utf8(&self.stamp[..self.stamp_len as usize]).unwrap_or_default()
    }
}

#[derive(Default)]
pub(in crate::shell) struct ResumeHistory {
    last: Cell<Option<Listening>>,
    recent: Cell<[Listening; 4]>,
}

impl ResumeHistory {
    pub fn observe(&self, song: Option<i64>, position: f64, duration: f64) {
        let next = song.map(|song| Listening {
            song,
            position,
            duration,
            ..Default::default()
        });
        let previous = self.last.replace(next);
        if let Some(previous) = previous
            && Some(previous.song) != song
        {
            self.remember(previous);
        }
    }

    fn remember(&self, mut listening: Listening) {
        if !listening.position.is_finite() || !listening.duration.is_finite() {
            return;
        }
        let mut recent = self.recent.get();
        let index = recent.iter().position(|old| old.song == listening.song);
        if listening.position <= 0.0 || listening.position + 1.0 >= listening.duration {
            if let Some(index) = index {
                recent[index..].rotate_left(1);
                recent[3] = Listening::default();
            }
        } else {
            let remaining = (listening.duration - listening.position).floor() as u64;
            listening.stamp_len = stack_fmt(
                &mut listening.stamp,
                format_args!("-{}:{:02}", remaining / 60, remaining % 60),
            )
            .len() as u8;
            let at = listening.position.floor() as u64;
            let end = listening.duration.floor() as u64;
            let (start_min, start_sec, end_min, end_sec) = (at / 60, at % 60, end / 60, end % 60);
            let stopped = &mut listening.stopped;
            listening.stopped_len = match listening.age_days {
                0 => stack_fmt(
                    stopped,
                    format_args!("{start_min}:{start_sec:02} of {end_min}:{end_sec:02}, today"),
                ),
                1 => stack_fmt(
                    stopped,
                    format_args!("{start_min}:{start_sec:02} of {end_min}:{end_sec:02}, yesterday"),
                ),
                days => stack_fmt(
                    stopped,
                    format_args!(
                        "{start_min}:{start_sec:02} of {end_min}:{end_sec:02}, {days} days ago"
                    ),
                ),
            }
            .len() as u8;
            recent[..=index.unwrap_or(3)].rotate_right(1);
            recent[0] = listening;
        }
        self.recent.set(recent);
    }

    pub fn rows(
        &self,
        catalog: &Catalog,
        player: &PlayerView<'_>,
    ) -> impl Iterator<Item = (Listening, usize)> {
        self.recent.get().into_iter().filter_map(|row| {
            if row.song == 0 || player.current_id == Some(row.song) {
                return None;
            }
            Some((row, catalog.row_index(row.song)?))
        })
    }
}

impl ShellState {
    /// Adds a position from this listener's playback session.
    pub fn remember_listening(&mut self, song: i64, position: f64, duration: f64, age_days: u32) {
        self.listening.remember(Listening {
            song,
            position,
            duration,
            age_days,
            ..Default::default()
        });
        self.revision = self.revision.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_tracks_disappear_and_the_latest_partial_play_wins() {
        let history = ResumeHistory::default();
        history.observe(Some(10), 30.0, 60.0);
        history.observe(Some(20), 12.0, 70.0);
        history.observe(Some(30), 10.0, 11.0);
        history.observe(Some(10), 40.0, 60.0);
        history.observe(None, 0.0, 0.0);
        let recent = history.recent.get();
        assert_eq!(recent.map(|row| row.song), [10, 20, 0, 0]);
        assert_eq!(recent[0].position, 40.0);
        assert_eq!(recent[0].remaining(), "-0:20");
        assert_eq!(recent[0].stopped(), "0:40 of 1:00, today");
        history.observe(Some(10), 59.0, 60.0);
        history.observe(None, 0.0, 0.0);
        assert_eq!(history.recent.get().map(|row| row.song), [20, 0, 0, 0]);
    }
}
