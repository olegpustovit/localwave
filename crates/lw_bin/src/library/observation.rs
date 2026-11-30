//! Observer events are hints. Inspect resource metadata under the saved grant before changing the
//! catalog. A provider's hydration/eviction can change file attributes with the same content.
use super::{LibraryWorker, check, db};
use lw_apple_sys::{audio, preferences::file_path};
use lw_core::{FileAvailability, SourcePath, file_access::source_file};
use lw_ui::files::Location;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

impl LibraryWorker {
    pub(crate) fn reconcile_observation(
        &mut self,
        location: Location,
        events: Option<HashSet<PathBuf>>,
        now: f64,
        cancelled: &AtomicBool,
        changed: &mut bool,
    ) -> io::Result<()> {
        let id = location.source;
        check(cancelled)?;
        let expected = self.owned_source(location.user, id)?;
        let source = self.resolve_source(id, now)?;
        *changed |= expected.path_id != source.path_id || expected.bookmark != source.bookmark;
        let registered = file_path(&source.dir_path)?;
        let root = self.roots[&id].access.path();
        let canonical = root.canonicalize()?;
        let mut selected = HashMap::new();
        let mut scan = events.is_none() || location.parent != Some(source.path_id);
        for event in events.into_iter().flatten() {
            check(cancelled)?;
            let relative = event
                .strip_prefix(&registered)
                .or_else(|_| event.strip_prefix(root))
                .or_else(|_| event.strip_prefix(&canonical))
                .ok()
                .and_then(Path::to_str)
                .filter(|path| lw_core::models::valid_relative_path(path));
            let Some(relative) = relative else {
                scan = true;
                continue;
            };
            let indexed = self.repository.source_path(id, relative).map_err(db)?;
            if indexed.is_none()
                && Path::new(relative)
                    .iter()
                    .any(|part| part.as_encoded_bytes().starts_with(b"."))
            {
                continue; // The scanner excludes hidden items, including legacy iCloud sidecars.
            }
            let Some(path) = indexed else {
                scan = true;
                continue;
            };
            let Ok(file) = source_file(root, relative) else {
                scan = true;
                continue;
            };
            if path.is_directory || !file.is_file() {
                scan = true;
            } else if path.is_audio() && self.inspect_observed_file(&path, &file, changed)? {
                selected.insert(path.path_id, path);
            }
        }

        if scan {
            let mut previous: HashMap<_, _> = self
                .repository
                .source_paths(id, None)
                .map_err(db)?
                .into_iter()
                .map(|path| (path.relative_path.clone(), path))
                .collect();
            let mut structural = source.last_synced_at.is_none();
            let mut candidates = Vec::new();
            let paths = self.enumerate_source(&source, cancelled, &mut |path, modified| {
                let previous = previous.remove(&path.relative_path);
                let new_path = previous.as_ref().is_none_or(|old| {
                    old.path_id != path.path_id
                        || old.parent_path_id != path.parent_path_id
                        || old.is_directory != path.is_directory
                });
                structural |= new_path;
                if path.is_audio() {
                    if new_path {
                        selected.insert(path.path_id, path.clone());
                    } else if previous.is_some_and(|old| {
                        version_changed(
                            path.file_size,
                            old.file_size,
                            modified,
                            old.updated_at.unwrap_or(old.created_at),
                        )
                    }) {
                        candidates.push(path.clone());
                    }
                }
            })?;
            for path in candidates {
                check(cancelled)?;
                let file = source_file(root, &path.relative_path)?;
                if self.inspect_observed_file(&path, &file, changed)? {
                    selected.insert(path.path_id, path);
                }
            }
            if structural || !previous.is_empty() {
                self.save_source_scan(&source, paths, now, cancelled)?;
                *changed = true;
            }
        }

        if !selected.is_empty() {
            let selected: Vec<_> = selected.into_values().collect();
            *changed = true; // A cancelled import can already have committed completed files.
            self.import_paths(&selected, now, cancelled, &mut |_, _, _| {})?;
        }
        Ok(())
    }

    fn inspect_observed_file(
        &self,
        path: &SourcePath,
        file: &Path,
        changed: &mut bool,
    ) -> io::Result<bool> {
        let info = audio::probe(file, false)?;
        let song = self
            .repository
            .song_at_source_path(path.source_id, &path.relative_path)
            .map_err(db)?;
        let Some(song) = song else { return Ok(true) };
        let availability = match info.availability {
            audio::Availability::OnDevice => Some(FileAvailability::OnDevice),
            audio::Availability::InCloud => Some(FileAvailability::InCloud),
            audio::Availability::Unknown => None,
        };
        if let Some(state) = availability
            && song.source_availability != Some(state)
            && let Some(id) = song.id
        {
            self.repository
                .update_song_availability(id, state)
                .map_err(db)?;
            *changed = true;
        }
        Ok(version_changed(
            info.size,
            song.file_size.or(path.file_size),
            info.modified,
            song.updated_at.unwrap_or(song.created_at),
        ))
    }
}

// A provider can omit or zero a placeholder size.
// shortcut: content changes with identical size and an unchanged date need a provider version token.
fn version_changed(
    size: Option<i64>,
    old_size: Option<i64>,
    modified: Option<f64>,
    saved_at: f64,
) -> bool {
    modified.is_some_and(|date| date > saved_at)
        || size
            .zip(old_size)
            .is_some_and(|(size, old)| size > 0 && old > 0 && size != old)
}
