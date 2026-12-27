use crate::LibraryRepository;
use lw_sqlite::Value::{Integer, Real};
use lw_sqlite::{Error, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResumePosition {
    pub song: i64,
    pub position: f64,
    pub duration: f64,
    pub age_days: u32,
}

impl LibraryRepository {
    pub fn save_resume(&self, resume: ResumePosition, now: f64) -> Result<()> {
        let ResumePosition {
            song,
            position,
            duration,
            ..
        } = resume;
        if !position.is_finite() || !duration.is_finite() || !now.is_finite() || duration <= 0.0 {
            return Err(Error::invalid("Invalid listening position"));
        }
        if position <= 0.0 || position + 1.0 >= duration {
            self.db
                .execute("DELETE FROM lw_resume WHERE songId=?", &[Integer(song)])?;
        } else {
            self.db.execute(
                "INSERT INTO lw_resume SELECT id,?,?,? FROM songs WHERE id=?
                 ON CONFLICT(songId) DO UPDATE SET position=excluded.position,
                 duration=excluded.duration,updatedAt=excluded.updatedAt",
                &[Real(position), Real(duration), Real(now), Integer(song)],
            )?;
        }
        Ok(())
    }

    pub fn recent_resume(
        &self,
        except: Option<i64>,
        now: f64,
    ) -> Result<[Option<ResumePosition>; 4]> {
        let mut rows = [None; 4];
        let mut i = 0;
        self.db.query(
            "SELECT songId,position,duration,updatedAt FROM lw_resume WHERE ? IS NULL OR songId<>?
             ORDER BY updatedAt DESC,songId DESC LIMIT 4",
            &[except.map_or(lw_sqlite::Value::Null, Integer); 2],
            &mut |row| {
                let age_days = row
                    .real(3)?
                    .map_or(0, |time| ((now - time) / 86_400.0) as u32);
                rows[i] = row.integer(0)?.zip(row.real(1)?).zip(row.real(2)?).map(
                    |((song, position), duration)| ResumePosition {
                        song,
                        position,
                        duration,
                        age_days,
                    },
                );
                i += 1;
                Ok(())
            },
        )?;
        Ok(rows)
    }

    pub fn resume_position(&self, song: i64) -> Result<Option<f64>> {
        let mut position = None;
        self.db.query(
            "SELECT position FROM lw_resume WHERE songId=?",
            &[Integer(song)],
            &mut |row| {
                position = row.real(0)?;
                Ok(())
            },
        )?;
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_is_ordered_by_recent_progress_and_ignores_finished_or_unknown_songs() {
        let path = std::env::temp_dir().join(format!("lw-resume-{}.sqlite", std::process::id()));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let open = || {
            LibraryRepository::new(lw_sqlite::Connection::open(path.to_str().unwrap()).unwrap())
                .unwrap()
        };
        let repo = open();
        repo.db.execute_batch("INSERT INTO songs(id,songKey,pathHash,createdAt,artist,title,album,albumArtist) VALUES (1,1,1,0,'Artist','One','',''),(2,2,2,0,'Artist','Two','','')").unwrap();
        for (song, position, now) in [(1, 21.0, 4.0), (2, 31.0, 6.0), (9, 41.0, 8.0)] {
            repo.save_resume(
                ResumePosition {
                    song,
                    position,
                    duration: 100.0,
                    ..Default::default()
                },
                now,
            )
            .unwrap();
        }
        drop(repo);
        let repo = open();
        assert_eq!(repo.resume_position(1).unwrap(), Some(21.0));
        assert_eq!(
            repo.recent_resume(None, 86_406.0)
                .unwrap()
                .map(|row| row.map(|row| row.song)),
            [Some(2), Some(1), None, None]
        );
        assert_eq!(
            repo.recent_resume(Some(2), 86_406.0).unwrap()[0]
                .unwrap()
                .song,
            1
        );
        assert_eq!(
            repo.recent_resume(None, 86_406.0).unwrap()[0]
                .unwrap()
                .age_days,
            1
        );
        repo.save_resume(
            ResumePosition {
                song: 2,
                position: 100.0,
                duration: 100.0,
                ..Default::default()
            },
            9.0,
        )
        .unwrap();
        assert_eq!(repo.resume_position(2).unwrap(), None);
        repo.db
            .execute_batch("DELETE FROM songs WHERE id=1")
            .unwrap();
        assert_eq!(repo.recent_resume(None, 86_406.0).unwrap(), [None; 4]);
    }
}
