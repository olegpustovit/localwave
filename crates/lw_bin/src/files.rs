//! Use a lazy separate LibraryWorker/SQLite connection so scans/imports cannot occupy playback
//! preparation. Keep one coalesced browse request, one bounded mutation, explicit cancellation and
//! worker-formatted progress. Immutable snapshots, retained selections and old rows retire on the
//! worker. Retry controller delivery until accepted and clear selection on account change. Hidden
//! progress must not force library frames; completed imports refresh the controller catalog.
//!
//! Rescan from a nested directory indexes/imports the whole source; Rescan all does that for every
//! source. Cancelled scans keep the previous complete index; completed per-file imports remain.
//! Completion/cancellation invalidates the catalog. Capture account/source/root for options, confirmation and picker purposes.
//! Reconnect/removal requires an idle mutation slot; removal needs explicit confirmation. Reject
//! stale roots both in UI and worker.
//!
//! Validate every selected path/folder exclusion before copying anything. Hold each resolved grant
//! only through coordinated bounded copy, cancellation and version checks. Preserve original
//! filenames, identical-content reuse and exclusive UUID-prefixed collision promotion; never
//! overwrite a different track or leave staging files. Named copies skip unused hashing.
//! Register/index/import Added Files through source services and attach private copies as Copied
//! under the cache guard to avoid duplication into managed Music.
//!
//! Mixed imports copy selected audio, import selected folders, then Added Files. Playback order is
//! selected audio order followed by localized natural relative-path order per folder, deduplicated
//! by song key. Preserve shared-song-key semantics, Favorites and membership. indexed_source_songs
//! uses one minimal projection per source, without full-song hydration or per-track queue lookups.
//! Empty-folder success navigates Files without clearing playback.
//!
//! Folder enumeration/import has its own connection and worker, leaving playback preparation free.
//! Server covers use a separate worker and publish coalesced catalog updates as they arrive.
//!
//! Source observation: the worker thread owns one `FolderObserver` per known source (created when a
//! snapshot lists it, dropped before release when the source disappears, the account clears or the
//! worker closes). Observer callbacks coalesce bounded path hints in the inbox and wake the worker.
//! After a trailing `QUIET` debounce the worker reconciles changes under the stored grant. Sources
//! are observed from the first Files use. Server checks also wake the worker at launch and activation.
mod format;
mod server_dirs;
use crate::library::LibraryWorker;
use lw_apple_sys::{
    bookmarks::{Access, FileSelection},
    collation::Key,
    observer::FolderObserver,
    preferences::file_path,
};
use lw_core::FileAvailability;
use lw_ui::files::{
    Directory, Entry, Folder, Glyph, Location, Request as UiRequest, Snapshot, Target,
};
use std::{
    collections::{HashMap, HashSet},
    io,
    path::Path,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const QUIET: Duration = Duration::from_secs(2);
const MAX_OBSERVED_PATHS: usize = 64;
type ObservedPaths = Option<HashSet<PathBuf>>;

/// Trailing debounce per source; callers pass the clock so tests need no sleeps.
#[derive(Default)]
struct Debounce(HashMap<i64, (Instant, ObservedPaths)>);
impl Debounce {
    fn mark(&mut self, source: i64, path: Option<&Path>, now: Instant, quiet: Duration) {
        let due = now + quiet;
        let (deadline, pending) = self
            .0
            .entry(source)
            .or_insert_with(|| (due, Some(HashSet::new())));
        *deadline = due;
        if let Some(paths) = pending {
            if let Some(path) = path.filter(|path| path.as_os_str().len() <= 4096) {
                if paths.len() < MAX_OBSERVED_PATHS {
                    paths.insert(path.to_owned());
                    return;
                }
                if paths.contains(path) {
                    return;
                }
            }
            *pending = None;
        }
    }
    fn next(&self, now: Instant) -> Option<Duration> {
        let due = self.0.values().map(|entry| entry.0).min()?;
        Some(due.saturating_duration_since(now))
    }
    fn take_due(&mut self, now: Instant) -> Option<(i64, ObservedPaths)> {
        let (&id, _) = self
            .0
            .iter()
            .filter(|(_, (due, _))| *due <= now)
            .min_by_key(|(id, (due, _))| (*due, **id))?;
        self.0.remove(&id).map(|(_, paths)| (id, paths))
    }
    fn forget(&mut self, source: i64) {
        self.0.remove(&source);
    }
}

/// Server actions accepted by the worker, including owned credentials.
pub enum Request {
    SaveServer {
        user: i64,
        /// The saved server to change; none adds one.
        edit: Option<Target>,
        url: String,
        username: String,
        password: String,
    },
    BackupSource(Target),
}

enum Job {
    Add {
        user: i64,
        path: FileSelection,
    },
    Server(Request),
    BackupFolder {
        target: Target,
        path: FileSelection,
    },
    Selection {
        user: Option<i64>,
        paths: Vec<PathBuf>,
        dropped: bool,
        grants: Option<Vec<FileSelection>>,
    },
    Reconnect {
        target: Target,
        path: FileSelection,
    },
    Remove(Target),
    Observe(Location, ObservedPaths),
    Rescan(Location),
    RescanAll,
    SyncServers,
    Import(Location),
    ImportPath {
        user: i64,
        source: i64,
        path: i64,
    },
}
struct Inbox {
    browse: Option<UiRequest>,
    job: Option<Job>,
    busy: bool,
    // Keep the flag set until the check finishes so foreground events coalesce in flight too.
    sync_servers: bool,
    dirty: Debounce,
    latest: Option<Arc<Snapshot>>,
    retired: Option<Arc<Snapshot>>,
    cover_sources: HashSet<i64>,
    cover_priority: lw_ui::catalog::CoverPriority,
    covers_changed: bool,
    cover_files_restored: bool,
    closed: bool,
}
struct Shared {
    inbox: Mutex<Inbox>,
    changed: Condvar,
    cancelled: AtomicBool,
    covers_ready: Condvar,
    covers_closed: Arc<AtomicBool>,
    /// None disables observation (tests with exact revision counts and heavy coordinated I/O).
    quiet: Option<Duration>,
    wake: extern "C" fn(),
}
impl Shared {
    fn request_covers(&self, source: i64) {
        self.inbox.lock().unwrap().cover_sources.insert(source);
        self.covers_ready.notify_one();
    }

    fn next_cover_source(&self) -> Option<i64> {
        let mut inbox = self.inbox.lock().unwrap();
        while !inbox.closed {
            let preferred = inbox
                .cover_priority
                .iter()
                .flatten()
                .map(|(_, source)| *source)
                .find(|source| inbox.cover_sources.contains(source));
            if let Some(source) = preferred.or_else(|| inbox.cover_sources.iter().copied().min()) {
                inbox.cover_sources.remove(&source);
                return Some(source);
            }
            inbox = self.covers_ready.wait(inbox).unwrap();
        }
        None
    }
}
pub struct FilesWorker {
    shared: Arc<Shared>,
    snapshot: Arc<Snapshot>,
    worker: Option<JoinHandle<()>>,
    artwork_namespace: usize,
    cover_priority: lw_ui::catalog::CoverPriority,
}
impl FilesWorker {
    pub fn open(
        factory: impl FnOnce() -> io::Result<LibraryWorker> + Send + 'static,
        wake: extern "C" fn(),
    ) -> io::Result<Self> {
        Self::open_quiet(factory, wake, Some(QUIET))
    }
    fn open_quiet(
        factory: impl FnOnce() -> io::Result<LibraryWorker> + Send + 'static,
        wake: extern "C" fn(),
        quiet: Option<Duration>,
    ) -> io::Result<Self> {
        let shared = Arc::new(Shared {
            inbox: Mutex::new(Inbox {
                browse: None,
                job: None,
                busy: false,
                sync_servers: false,
                dirty: Debounce::default(),
                latest: None,
                retired: None,
                cover_sources: HashSet::new(),
                cover_priority: Default::default(),
                covers_changed: false,
                cover_files_restored: false,
                closed: false,
            }),
            changed: Condvar::new(),
            cancelled: AtomicBool::new(false),
            covers_ready: Condvar::new(),
            covers_closed: Arc::new(AtomicBool::new(false)),
            quiet,
            wake,
        });
        let owner = shared.clone();
        let worker = std::thread::Builder::new()
            .name("localwave-files".into())
            .spawn(move || run(factory, owner))?;
        Ok(Self {
            shared,
            snapshot: Arc::new(Snapshot::default()),
            worker: Some(worker),
            artwork_namespace: 1,
            cover_priority: Default::default(),
        })
    }
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }
    pub fn artwork_namespace(&self) -> usize {
        self.artwork_namespace
    }
    pub fn prioritize_covers(&mut self, visible: lw_ui::catalog::CoverPriority) {
        if self.cover_priority != visible {
            self.cover_priority = visible;
            self.shared.inbox.lock().unwrap().cover_priority = visible;
        }
    }
    pub fn request(&self, request: UiRequest) -> io::Result<()> {
        match request {
            UiRequest::Cancel => {
                self.shared.cancelled.store(true, Ordering::SeqCst);
                Ok(())
            }
            UiRequest::Roots | UiRequest::Browse(_) | UiRequest::Locate { .. } => {
                let mut inbox = self.shared.inbox.lock().unwrap();
                if inbox.closed {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                inbox.browse = Some(request);
                self.shared.changed.notify_one();
                Ok(())
            }
            UiRequest::Rescan(location) => self.job(Job::Rescan(location)),
            UiRequest::RescanAll => self.job(Job::RescanAll),
            UiRequest::Import(location) => self.job(Job::Import(location)),
            UiRequest::ImportPath { user, source, path } => {
                self.job(Job::ImportPath { user, source, path })
            }
            UiRequest::Remove(target) => self.job(Job::Remove(target)),
        }
    }
    pub fn request_server(&self, request: Request) -> io::Result<()> {
        self.job(Job::Server(request))
    }
    pub fn sync_servers(&self) {
        let mut inbox = self.shared.inbox.lock().unwrap();
        if !inbox.closed && !inbox.sync_servers {
            inbox.sync_servers = true;
            self.shared.changed.notify_one();
        }
    }
    pub fn backup_folder_selected(&self, target: Target, path: FileSelection) -> io::Result<()> {
        if !path.path().is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.job(Job::BackupFolder { target, path })
    }
    pub fn add_folder(&self, user: i64, path: PathBuf) -> io::Result<()> {
        if !path.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.add_folder_selected(user, path.into())
    }
    pub fn reconnect_folder(&self, target: Target, path: PathBuf) -> io::Result<()> {
        if !path.is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.reconnect_folder_selected(target, path.into())
    }
    pub fn add_folder_selected(&self, user: i64, path: FileSelection) -> io::Result<()> {
        if !path.path().is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.job(Job::Add { user, path })
    }
    pub fn reconnect_folder_selected(&self, target: Target, path: FileSelection) -> io::Result<()> {
        if !path.path().is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.job(Job::Reconnect { target, path })
    }
    pub fn add_audio_granted(
        &self,
        user: i64,
        paths: Vec<PathBuf>,
        grants: Vec<FileSelection>,
    ) -> io::Result<()> {
        if paths.is_empty()
            || paths.len() > 4096
            || paths.len() != grants.len()
            || paths
                .iter()
                .zip(&grants)
                .any(|(path, file)| !path.is_absolute() || path != file.path())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.job(Job::Selection {
            user: Some(user),
            paths,
            dropped: false,
            grants: Some(grants),
        })
    }
    pub fn add_audio(&self, user: i64, paths: Vec<PathBuf>) -> io::Result<()> {
        self.selection(Some(user), paths, false)
    }
    pub fn drop_files(&self, user: Option<i64>, paths: Vec<PathBuf>) -> io::Result<()> {
        self.selection(user, paths, true)
    }
    fn selection(&self, user: Option<i64>, paths: Vec<PathBuf>, dropped: bool) -> io::Result<()> {
        if paths.is_empty()
            || paths.len() > 1_000_000
            || paths.iter().any(|path| !path.is_absolute())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.job(Job::Selection {
            user,
            paths,
            dropped,
            grants: None,
        })
    }
    fn job(&self, job: Job) -> io::Result<()> {
        let mut inbox = self.shared.inbox.lock().unwrap();
        if inbox.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if inbox.busy {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.shared.cancelled.store(false, Ordering::SeqCst);
        inbox.busy = true;
        inbox.job = Some(job);
        self.shared.changed.notify_one();
        Ok(())
    }
    /// Transfer old snapshots back to the worker; large row arrays never retire on a warm UI frame.
    pub fn poll(&mut self) -> bool {
        let mut inbox = self.shared.inbox.lock().unwrap();
        if inbox.retired.is_some() {
            return false;
        }
        let Some(next) = inbox.latest.take() else {
            return false;
        };
        if std::mem::take(&mut inbox.cover_files_restored) {
            self.artwork_namespace = self.artwork_namespace.wrapping_add(1);
        }
        inbox.retired = Some(std::mem::replace(&mut self.snapshot, next));
        self.shared.changed.notify_one();
        true
    }
}
impl Drop for FilesWorker {
    fn drop(&mut self) {
        {
            let mut inbox = self.shared.inbox.lock().unwrap();
            inbox.closed = true;
            self.shared.cancelled.store(true, Ordering::SeqCst);
            self.shared.covers_closed.store(true, Ordering::SeqCst);
            self.shared.changed.notify_one();
            self.shared.covers_ready.notify_one();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn publish(shared: &Shared, snapshot: &mut Snapshot) {
    snapshot.revision = snapshot.revision.wrapping_add(1);
    // Error text can quote user-controlled names; clip once here (lw_ui::DISPLAY_LIMIT), not per frame.
    for text in [
        &mut snapshot.message,
        &mut snapshot.progress,
        &mut snapshot.server_error,
    ] {
        let end = lw_ui::clip(text).len();
        text.truncate(end);
    }
    let next = Arc::new(snapshot.clone());
    let (previous, retired) = {
        let mut inbox = shared.inbox.lock().unwrap();
        (inbox.latest.replace(next), inbox.retired.take())
    };
    drop((previous, retired));
    (shared.wake)();
}
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
fn run(factory: impl FnOnce() -> io::Result<LibraryWorker>, shared: Arc<Shared>) {
    let mut snapshot = Snapshot::default();
    // Open the independent connection on the first request, including a startup server check.
    {
        let mut inbox = shared.inbox.lock().unwrap();
        while !inbox.closed && inbox.browse.is_none() && inbox.job.is_none() && !inbox.sync_servers
        {
            inbox = shared.changed.wait(inbox).unwrap();
        }
        if inbox.closed {
            return;
        }
    }
    let library = match factory() {
        Ok(library) => library,
        Err(error) => {
            snapshot.message = error.to_string();
            let pending = {
                let mut inbox = shared.inbox.lock().unwrap();
                inbox.closed = true;
                inbox.job.take()
            };
            drop(pending);
            publish(&shared, &mut snapshot);
            return;
        }
    };
    let owner = shared.clone();
    let notifications = shared.clone();
    let visible = shared.clone();
    let covers = library.spawn_server_covers(
        shared.covers_closed.clone(),
        move || owner.next_cover_source(),
        move || visible.inbox.lock().unwrap().cover_priority,
        move |restored| {
            let mut inbox = notifications.inbox.lock().unwrap();
            inbox.covers_changed = true;
            inbox.cover_files_restored |= restored;
            drop(inbox);
            notifications.changed.notify_one();
        },
    );
    run_jobs(library, shared, snapshot);
    if let Ok(worker) = covers {
        let _ = worker.join();
    }
}

fn run_jobs(mut library: LibraryWorker, shared: Arc<Shared>, mut snapshot: Snapshot) {
    let mut observers: HashMap<i64, (String, FolderObserver)> = HashMap::new();
    loop {
        let (job, browse, retired, covers_changed) = {
            let mut inbox = shared.inbox.lock().unwrap();
            loop {
                if inbox.closed {
                    return;
                }
                if inbox.browse.is_some()
                    || inbox.job.is_some()
                    || inbox.sync_servers
                    || inbox.retired.is_some()
                    || inbox.covers_changed
                {
                    break;
                }
                match inbox.dirty.next(Instant::now()) {
                    Some(wait) if wait.is_zero() => break,
                    Some(wait) => inbox = shared.changed.wait_timeout(inbox, wait).unwrap().0,
                    None => inbox = shared.changed.wait(inbox).unwrap(),
                }
            }
            let mut job = inbox.job.take();
            if job.is_none() && inbox.browse.is_none() && inbox.sync_servers {
                shared.cancelled.store(false, Ordering::SeqCst);
                inbox.busy = true;
                job = Some(Job::SyncServers);
            }
            if job.is_none()
                && let Some((source, paths)) = inbox.dirty.take_due(Instant::now())
                && let (Some(user), Some(folder)) = (
                    snapshot.account,
                    snapshot.sources.iter().find(|folder| folder.id == source),
                )
            {
                shared.cancelled.store(false, Ordering::SeqCst);
                inbox.busy = true;
                job = Some(Job::Observe(
                    Location {
                        user,
                        source,
                        parent: Some(folder.root),
                    },
                    paths,
                ));
            }
            (
                job,
                inbox.browse.take(),
                inbox.retired.take(),
                std::mem::take(&mut inbox.covers_changed),
            )
        };
        drop(retired);
        if let Some(Job::Observe(location, paths)) = job {
            let mut changed = false;
            let result = library.reconcile_observation(
                location,
                paths,
                now(),
                &shared.cancelled,
                &mut changed,
            );
            if changed {
                snapshot.catalog_revision = snapshot.catalog_revision.wrapping_add(1);
                refresh_after_job(&mut library, &mut snapshot);
                sync_observers(&mut observers, &snapshot, &shared);
            }
            let error = result
                .err()
                .filter(|error| error.kind() != io::ErrorKind::Interrupted);
            shared.inbox.lock().unwrap().busy = false;
            if let Some(error) = &error {
                snapshot.message = error.to_string();
            }
            if changed || error.is_some() {
                publish(&shared, &mut snapshot);
            }
        } else if let Some(Job::SyncServers) = job {
            if let Err(error) = sync_servers(&mut library, &shared, &mut snapshot) {
                snapshot.message = error.to_string();
                publish(&shared, &mut snapshot);
            }
            let mut inbox = shared.inbox.lock().unwrap();
            inbox.busy = false;
            inbox.sync_servers = false;
        } else if let Some(job) = job {
            snapshot.busy = true;
            snapshot.progress = "Starting…".into();
            snapshot.message.clear();
            publish(&shared, &mut snapshot);
            let result = execute(&mut library, job, &shared, &mut snapshot);
            snapshot.busy = false;
            snapshot.syncing_server = None;
            snapshot.progress.clear();
            // Cancelled imports and server jobs can already have committed changes.
            snapshot.catalog_revision = snapshot.catalog_revision.wrapping_add(1);
            snapshot.message = match result {
                Ok(message) => message,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    "Cancelled. Completed work is kept.".into()
                }
                Err(error) => error.to_string(),
            };
            refresh_after_job(&mut library, &mut snapshot);
            shared.inbox.lock().unwrap().busy = false;
            sync_observers(&mut observers, &snapshot, &shared);
            publish(&shared, &mut snapshot);
        }
        if let Some(request) = browse {
            // Probing every song's availability takes ~2 ms each on iCloud Drive, so answer from the
            // stored states first (as Swift did) and publish the probed states after.
            let probed = library.trust_stored_availability;
            library.trust_stored_availability = true;
            let answered = answer(&mut library, &mut snapshot, request);
            library.trust_stored_availability = probed;
            sync_observers(&mut observers, &snapshot, &shared);
            publish(&shared, &mut snapshot);
            let newer = {
                let inbox = shared.inbox.lock().unwrap();
                inbox.browse.is_some() || inbox.job.is_some() || inbox.closed
            };
            if answered && !probed && !newer {
                answer(&mut library, &mut snapshot, request);
                publish(&shared, &mut snapshot);
            }
        }
        if covers_changed {
            snapshot.catalog_revision = snapshot.catalog_revision.wrapping_add(1);
            publish(&shared, &mut snapshot);
        }
    }
}
fn display_source_error(message: String) -> String {
    lw_ui::clip_owned(crate::library::subsonic::legacy_sync_error(&message).unwrap_or(message))
}

/// Why a server could not be added, in words that say what to do.
fn server_problem(error: &io::Error) -> String {
    let text = error.to_string();
    match error.kind() {
        io::ErrorKind::HostUnreachable => {
            "The server is not answering. Check the address, and that this device is on its network or VPN.".into()
        }
        _ if text.starts_with("HTTP status 404") => "There is no music server at this address.".into(),
        _ => text,
    }
}
/// Refresh the sources and the requested page; false when it failed.
fn answer(library: &mut LibraryWorker, snapshot: &mut Snapshot, request: UiRequest) -> bool {
    snapshot.message.clear();
    let result = match refresh_sources(library, snapshot, matches!(request, UiRequest::Roots)) {
        Err(error) => {
            clear_account(snapshot, error);
            return false;
        }
        Ok(()) => match request {
            UiRequest::Roots => {
                snapshot.directory = None;
                snapshot.back_directory = None;
                Ok(())
            }
            UiRequest::Browse(location) => browse_directory(library, snapshot, location),
            UiRequest::Locate { user, song } => locate(library, user, song)
                .and_then(|location| browse_directory(library, snapshot, location)),
            _ => unreachable!(),
        },
    };
    let Err(error) = result else { return true };
    if error.kind() == io::ErrorKind::PermissionDenied || snapshot.account.is_none() {
        clear_account(snapshot, error);
    } else {
        snapshot.message = error.to_string();
    }
    false
}
/// Best effort: a source whose folder cannot be presented is simply not observed.
fn sync_observers(
    observers: &mut HashMap<i64, (String, FolderObserver)>,
    snapshot: &Snapshot,
    shared: &Arc<Shared>,
) {
    let Some(quiet) = shared.quiet else { return };
    observers.retain(|id, (path, _)| {
        let keep = snapshot
            .sources
            .iter()
            .any(|folder| !folder.is_server && folder.id == *id && folder.path == *path);
        if !keep {
            shared.inbox.lock().unwrap().dirty.forget(*id);
        }
        keep
    });
    for folder in snapshot.sources.iter() {
        if folder.is_server || observers.contains_key(&folder.id) {
            continue;
        }
        let (owner, source) = (shared.clone(), folder.id);
        let observer = FolderObserver::new(Path::new(&folder.path), move |path| {
            let mut inbox = owner.inbox.lock().unwrap();
            inbox.dirty.mark(source, path, Instant::now(), quiet);
            owner.changed.notify_one();
        });
        if let Ok(observer) = observer {
            observers.insert(folder.id, (folder.path.clone(), observer));
        }
    }
}
fn refresh_after_job(library: &mut LibraryWorker, snapshot: &mut Snapshot) {
    let stats = snapshot.directory.is_none();
    if let Err(error) = refresh_sources(library, snapshot, stats) {
        clear_account(snapshot, error);
    }
    if let Some(directory) = snapshot.directory.as_ref() {
        let location = directory.location;
        if let Err(error) = browse_directory(library, snapshot, location) {
            snapshot.message = error.to_string();
        }
    }
}
fn clear_account(snapshot: &mut Snapshot, error: io::Error) {
    snapshot.account = None;
    snapshot.unreachable_server = None;
    snapshot.sources = Arc::from([]);
    snapshot.directory = None;
    snapshot.back_directory = None;
    snapshot.selection = None;
    snapshot.source_count.clear();
    snapshot.message = error.to_string();
}
/// `stats` probes every saved song's availability (Swift's source cards), so only the source list
/// asks for it; folder pages and jobs keep the cheap labels.
fn refresh_sources(
    library: &mut LibraryWorker,
    snapshot: &mut Snapshot,
    stats: bool,
) -> io::Result<()> {
    let account = library.current_sources()?;
    if snapshot.account != Some(account.user.id) {
        snapshot.directory = None;
        snapshot.back_directory = None;
        snapshot.selection = None;
        snapshot.unreachable_server = None;
    }
    snapshot.account = Some(account.user.id);
    if stats && let Ok((bytes, limit)) = library.cache_usage() {
        const GIB: f64 = 1_073_741_824.0;
        let gigabytes = if limit == 0 { 8 } else { limit >> 30 };
        snapshot.offline_usage = format!("{:.1} of {gigabytes} GB", bytes as f64 / GIB);
        snapshot.offline_fraction = (bytes as f64 / (gigabytes as f64 * GIB)).min(1.0) as f32;
    }
    let sources = account
        .sources
        .into_iter()
        .map(|source| {
            let is_server = source.source_type.as_deref() == Some("subsonic");
            let server_user = is_server
                .then(|| {
                    crate::library::subsonic::Server::from_source(&source.dir_path, String::new())
                })
                .and_then(Result::ok)
                .map_or_else(String::new, |server| server.user);
            let (name, path) = if is_server {
                let (host, address) = crate::library::subsonic::address(&source);
                (host.to_owned(), address.to_owned())
            } else {
                let path = file_path(&source.dir_path)?;
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Music folder");
                (name.to_owned(), path.to_string_lossy().into_owned())
            };
            let id = source
                .id
                .ok_or_else(|| io::Error::other("Source is not saved"))?;
            // Swift shows stats only for sources that have saved songs.
            let (mut songs, mut cloud, mut pinned, mut on_device) = (0, 0, 0, 0);
            if stats {
                let saved = library
                    .repository
                    .songs_in_source(id)
                    .map_err(io::Error::other)?;
                for (availability, kept) in library.song_states(&saved) {
                    songs += 1;
                    cloud += usize::from(availability == FileAvailability::InCloud);
                    on_device += usize::from(availability == FileAvailability::OnDevice);
                    pinned += usize::from(
                        kept && (!is_server || availability == FileAvailability::OnDevice),
                    );
                }
            }
            let display = usize::try_from(id - 1)
                .ok()
                .and_then(|index| library.reference_sources.get(index));
            Ok(Folder {
                id,
                root: source.path_id,
                is_server,
                server_user,
                has_backup_folder: is_server && source.bookmark.is_some(),
                name: lw_ui::clip_owned(name),
                path: lw_ui::clip_owned(display.filter(|_| !is_server).map_or(path, Clone::clone)),
                current: source.is_current,
                count: if songs > 0 {
                    lw_ui::catalog::songs(songs)
                } else {
                    format!("{} indexed items", source.total_paths.unwrap_or(0))
                },
                stats: if songs > 0 {
                    if is_server {
                        format!(
                            "{pinned} kept · {} on device · {cloud} in cloud",
                            on_device.saturating_sub(pinned)
                        )
                    } else {
                        format::stats(pinned, cloud)
                    }
                } else {
                    String::new()
                },
                on_device: if songs == 0 {
                    0.0
                } else {
                    on_device as f32 / songs as f32
                },
                scan_status: if is_server {
                    match source
                        .last_synced_at
                        .map(|at| ((now() - at) / 60.0).round() as i64)
                    {
                        None => "Not yet scanned".into(),
                        Some(age) if age < 1 => "Scanned just now".into(),
                        Some(age) => format!("Scanned {age} min. ago"),
                    }
                } else {
                    String::new()
                },
                error: source.sync_error.map(display_source_error),
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    // one source needs no count
    snapshot.source_count = match sources.len() {
        0 | 1 => String::new(),
        count => format!("{count} sources"),
    };
    snapshot.sources = Arc::from(sources);
    if snapshot.unreachable_server.is_some_and(|id| {
        !snapshot
            .sources
            .iter()
            .any(|source| source.is_server && source.id == id)
    }) {
        snapshot.unreachable_server = None;
    }
    Ok(())
}
/// The folder holding a saved song: its source and the path row of the song's parent directory.
fn locate(library: &mut LibraryWorker, user: i64, song: i64) -> io::Result<Location> {
    let song = library
        .repository
        .get_song(song)
        .map_err(io::Error::other)?
        .ok_or_else(|| io::Error::other("This song was removed."))?;
    let (Some(source), Some(relative)) = (song.source_id, song.relative_path.as_deref()) else {
        return Err(io::Error::other("This song has no source folder."));
    };
    let owner = library.owned_source(user, source)?;
    if owner.source_type.as_deref() == Some("subsonic") {
        return server_dirs::locate(library, user, source, song.id.unwrap_or_default());
    }
    let parent = match relative.rsplit_once('/') {
        None => None,
        Some((directory, _)) => Some(
            library
                .repository
                .source_path(source, directory)
                .map_err(io::Error::other)?
                .filter(|path| path.is_directory)
                .ok_or_else(|| io::Error::other("This folder was removed. Refresh its source."))?
                .path_id,
        ),
    };
    Ok(Location {
        user,
        source,
        parent,
    })
}
fn browse_directory(
    library: &mut LibraryWorker,
    snapshot: &mut Snapshot,
    location: Location,
) -> io::Result<()> {
    let source = library.owned_source(location.user, location.source)?;
    if source.source_type.as_deref() == Some("subsonic") {
        let directory = match server_dirs::directory(library, &source, location) {
            Ok(directory) => directory,
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound
                    && snapshot
                        .directory
                        .as_ref()
                        .is_some_and(|page| page.location == location)
                {
                    snapshot.directory = None;
                    snapshot.back_directory = None;
                }
                return Err(error);
            }
        };
        library.select_source(location.user, location.source)?;
        snapshot.back_directory = if cfg!(any(target_os = "ios", test)) {
            directory
                .up
                .and_then(|parent| {
                    server_dirs::directory(
                        library,
                        &source,
                        Location {
                            parent: Some(parent),
                            ..location
                        },
                    )
                    .ok()
                })
                .map(Arc::new)
        } else {
            None
        };
        snapshot.directory = Some(Arc::new(directory));
        return Ok(());
    }
    let directory = read_directory(library, &source, location)?;
    let back_directory = if cfg!(any(target_os = "ios", test)) {
        directory
            .up
            .and_then(|parent| {
                read_directory(
                    library,
                    &source,
                    Location {
                        parent: Some(parent),
                        ..location
                    },
                )
                .ok()
            })
            .map(Arc::new)
    } else {
        None
    };
    library.select_source(location.user, location.source)?;
    snapshot.directory = Some(Arc::new(directory));
    snapshot.back_directory = back_directory;
    Ok(())
}

fn read_directory(
    library: &mut LibraryWorker,
    source: &lw_core::Source,
    location: Location,
) -> io::Result<Directory> {
    let parent = location.parent.unwrap_or(source.path_id);
    let path = if parent == source.path_id {
        None
    } else {
        Some(
            library
                .repository
                .source_path_by_id(location.source, parent)
                .map_err(io::Error::other)?
                .filter(|path| path.is_directory)
                .ok_or_else(|| io::Error::other("This folder was removed. Refresh its source."))?,
        )
    };
    let root = file_path(&source.dir_path)?;
    let root_name = root
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Music folder")
        .to_owned();
    let prefix = path.as_ref().map(|path| path.relative_path.as_str());
    // Swift lists every saved song below the folder, in natural relative-path order.
    let mut inside = Vec::new();
    for song in library
        .repository
        .songs_in_source(location.source)
        .map_err(io::Error::other)?
    {
        let Some(relative) = song.relative_path.as_deref() else {
            continue;
        };
        let rest = match prefix {
            None => Some(relative),
            Some(prefix) => relative
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_prefix('/')),
        };
        if rest.is_some() {
            inside.push((Key::new(relative)?, song));
        }
    }
    inside.sort_unstable_by(|(ak, a), (bk, b)| ak.compare(bk).then(a.id.cmp(&b.id)));
    let inside = inside.into_iter().map(|(_, song)| song).collect::<Vec<_>>();
    let states = library.song_states(&inside);
    let by_path = inside
        .iter()
        .enumerate()
        .filter_map(|(index, song)| Some((song.relative_path.as_deref()?, index)))
        .collect::<HashMap<_, _>>();
    // Per child folder: tracks, bytes, pinned tracks, local tracks and duration.
    let mut totals: HashMap<&str, (usize, i64, usize, usize, f64)> = HashMap::new();
    // The same songs per child folder, in natural order, for its Play / Shuffle folder menu.
    let mut below: HashMap<&str, Vec<i64>> = HashMap::new();
    for (song, &(available, pinned)) in inside.iter().zip(&states) {
        let relative = song.relative_path.as_deref().unwrap_or_default();
        let rest = prefix.map_or(relative, |prefix| &relative[prefix.len() + 1..]);
        if let Some((child, _)) = rest.split_once('/') {
            let total = totals.entry(child).or_default();
            total.0 += 1;
            total.1 = total.1.saturating_add(song.file_size.unwrap_or(0).max(0));
            total.2 += usize::from(pinned);
            total.3 += usize::from(available == FileAvailability::OnDevice);
            total.4 += song.duration.unwrap_or_default();
            below.entry(child).or_default().extend(song.id);
        }
    }
    let mut entries = Vec::new();
    for path in library
        .repository
        .source_paths(location.source, Some(parent))
        .map_err(io::Error::other)?
    {
        let audio = path.is_audio();
        let key = Key::new(&path.name)?;
        let index = by_path.get(path.relative_path.as_str()).copied();
        let song = index.map(|index| &inside[index]);
        let (count, total, pinned, here, duration) =
            totals.get(path.name.as_str()).copied().unwrap_or_default();
        let kept = path.is_directory && count > 0 && pinned == count;
        entries.push((
            Entry {
                id: path.path_id,
                directory: path.is_directory,
                kept,
                audio,
                number: String::new(),
                kind: lw_ui::clip_owned(if path.is_directory {
                    format!("Folder · {}", lw_ui::catalog::songs(count))
                } else if audio {
                    let extension = song
                        .and_then(|song| song.file_extension.as_deref())
                        .or_else(|| Path::new(&path.name).extension().and_then(|e| e.to_str()))
                        .unwrap_or_default();
                    format!("{extension} audio")
                } else {
                    "Not audio".into()
                }),
                size: if path.is_directory {
                    format::bytes(total)
                } else {
                    song.and_then(|song| song.file_size)
                        .or(path.file_size)
                        .map_or_else(|| "—".into(), format::megabytes)
                },
                time: if path.is_directory && count != 0 {
                    format::folder_minutes(duration)
                } else {
                    song.and_then(|song| song.duration)
                        .map_or_else(String::new, format::duration)
                },
                detail: lw_ui::clip_owned({
                    if path.is_directory {
                        "Folder".into()
                    } else if !audio {
                        "not audio".into()
                    } else {
                        song.and_then(|song| song.duration)
                            .map_or_else(String::new, format::duration)
                    }
                }),
                song: song.and_then(|song| song.id),
                songs: below
                    .remove(path.name.as_str())
                    .map_or_else(|| Arc::from([]), Arc::from),
                glyph: index
                    .map(|index| Glyph {
                        state: inside[index].file_state,
                        availability: Some(states[index].0),
                        pinned: states[index].1,
                    })
                    .or_else(|| {
                        (path.is_directory && count != 0).then_some(Glyph {
                            state: lw_core::FileState::Copied,
                            availability: Some(if here == count {
                                FileAvailability::OnDevice
                            } else {
                                FileAvailability::InCloud
                            }),
                            pinned: kept,
                        })
                    }),
                name: lw_ui::clip(&path.name).to_owned(),
            },
            key,
        ));
    }
    // Swift's order: folders, then audio, then other files.
    let rank = |entry: &Entry| {
        if entry.directory {
            0
        } else if entry.audio {
            1
        } else {
            2
        }
    };
    entries.sort_unstable_by(|(a, ak), (b, bk)| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| ak.compare(bk))
            .then(a.id.cmp(&b.id))
    });
    let mut entries = entries
        .into_iter()
        .map(|(entry, _)| entry)
        .collect::<Vec<_>>();
    for (number, entry) in entries.iter_mut().filter(|entry| entry.audio).enumerate() {
        entry.number = (number + 1).to_string();
    }
    // Swift's tabs: folders always, audio by availability; counts cover audio only.
    let tab = |wanted: FileAvailability| {
        entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.directory
                    || (entry.audio
                        && entry
                            .glyph
                            .is_some_and(|glyph| glyph.availability == Some(wanted)))
            })
            .map(|(index, _)| index as u32)
            .collect::<Vec<_>>()
    };
    let filters = [
        tab(FileAvailability::OnDevice),
        tab(FileAvailability::InCloud),
    ];
    let audio = entries.iter().filter(|entry| entry.audio).count();
    let filter_counts = [
        audio.to_string(),
        filters[0]
            .iter()
            .filter(|&&i| entries[i as usize].audio)
            .count()
            .to_string(),
        filters[1]
            .iter()
            .filter(|&&i| entries[i as usize].audio)
            .count()
            .to_string(),
    ];
    let title = path
        .as_ref()
        .map_or_else(|| root_name.clone(), |path| path.name.clone());
    let offline = states
        .iter()
        .filter(|(availability, _)| *availability == FileAvailability::OnDevice)
        .count();
    Ok(Directory {
        source_root: source.path_id,
        location: Location {
            parent: Some(parent),
            ..location
        },
        up: path.as_ref().and_then(|path| path.parent_path_id),
        context: Arc::new(lw_core::context::PlaybackContext::Folder {
            source_id: location.source,
            path_id: Some(parent),
            name: title.clone(),
        }),
        title: lw_ui::clip_owned(title),
        breadcrumb: lw_ui::clip_owned(prefix.map_or_else(String::new, |prefix| {
            format!("{root_name} / {}", prefix.replace('/', " / "))
        })),
        detail: format!("{} items", entries.len()),
        summary: format!(
            "{} · {} · {offline} offline",
            lw_ui::catalog::songs(inside.len()),
            format::bytes(
                inside
                    .iter()
                    .filter_map(|song| song.file_size)
                    .fold(0_i64, |total, size| total.saturating_add(size.max(0)))
            )
        ),
        error: source.sync_error.clone().map(display_source_error),
        kept: !states.is_empty() && states.iter().all(|(_, pinned)| *pinned),
        songs: inside.iter().filter_map(|song| song.id).collect(),
        show_non_audio: library.load_settings().show_non_audio,
        non_audio: entries
            .iter()
            .filter(|entry| !entry.directory && !entry.audio)
            .count(),
        hidden_label: match entries
            .iter()
            .filter(|entry| !entry.directory && !entry.audio)
            .count()
        {
            0 => String::new(),
            1 => "1 non-audio file hidden ·".into(),
            count => format!("{count} non-audio files hidden ·"),
        },
        entries,
        filters,
        filter_counts,
    })
}

/// Swift's `refreshSources(force: true)`: every source in turn, one failure not stopping the rest. The shown
/// folder and current source stay as they were.
fn rescan_all(
    library: &mut LibraryWorker,
    shared: &Shared,
    snapshot: &mut Snapshot,
) -> io::Result<String> {
    let account = library.current_sources()?;
    let shown = snapshot.directory.clone();
    let mut failed = None;
    for source in &account.sources {
        let Some(id) = source.id else { continue };
        let location = Location {
            user: account.user.id,
            source: id,
            parent: Some(source.path_id),
        };
        let result = execute(library, Job::Rescan(location), shared, snapshot);
        snapshot.syncing_server = None;
        // each rescan browses its source; keep what the user was looking at
        snapshot.directory.clone_from(&shown);
        if let Err(error) = result {
            let cancelled = error.kind() == io::ErrorKind::Interrupted;
            failed = Some(error);
            if cancelled {
                break;
            }
        }
    }
    if let Some(current) = account.sources.iter().find(|source| source.is_current)
        && let Some(id) = current.id
    {
        library.select_source(account.user.id, id)?;
    }
    match failed {
        Some(error) => Err(error),
        None => Ok("All sources rescanned.".into()),
    }
}

fn show_server_progress(
    shared: &Shared,
    snapshot: &mut Snapshot,
    completed: usize,
    total: Option<usize>,
) {
    snapshot.busy = true;
    snapshot.message.clear();
    snapshot.progress = match total {
        Some(total) if completed <= total => format!(
            "Syncing… {} of {}",
            format::grouped(completed),
            format::grouped(total)
        ),
        _ => format!("Syncing… {} entries", format::grouped(completed)),
    };
    publish(shared, snapshot);
}

fn sync_servers(
    library: &mut LibraryWorker,
    shared: &Shared,
    snapshot: &mut Snapshot,
) -> io::Result<()> {
    let account = library.current_sources()?;
    let mut servers = account
        .sources
        .iter()
        .filter_map(|source| {
            source
                .id
                .filter(|_| source.source_type.as_deref() == Some("subsonic"))
                .map(|id| (id, source))
        })
        .peekable();
    if servers.peek().is_some() && snapshot.account != Some(account.user.id) {
        refresh_sources(library, snapshot, false)?;
        publish(shared, snapshot);
    }
    for (id, source) in servers {
        let unreachable_before = snapshot.unreachable_server;
        let result = sync_server(library, source, false, shared, snapshot);
        let reachability_changed = unreachable_before != snapshot.unreachable_server;
        let had_progress = snapshot.syncing_server.take().is_some();
        snapshot.busy = false;
        snapshot.progress.clear();
        match result {
            Ok(summary) if !summary.unchanged => {
                shared.request_covers(id);
                snapshot.catalog_revision = snapshot.catalog_revision.wrapping_add(1);
                snapshot.message = server_sync_message(summary);
            }
            Ok(_) if source.sync_error.is_none() && !reachability_changed => {
                shared.request_covers(id);
                continue;
            }
            Ok(_) => {
                shared.request_covers(id);
                snapshot.message.clear();
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                if had_progress {
                    snapshot.message = "Cancelled. Completed work is kept.".into();
                    publish(shared, snapshot);
                }
                break;
            }
            Err(error) => {
                let message = error.to_string();
                if !had_progress
                    && !reachability_changed
                    && source.sync_error.as_deref() == Some(&message)
                {
                    continue;
                }
                snapshot.message = message;
            }
        }
        refresh_after_job(library, snapshot);
        publish(shared, snapshot);
    }
    Ok(())
}

fn sync_server(
    library: &mut LibraryWorker,
    source: &lw_core::Source,
    allow_prompt: bool,
    shared: &Shared,
    snapshot: &mut Snapshot,
) -> io::Result<crate::library::subsonic::SyncSummary> {
    let result = library.sync_server(
        source,
        allow_prompt,
        &shared.cancelled,
        &mut |count, total| {
            snapshot.syncing_server = source.id;
            show_server_progress(shared, snapshot, count, total);
        },
    );
    match &result {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NetworkUnreachable
                    | io::ErrorKind::HostUnreachable
                    | io::ErrorKind::NotConnected
            ) =>
        {
            if snapshot.unreachable_server.is_none() {
                snapshot.unreachable_server = source.id;
            }
        }
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
        _ if snapshot.unreachable_server == source.id => snapshot.unreachable_server = None,
        _ => {}
    }
    result
}

fn server_sync_message(summary: crate::library::subsonic::SyncSummary) -> String {
    if summary.unchanged {
        "Server library is up to date.".into()
    } else if summary.complete {
        format!("{} server songs indexed.", summary.songs)
    } else {
        format!(
            "{} server songs indexed. The server reported a different total.",
            summary.songs
        )
    }
}
fn backup_source(
    library: &mut LibraryWorker,
    target: Target,
    selection: Option<&FileSelection>,
    shared: &Shared,
    snapshot: &mut Snapshot,
) -> io::Result<String> {
    let source = library.source_target(target)?;
    if source.source_type.as_deref() != Some("subsonic") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a server source",
        ));
    }
    let (access, bookmark) = if let Some(selection) = selection {
        let (bookmark, access) = library.folder_access_selected(
            selection.path(),
            now(),
            &shared.cancelled,
            Some(selection),
        )?;
        (access, Some(bookmark))
    } else {
        let bookmark = source
            .bookmark
            .as_deref()
            .ok_or_else(|| io::Error::other("Choose a backup folder first"))?;
        let access = Access::resolve(bookmark)?;
        let replacement = access.renewed_bookmark().map(<[u8]>::to_vec);
        (access, replacement)
    };
    if let Some(bookmark) = bookmark {
        let current = library.source_target(target)?;
        if current.bookmark != source.bookmark || shared.cancelled.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if !library
            .repository
            .update_source_bookmark(target.source, &bookmark, source.bookmark.as_deref())
            .map_err(io::Error::other)?
        {
            return Err(io::Error::other("The backup folder changed. Try again."));
        }
    }
    let mut last = Instant::now();
    snapshot.progress = "Backing up to server…".into();
    publish(shared, snapshot);
    let result =
        library.backup_server(&source, access.path(), &shared.cancelled, &mut |count| {
            if count == 1 || last.elapsed().as_millis() >= 100 {
                snapshot.progress = format!("Backing up: {count} files checked");
                publish(shared, snapshot);
                last = Instant::now();
            }
        })?;
    let mut message = format!("{} copied, {} skipped.", result.copied, result.skipped);
    if result.scan_timed_out {
        message.push_str(" The server is still scanning. Rescan later to update the library.");
    } else {
        shared.request_covers(target.source);
    }
    Ok(message)
}

fn execute(
    library: &mut LibraryWorker,
    job: Job,
    shared: &Shared,
    snapshot: &mut Snapshot,
) -> io::Result<String> {
    if shared.cancelled.load(Ordering::SeqCst) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let (mut location, rescan, single) = match job {
        Job::Server(request) => {
            return match request {
                Request::SaveServer {
                    user,
                    edit,
                    url,
                    username,
                    password,
                } => {
                    snapshot.progress = "Connecting to server…".into();
                    snapshot.server_error.clear();
                    publish(shared, snapshot);
                    let mut saved = false;
                    let before = snapshot.sources.clone();
                    let result = library.save_server(
                        user,
                        edit.map(|target| target.source),
                        &url,
                        &username,
                        password,
                        &shared.cancelled,
                        &mut |count, total| {
                            // The server took the sign-in: the form can close while its songs arrive.
                            snapshot.servers_saved +=
                                u64::from(!std::mem::replace(&mut saved, true));
                            show_server_progress(shared, snapshot, count, total);
                        },
                    );
                    let source = match result {
                        Ok(source) => source,
                        Err(error) => {
                            snapshot.server_error = server_problem(&error);
                            return Err(error);
                        }
                    };
                    snapshot.servers_saved += u64::from(!saved);
                    if let Some(id) = source.id {
                        shared.request_covers(id);
                    }
                    snapshot.directory = None;
                    snapshot.back_directory = None;
                    Ok(if edit.is_some() {
                        "Server updated."
                    } else if before.iter().any(|known| Some(known.id) == source.id) {
                        "This server was already added. It is up to date now."
                    } else {
                        "Server added."
                    }
                    .into())
                }
                Request::BackupSource(target) => {
                    backup_source(library, target, None, shared, snapshot)
                }
            };
        }
        Job::BackupFolder { target, path } => {
            return backup_source(library, target, Some(&path), shared, snapshot);
        }
        Job::Remove(target) => {
            library.remove_source(target, &shared.cancelled)?;
            snapshot.directory = None;
            snapshot.back_directory = None;
            return Ok("Folder removed from the library. Files were not deleted.".into());
        }
        Job::Selection {
            user,
            paths,
            dropped,
            grants,
        } => {
            let user = match user {
                Some(user) => user,
                None => library.current_sources()?.user.id,
            };
            let mut last = Instant::now();
            let import = if dropped {
                LibraryWorker::add_dropped
            } else {
                LibraryWorker::add_audio
            };
            let mut progress = |stage: &str, completed: usize, total: usize| {
                if completed <= 1 || last.elapsed().as_millis() >= 100 {
                    snapshot.progress = if total == 0 {
                        format!("{stage}: {completed} items")
                    } else {
                        format!("{stage}: {completed} of {total} files")
                    };
                    publish(shared, snapshot);
                    last = Instant::now();
                }
            };
            let selection = if let Some(grants) = grants {
                library.add_audio_granted(
                    user,
                    (&paths, &grants),
                    now(),
                    &shared.cancelled,
                    &mut progress,
                )?
            } else {
                import(
                    library,
                    user,
                    &paths,
                    now(),
                    &shared.cancelled,
                    &mut progress,
                )?
            };
            let location = Location {
                user,
                source: selection
                    .source
                    .id
                    .ok_or_else(|| io::Error::other("Source is not saved"))?,
                parent: Some(selection.source.path_id),
            };
            refresh_sources(library, snapshot, false)?;
            if dropped {
                snapshot.directory = None;
                snapshot.back_directory = None;
            } else {
                browse_directory(library, snapshot, location)?;
            }
            let count = selection.songs.len();
            snapshot.selection = Some(lw_ui::files::Selection {
                revision: snapshot.catalog_revision.wrapping_add(1),
                songs: selection.songs,
                context: selection.context,
                dropped,
            });
            return Ok(format!("{count} selected tracks added."));
        }
        Job::Reconnect { target, path } => {
            let source =
                library.reconnect_selected_folder(target, &path, now(), &shared.cancelled)?;
            let location = Location {
                user: target.user,
                source: target.source,
                parent: Some(source.path_id),
            };
            refresh_sources(library, snapshot, false)?;
            browse_directory(library, snapshot, location)?;
            (location, true, None)
        }
        Job::Add { user, path } => {
            let source = library.register_selected_folder(user, &path, now(), &shared.cancelled)?;
            let location = Location {
                user,
                source: source
                    .id
                    .ok_or_else(|| io::Error::other("Source is not saved"))?,
                parent: Some(source.path_id),
            };
            (location, true, None)
        }
        Job::Observe(..) | Job::SyncServers => unreachable!(),
        Job::Rescan(location) => (location, true, None),
        Job::RescanAll => return rescan_all(library, shared, snapshot),
        Job::Import(location) => (location, false, None),
        Job::ImportPath { user, source, path } => (
            Location {
                user,
                source,
                parent: None,
            },
            false,
            Some(path),
        ),
    };
    let mut source = library.owned_source(location.user, location.source)?;
    let mut last = Instant::now();
    if source.source_type.as_deref() == Some("subsonic") {
        if !rescan {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Server songs are imported by syncing the source",
            ));
        }
        snapshot.syncing_server = source.id;
        snapshot.directory = None;
        snapshot.back_directory = None;
        snapshot.progress = "Checking server…".into();
        publish(shared, snapshot);
        let summary = sync_server(library, &source, true, shared, snapshot)?;
        shared.request_covers(location.source);
        return Ok(server_sync_message(summary));
    }
    if rescan {
        let mut count = 0;
        source = library.scan_source(location.source, now(), &shared.cancelled, &mut |_| {
            count += 1;
            if count == 1 || last.elapsed().as_millis() >= 100 {
                snapshot.progress = format!("Indexing: {count} items");
                publish(shared, snapshot);
                last = Instant::now();
            }
        })?;
        location.parent = Some(source.path_id);
    }
    let selected = if let Some(path) = single {
        vec![
            library
                .repository
                .source_path_by_id(location.source, path)
                .map_err(io::Error::other)?
                .ok_or_else(|| io::Error::other("This file was removed. Refresh its source."))?,
        ]
    } else {
        let parent = location.parent.unwrap_or(source.path_id);
        if parent != source.path_id {
            let path = library
                .repository
                .source_path_by_id(location.source, parent)
                .map_err(io::Error::other)?
                .filter(|path| path.is_directory)
                .ok_or_else(|| io::Error::other("This folder was removed. Refresh its source."))?;
            vec![path]
        } else {
            library
                .repository
                .source_paths(location.source, Some(parent))
                .map_err(io::Error::other)?
        }
    };
    let summary = library.import_paths(
        &selected,
        now(),
        &shared.cancelled,
        &mut |_, completed, total| {
            if completed == 0 || last.elapsed().as_millis() >= 100 {
                snapshot.progress = format!("Importing: {completed} of {total} files");
                publish(shared, snapshot);
                last = Instant::now();
            }
        },
    )?;
    refresh_sources(library, snapshot, false)?;
    browse_directory(library, snapshot, location)?;
    Ok(format!(
        "{} imported, {} unchanged, {} awaiting download.",
        summary.imported, summary.skipped, summary.deferred
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lw_apple_sys::preferences::{AppPaths, Preferences};
    use lw_ui::files::Request;
    use std::{sync::mpsc, time::Duration};
    extern "C" fn wake() {}
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn until(worker: &mut FilesWorker, done: impl Fn(&Snapshot) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            worker.poll();
            if done(worker.snapshot()) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "folder worker did not finish: {} / {}",
                worker.snapshot().progress,
                worker.snapshot().message
            );
            std::thread::yield_now();
        }
    }

    #[test]
    fn server_sync_commands_recover_a_legacy_stamp_and_publish_source_status() {
        use crate::library::subsonic::Remote;
        use std::collections::VecDeque;

        const OK: &str = r#"{"subsonic-response":{"status":"ok"}}"#;
        const IDLE: &str = r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":false,"count":2,"lastScan":123}}}"#;
        const SCANNING: &str =
            r#"{"subsonic-response":{"status":"ok","scanStatus":{"scanning":true}}}"#;
        const FAILED: &str = r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong password"}}}"#;
        const PAGE: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{"song":[{"id":"one","title":"One","suffix":"flac"},{"id":"two","title":"Two","suffix":"flac"}]}}}"#;
        const EMPTY: &str = r#"{"subsonic-response":{"status":"ok","searchResult3":{}}}"#;

        struct Server {
            replies: VecDeque<(&'static str, &'static str)>,
            page_gate: mpsc::Receiver<()>,
        }
        impl Remote for Server {
            fn get(&mut self, url: &str) -> io::Result<Vec<u8>> {
                let (method, reply) = self.replies.pop_front().expect("unexpected server request");
                assert!(url.contains(method));
                if reply == EMPTY {
                    self.page_gate.recv_timeout(Duration::from_secs(2)).unwrap();
                }
                Ok(reply.as_bytes().to_vec())
            }
        }

        let base = std::env::temp_dir().join(format!("lw-server-upgrade-{}", std::process::id()));
        let _cleanup = Cleanup(base.clone());
        std::fs::create_dir_all(&base).unwrap();
        let (resume, page_gate) = mpsc::channel();
        let mut worker = FilesWorker::open_quiet(
            move || {
                let database = base.join("library.sqlite");
                let open = || {
                    LibraryWorker::open(
                        &database,
                        Preferences::open(Some(&format!(
                            "localwave.server-upgrade.{}",
                            std::process::id()
                        )))?,
                        AppPaths {
                            documents: base.join("Documents"),
                            caches: base.join("Caches"),
                            temporary: base.join("tmp"),
                            test_database: None,
                        },
                        crate::library::headless_table_styles(),
                    )
                };
                let mut library = open()?;
                let user = library.current_sources()?.user.id;
                let (source, _) = library
                    .repository
                    .register_remote_source(user, "https://listener@music.example.test/", 100.0)
                    .map_err(io::Error::other)?;
                library
                    .repository
                    .upsert_song(
                        &lw_core::Song {
                            title: "One".into(),
                            file_extension: Some("flac".into()),
                            source_id: source.id,
                            relative_path: Some("one".into()),
                            ..Default::default()
                        },
                        100.0,
                    )
                    .map_err(io::Error::other)?;
                drop(library);
                lw_sqlite::Connection::open(database.to_str().unwrap())
                    .map_err(io::Error::other)?
                    .execute_batch(
                        "ALTER TABLE sources DROP COLUMN remoteSyncFormat;
                        UPDATE sources SET totalPaths=2,lastSyncedAt='1970-01-01T00:02:03.000'",
                    )
                    .map_err(io::Error::other)?;
                let mut library = open()?;
                library.server_remote = Some(Box::new(Server {
                    replies: [
                        ("/ping?", OK),
                        ("/getScanStatus?", IDLE),
                        ("/search3?", PAGE),
                        ("songOffset=2", EMPTY),
                        ("/getScanStatus?", IDLE),
                        ("/ping?", OK),
                        ("/getScanStatus?", SCANNING),
                        ("/ping?", FAILED),
                        ("/ping?", OK),
                        ("/getScanStatus?", IDLE),
                    ]
                    .into(),
                    page_gate,
                }));
                Ok(library)
            },
            wake,
            None,
        )
        .unwrap();

        worker.sync_servers();
        until(&mut worker, |s| s.progress == "Syncing… 2 of 2");
        let location = Location {
            user: worker.snapshot().account.unwrap(),
            source: worker.snapshot().syncing_server.unwrap(),
            parent: None,
        };
        worker.sync_servers(); // The first HTTP request is still in flight.
        resume.send(()).unwrap();
        let shared = worker.shared.clone();
        let settled = || !shared.inbox.lock().unwrap().sync_servers;
        until(&mut worker, |s| {
            !s.busy && s.catalog_revision == 1 && settled()
        });
        assert_eq!(worker.snapshot().sources[0].count, "2 songs");

        worker.sync_servers();
        until(&mut worker, |s| {
            s.sources[0].error.as_deref() == Some("Server is still scanning…") && settled()
        });
        assert_eq!(worker.snapshot().catalog_revision, 1);
        for expected in [Some("Subsonic error 40: Wrong username or password"), None] {
            let revision = worker.snapshot().catalog_revision;
            worker.request(Request::Rescan(location)).unwrap();
            until(&mut worker, |s| !s.busy && s.catalog_revision > revision);
            assert_eq!(worker.snapshot().sources[0].error.as_deref(), expected);
            assert_eq!(worker.snapshot().sources[0].count, "2 songs");
        }
        assert_eq!(worker.snapshot().message, "Server library is up to date.");
    }

    #[test]
    fn server_source_requests_publish_worker_errors_and_hide_username() {
        let base = std::env::temp_dir().join(format!("lw-files-server-{}", std::process::id()));
        let _cleanup = Cleanup(base.clone());
        std::fs::create_dir_all(&base).unwrap();
        let backup = base.join("Backup");
        std::fs::create_dir(&backup).unwrap();
        let mut worker = FilesWorker::open_quiet(
            move || {
                let preferences = Preferences::open(Some(&format!(
                    "localwave.files-server.{}",
                    std::process::id()
                )))?;
                preferences.set_no_network(true);
                let mut library = LibraryWorker::open(
                    &base.join("library.sqlite"),
                    preferences,
                    AppPaths {
                        documents: base.join("Documents"),
                        caches: base.join("Caches"),
                        temporary: base.join("tmp"),
                        test_database: None,
                    },
                    crate::library::headless_table_styles(),
                )?;
                let user = library.current_sources()?.user.id;
                library
                    .repository
                    .create_source(&lw_core::Source {
                        user_id: user,
                        path_id: 7,
                        dir_path: "https://listener@music.example.ts.net:443/".into(),
                        source_type: Some("subsonic".into()),
                        ..Default::default()
                    })
                    .map_err(io::Error::other)?;
                Ok(library)
            },
            wake,
            None,
        )
        .unwrap();
        worker.request(Request::Roots).unwrap();
        until(&mut worker, |snapshot| snapshot.account.is_some());
        let user = worker.snapshot().account.unwrap();
        let folder = &worker.snapshot().sources[0];
        assert!(folder.is_server);
        assert_eq!(folder.name, "music.example.ts.net");
        assert_eq!(folder.path, "music.example.ts.net:443");
        let target = Target {
            user,
            source: folder.id,
            root: folder.root,
        };
        assert!(!folder.has_backup_folder);
        for (request, error) in [
            (
                super::Request::SaveServer {
                    user,
                    edit: None,
                    url: "https://music.example.ts.net?invalid=true".into(),
                    username: "listener".into(),
                    password: "fixture-secret".into(),
                },
                "Expected an HTTPS server URL without a query or fragment",
            ),
            (
                super::Request::BackupSource(target),
                "Choose a backup folder first",
            ),
        ] {
            let started = worker.snapshot().revision;
            worker.request_server(request).unwrap();
            until(&mut worker, |snapshot| {
                snapshot.revision > started && !snapshot.busy && snapshot.message == error
            });
            assert_eq!(worker.snapshot().sources.len(), 1);
        }
        let (selection, _) = crate::host::test_grants::file_selection(&backup).unwrap();
        let before = worker.snapshot().catalog_revision;
        worker.backup_folder_selected(target, selection).unwrap();
        until(&mut worker, |snapshot| {
            !snapshot.busy && snapshot.catalog_revision > before
        });
        assert!(worker.snapshot().sources[0].has_backup_folder);
        let offline = io::Error::from(io::ErrorKind::NotConnected).to_string();
        assert_eq!(worker.snapshot().message, offline);
        let before = worker.snapshot().catalog_revision;
        worker
            .request(Request::Rescan(Location {
                user,
                source: target.source,
                parent: None,
            }))
            .unwrap();
        until(&mut worker, |snapshot| {
            !snapshot.busy && snapshot.catalog_revision > before
        });
        assert_eq!(worker.snapshot().message, offline);
        assert_eq!(worker.snapshot().unreachable_server, Some(target.source));
    }

    #[test]
    fn debounce_coalesces_marks_and_reports_deadlines_from_the_injected_clock() {
        let start = Instant::now();
        let quiet = Duration::from_secs(2);
        let path = Path::new("/Music/song.flac");
        let mut debounce = Debounce::default();
        assert_eq!(debounce.next(start), None);
        debounce.mark(1, Some(path), start, quiet);
        debounce.mark(1, Some(path), start + Duration::from_secs(1), quiet);
        debounce.mark(2, None, start + Duration::from_secs(1), quiet);
        debounce.mark(3, None, start + Duration::from_millis(500), quiet);
        assert_eq!(
            debounce.take_due(start + Duration::from_secs(3)),
            Some((3, None))
        );
        assert_eq!(debounce.next(start), Some(Duration::from_secs(3)));
        assert_eq!(debounce.take_due(start + Duration::from_secs(2)), None);
        assert_eq!(
            debounce.take_due(start + Duration::from_secs(3)),
            Some((1, Some(HashSet::from([path.to_owned()]))))
        );
        debounce.forget(2);
        assert_eq!(debounce.take_due(start + Duration::from_secs(9)), None);
        assert_eq!(debounce.next(start), None);
        for i in 0..=MAX_OBSERVED_PATHS {
            debounce.mark(
                1,
                Some(Path::new(&format!("/Music/{i}.flac"))),
                start,
                quiet,
            );
        }
        assert_eq!(debounce.take_due(start + quiet), Some((1, None)));
    }

    #[test]
    fn observer_refreshes_availability_and_imports_only_catalog_changes() {
        let base = std::env::temp_dir().join(format!("lw-files-dirty-{}", std::process::id()));
        let _cleanup = Cleanup(base.clone());
        let music = base.join("Music");
        let album = music.join("Album");
        std::fs::create_dir_all(&album).unwrap();
        let tagged = include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged.flac");
        let first = album.join("01.flac");
        std::fs::write(&first, tagged).unwrap();
        let worker_base = base.clone();
        let mut worker = FilesWorker::open_quiet(
            move || {
                LibraryWorker::open(
                    &worker_base.join("library.sqlite"),
                    Preferences::open(Some(&format!(
                        "localwave.files-dirty.{}",
                        std::process::id()
                    )))?,
                    AppPaths {
                        documents: worker_base.join("Documents"),
                        caches: worker_base.join("Caches"),
                        temporary: worker_base.join("tmp"),
                        test_database: None,
                    },
                    crate::library::headless_table_styles(),
                )
            },
            wake,
            None,
        )
        .unwrap();
        worker.request(Request::Roots).unwrap();
        until(&mut worker, |snapshot| snapshot.account.is_some());
        let user = worker.snapshot().account.unwrap();
        let (selection, _) = crate::host::test_grants::file_selection(&music).unwrap();
        worker.add_folder_selected(user, selection).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 1 && !snapshot.busy
        });
        let (source, root) = {
            let folder = &worker.snapshot().sources[0];
            (folder.id, folder.root)
        };
        let notify = |worker: &FilesWorker, path: Option<&Path>| {
            let mut inbox = worker.shared.inbox.lock().unwrap();
            inbox
                .dirty
                .mark(source, path, Instant::now(), Duration::ZERO);
            worker.shared.changed.notify_one();
        };
        let settled = |worker: &FilesWorker| {
            let inbox = worker.shared.inbox.lock().unwrap();
            !inbox.busy && inbox.dirty.0.is_empty()
        };
        let repository =
            lw_core::LibraryRepository::open(base.join("library.sqlite").to_str().unwrap())
                .unwrap();
        let first_path = || {
            repository
                .source_path(source, "Album/01.flac")
                .unwrap()
                .unwrap()
        };
        let persisted_source = || repository.source(source).unwrap().unwrap();
        let location = Location {
            user,
            source,
            parent: Some(first_path().parent_path_id.unwrap()),
        };
        worker.request(Request::Browse(location)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot
                .directory
                .as_ref()
                .is_some_and(|dir| dir.location == location)
        });

        let saved = persisted_source();
        let indexed = first_path();
        let mut song = repository
            .song_at_source_path(source, &indexed.relative_path)
            .unwrap()
            .unwrap();
        let song_id = song.id.unwrap();
        // Model a download: the last probe found the file off device, but its size/date are unchanged.
        repository
            .update_song_availability(song_id, FileAvailability::InCloud)
            .unwrap();
        notify(&worker, Some(&first));
        until(&mut worker, |snapshot| {
            assert!(snapshot.progress.is_empty());
            snapshot.catalog_revision == 2
        });
        song.source_availability = Some(FileAvailability::OnDevice);
        assert_eq!(repository.get_song(song_id).unwrap().unwrap(), song);
        assert_eq!(persisted_source(), saved);
        assert_eq!(first_path(), indexed);

        // A content write imports the affected path without replacing the index.
        let mut edited = tagged.to_vec();
        edited.push(0);
        std::fs::write(&first, edited).unwrap();
        notify(&worker, Some(&first));
        until(&mut worker, |snapshot| snapshot.catalog_revision == 3);
        assert_ne!(first_path().file_hash_sha256, indexed.file_hash_sha256);
        assert_eq!(first_path().run_id, indexed.run_id);

        // Coarse notifications can follow the leaf notification. The song's saved version is current.
        for event in [Some(first.as_path()), None] {
            notify(&worker, event);
            let deadline = Instant::now() + Duration::from_secs(2);
            while !settled(&worker) {
                worker.poll();
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            worker.poll();
            assert_eq!(worker.snapshot().catalog_revision, 3);
            assert_eq!(persisted_source(), saved);
        }

        let added = music.join("02.m4a");
        std::fs::write(
            &added,
            include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged-m4a.m4a"),
        )
        .unwrap();
        notify(&worker, Some(&added));
        until(&mut worker, |snapshot| snapshot.catalog_revision == 4);
        assert!(
            repository
                .source_path(source, "02.m4a")
                .unwrap()
                .unwrap()
                .file_hash_sha256
                .is_some()
        );
        assert_eq!(
            worker.snapshot().directory.as_ref().unwrap().location,
            location
        );

        std::fs::remove_file(&added).unwrap();
        notify(&worker, Some(&added));
        until(&mut worker, |snapshot| snapshot.catalog_revision == 5);
        assert!(repository.source_path(source, "02.m4a").unwrap().is_none());
        assert!(
            repository
                .song_at_source_path(source, "02.m4a")
                .unwrap()
                .is_none()
        );
        let target = Target { user, source, root };
        worker.request(Request::Remove(target)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.sources.is_empty() && !snapshot.busy
        });
    }

    #[test]
    fn rescan_all_indexes_every_source_and_stays_off_the_folder_pages() {
        let base = std::env::temp_dir().join(format!("lw-files-rescan-all-{}", std::process::id()));
        let _cleanup = Cleanup(base.clone());
        let folders = [base.join("One"), base.join("Two")];
        for folder in &folders {
            std::fs::create_dir_all(folder).unwrap();
        }
        let worker_base = base.clone();
        let mut worker = FilesWorker::open_quiet(
            move || {
                LibraryWorker::open(
                    &worker_base.join("library.sqlite"),
                    Preferences::open(Some(&format!(
                        "localwave.files-rescan-all.{}",
                        std::process::id()
                    )))?,
                    AppPaths {
                        documents: worker_base.join("Documents"),
                        caches: worker_base.join("Caches"),
                        temporary: worker_base.join("tmp"),
                        test_database: None,
                    },
                    crate::library::headless_table_styles(),
                )
            },
            wake,
            None,
        )
        .unwrap();
        worker.request(Request::Roots).unwrap();
        until(&mut worker, |snapshot| snapshot.account.is_some());
        let user = worker.snapshot().account.unwrap();
        for (index, folder) in folders.iter().enumerate() {
            let (selection, _) = crate::host::test_grants::file_selection(folder).unwrap();
            worker.add_folder_selected(user, selection).unwrap();
            until(&mut worker, |snapshot| {
                snapshot.catalog_revision == index as u64 + 1 && !snapshot.busy
            });
        }
        let tagged = include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged.flac");
        for folder in &folders {
            std::fs::write(folder.join("new.flac"), tagged).unwrap();
        }
        worker.request(Request::Roots).unwrap();
        until(&mut worker, |snapshot| snapshot.directory.is_none());
        worker.request(Request::RescanAll).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.message == "All sources rescanned." && !snapshot.busy
        });
        assert!(worker.snapshot().directory.is_none());
        let repository =
            lw_core::LibraryRepository::open(base.join("library.sqlite").to_str().unwrap())
                .unwrap();
        let sources = repository.sources(user).unwrap();
        assert_eq!(sources.len(), 2);
        for source in &sources {
            let id = source.id.unwrap();
            assert!(repository.source_path(id, "new.flac").unwrap().is_some());
        }
        // identical files share one song row, so both imports ran into it
        assert_eq!(repository.song_count("").unwrap(), 1);
        assert!(sources[1].is_current);
    }

    #[test]
    fn a_first_drop_opens_the_lazy_worker_and_empty_folders_do_not_request_playback() {
        let base = std::env::temp_dir().join(format!("lw-first-drop-{}", std::process::id()));
        let _cleanup = Cleanup(base.clone());
        let folder = base.join("Empty music");
        std::fs::create_dir_all(&folder).unwrap();
        let worker_base = base.clone();
        let mut worker = FilesWorker::open(
            move || {
                LibraryWorker::open(
                    &worker_base.join("library.sqlite"),
                    Preferences::open(Some(&format!(
                        "localwave.first-drop.{}",
                        std::process::id()
                    )))?,
                    AppPaths {
                        documents: worker_base.join("Documents"),
                        caches: worker_base.join("Caches"),
                        temporary: worker_base.join("tmp"),
                        test_database: None,
                    },
                    crate::library::headless_table_styles(),
                )
            },
            wake,
        )
        .unwrap();
        assert!(worker.snapshot().account.is_none());
        worker.drop_files(None, vec![folder]).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 1 && !snapshot.busy
        });
        assert!(worker.snapshot().account.is_some());
        assert_eq!(worker.snapshot().sources.len(), 1);
        assert!(worker.snapshot().directory.is_none());
        let selection = worker.snapshot().selection.as_ref().unwrap();
        assert!(selection.dropped);
        assert!(selection.songs.is_empty());
        assert_eq!(selection.context.title(), "Dropped music");
        assert!(
            worker
                .snapshot()
                .message
                .contains("0 selected tracks added")
        );
    }

    #[test]
    fn files_mailbox_coalesces_browsing_bounds_mutation_and_returns_old_snapshots_to_worker() {
        let (started, seen) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        struct Release(mpsc::SyncSender<()>);
        impl Drop for Release {
            fn drop(&mut self) {
                let _ = self.0.try_send(());
            }
        }
        let mut worker = FilesWorker::open(
            move || {
                started.send(()).unwrap();
                blocked.recv().unwrap();
                Err(io::ErrorKind::Interrupted.into())
            },
            wake,
        )
        .unwrap();
        let release = Release(release);
        worker.request(Request::Roots).unwrap();
        seen.recv_timeout(Duration::from_secs(1)).unwrap();
        let location = Location {
            user: 1,
            source: 2,
            parent: None,
        };
        for parent in 0..100 {
            worker
                .request(Request::Browse(Location {
                    parent: Some(parent),
                    ..location
                }))
                .unwrap();
        }
        assert_eq!(
            worker.shared.inbox.lock().unwrap().browse,
            Some(Request::Browse(Location {
                parent: Some(99),
                ..location
            }))
        );
        worker.add_folder(1, PathBuf::from("/Music")).unwrap();
        assert_eq!(
            worker
                .request(Request::Rescan(location))
                .unwrap_err()
                .kind(),
            io::ErrorKind::WouldBlock
        );
        worker.request(Request::Cancel).unwrap();
        assert!(worker.shared.cancelled.load(Ordering::SeqCst));
        // Keep a weak reference so the exact last owner is observable before native setup resumes.
        let mut snapshot = Snapshot {
            revision: 3,
            ..Default::default()
        };
        publish(&worker.shared, &mut snapshot);
        worker.poll();
        let old = Arc::downgrade(&worker.snapshot);
        publish(&worker.shared, &mut snapshot);
        mem_sys::local_reset();
        assert!(worker.poll());
        assert!(
            old.upgrade().is_some(),
            "poll must retain, not free, its previous snapshot"
        );
        for _ in 0..100 {
            assert!(!worker.poll());
        }
        assert_eq!(mem_sys::local_alloc_count(), 0);
        publish(&worker.shared, &mut snapshot);
        assert!(
            old.upgrade().is_none(),
            "publication drains retired storage on the worker path"
        );
        release.0.send(()).unwrap();
        until(&mut worker, |snapshot| !snapshot.message.is_empty());
    }

    #[test]
    fn files_worker_adds_and_imports_recursive_folders_browses_rescans_and_rejects_stale_accounts()
    {
        let base = std::env::temp_dir().join(format!("lw-files-worker-{}", std::process::id()));
        let _cleanup = Cleanup(base.clone());
        let music = base.join("Original music 名前");
        std::fs::create_dir_all(music.join("Album")).unwrap();
        std::fs::write(
            music.join("Album/01.flac"),
            include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged.flac"),
        )
        .unwrap();
        std::fs::write(music.join("notes.txt"), "not audio").unwrap();
        let worker_base = base.clone();
        let mut worker = FilesWorker::open_quiet(
            move || {
                LibraryWorker::open(
                    &worker_base.join("library.sqlite"),
                    Preferences::open(Some(&format!(
                        "localwave.files-worker.{}",
                        std::process::id()
                    )))?,
                    AppPaths {
                        documents: worker_base.join("Documents"),
                        caches: worker_base.join("Caches"),
                        temporary: worker_base.join("tmp"),
                        test_database: None,
                    },
                    crate::library::headless_table_styles(),
                )
            },
            wake,
            // Exact revision counts and heavy coordinated I/O: observing the source adds latency.
            None,
        )
        .unwrap();
        worker.request(Request::Roots).unwrap();
        until(&mut worker, |snapshot| snapshot.account.is_some());
        let user = worker.snapshot().account.unwrap();
        let (selection, identity) = crate::host::test_grants::file_selection(&music).unwrap();
        worker.add_folder_selected(user, selection).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 1 && !snapshot.busy
        });
        assert_eq!(worker.snapshot().sources.len(), 1);
        crate::host::test_grants::assert_used(identity, 1);
        assert!(
            worker.snapshot().message.starts_with("1 imported"),
            "{}",
            worker.snapshot().message
        );
        let directory = worker.snapshot().directory.as_ref().unwrap();
        assert_eq!(
            directory.entries.len(),
            2,
            "the desktop list shows non-audio files after folders and audio"
        );
        assert_eq!(directory.entries[0].name, "Album");
        assert_eq!(directory.entries[0].kind, "Folder · 1 song");
        assert!(directory.entries[0].size.ends_with(" MB"));
        let notes = &directory.entries[1];
        assert_eq!(
            (
                notes.name.as_str(),
                notes.kind.as_str(),
                notes.glyph,
                notes.audio
            ),
            ("notes.txt", "Not audio", None, false)
        );
        assert_eq!((directory.non_audio, directory.songs.len()), (1, 1));
        assert!(
            !directory.show_non_audio,
            "the setting only affects compact lists"
        );
        assert_eq!(
            directory.entries[0].songs, directory.songs,
            "a folder row carries its songs for Play folder"
        );
        assert!(directory.entries[1].songs.is_empty());
        assert_eq!(directory.hidden_label, "1 non-audio file hidden ·");
        assert!(
            directory.summary.starts_with("1 song · "),
            "{}",
            directory.summary
        );
        assert!(directory.summary.ends_with(" offline"));
        assert_eq!(directory.title, "Original music 名前");
        assert_eq!(directory.breadcrumb, "", "no breadcrumb at the source root");
        let root = directory.location;
        let nested = Location {
            parent: Some(directory.entries[0].id),
            ..root
        };
        let before = worker.snapshot().revision;
        worker.request(Request::Browse(nested)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.revision > before
                && snapshot
                    .directory
                    .as_ref()
                    .is_some_and(|directory| directory.location == nested)
        });
        let directory = worker.snapshot().directory.as_ref().unwrap();
        assert_eq!(directory.up, root.parent);
        let preview = worker
            .snapshot()
            .parent_directory()
            .expect("worker prepared the swipe origin");
        assert_eq!(preview.location, root);
        assert_eq!(preview.entries[0].name, "Album");
        let entry = &directory.entries[0];
        assert_eq!(entry.name, "01.flac");
        assert_eq!(
            (entry.number.as_str(), entry.kind.as_str()),
            ("1", "flac audio")
        );
        assert!(
            entry.size.ends_with(" MB") && entry.time.contains(':'),
            "{} {}",
            entry.size,
            entry.time
        );
        assert!(entry.glyph.is_some_and(|glyph| !glyph.pinned));
        // The compact tabs: the saved song, and which tab lists it (a local file is on device).
        assert_eq!(entry.song, directory.songs.first().copied());
        assert_eq!(directory.filter_counts, ["1", "1", "0"]);
        assert_eq!(
            (&directory.filters[0][..], &directory.filters[1][..]),
            (&[0][..], &[][..])
        );
        assert_eq!(directory.breadcrumb, "Original music 名前 / Album");
        assert_eq!(directory.title, "Album");
        // "Show in folder": a song resolves to its parent folder from anywhere.
        let song = entry.song.unwrap();
        worker.request(Request::Browse(root)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot
                .directory
                .as_ref()
                .is_some_and(|directory| directory.location == root)
        });
        worker.request(Request::Locate { user, song }).unwrap();
        until(&mut worker, |snapshot| {
            snapshot
                .directory
                .as_ref()
                .is_some_and(|directory| directory.location == nested)
        });
        let before = worker.snapshot().revision;
        assert!(
            worker.request(Request::Locate { user, song: -1 }).is_ok(),
            "unknown songs fail on the worker, not the caller"
        );
        // Observe this error before rescan can publish a newer snapshot for the catalog.
        // The earlier page's probed republish can land first.
        until(&mut worker, |snapshot| {
            snapshot.revision > before && !snapshot.message.is_empty()
        });
        assert_eq!(worker.snapshot().message, "This song was removed.");
        let directory = worker.snapshot().directory.as_ref().unwrap();
        assert_eq!(directory.songs.len(), 1);
        assert!(matches!(
            directory.context.as_ref(),
            lw_core::context::PlaybackContext::Folder { name, path_id: Some(_), .. } if name == "Album"
        ));
        std::fs::write(
            music.join("02.flac"),
            include_bytes!("../../../Tests/LocalWaveDataTests/Fixtures/tagged.flac"),
        )
        .unwrap();
        worker.request(Request::Rescan(nested)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 2 && !snapshot.busy
        });
        let directory = worker.snapshot().directory.as_ref().unwrap();
        assert_eq!(
            directory.location, root,
            "rescan updates the entire source, even from a nested page"
        );
        assert_eq!(directory.entries.len(), 3, "Album, 02.flac, then notes.txt");
        assert_eq!(directory.entries[1].name, "02.flac");
        let stale = Location {
            user: user.checked_add(1).unwrap(),
            ..root
        };
        let before = worker.snapshot().revision;
        worker.request(Request::Browse(stale)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.revision > before && !snapshot.message.is_empty()
        });
        assert!(worker.snapshot().directory.is_none());
        assert!(worker.snapshot().account.is_none());
        worker.request(Request::Roots).unwrap();
        until(&mut worker, |snapshot| snapshot.account == Some(user));
        assert_eq!(
            worker.snapshot().sources.len(),
            1,
            "stale requests must not remove the registered source"
        );
        let card = &worker.snapshot().sources[0];
        assert_eq!(card.name, "Original music 名前");
        assert!(card.count == "1 song", "{}", card.count);
        assert_eq!(card.stats, "");
        assert!(card.error.is_none());
        assert!(
            worker.snapshot().offline_usage.ends_with(" GB"),
            "{}",
            worker.snapshot().offline_usage
        );
        assert_eq!(
            worker.snapshot().source_count,
            "",
            "one source needs no count"
        );
        worker
            .add_folder(user, base.join("Documents/CoverArt"))
            .unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 3 && !snapshot.busy
        });
        assert_eq!(worker.snapshot().sources.len(), 1);
        assert!(!worker.snapshot().message.is_empty());
        let target = Target {
            user,
            source: worker.snapshot().sources[0].id,
            root: worker.snapshot().sources[0].root,
        };
        let database = base.join("library.sqlite");
        let (song_id, list_id, other_source, other_song) = {
            let mut repository =
                lw_core::LibraryRepository::open(database.to_str().unwrap()).unwrap();
            let song = repository.search_songs("", 10, 0).unwrap().remove(0);
            let id = song.id.unwrap();
            repository.set_favorite(id, true).unwrap();
            let list = repository.create_playlist("Keep my song IDs", 1.0).unwrap();
            repository.add_playlist_songs(list.id, &[id]).unwrap();
            let other = repository.get_or_create_user(i64::MIN).unwrap();
            let source = repository
                .create_source(&lw_core::Source {
                    user_id: other.id,
                    dir_path: "/Other account".into(),
                    path_id: 17,
                    ..Default::default()
                })
                .unwrap();
            let other_song = repository
                .upsert_song(
                    &lw_core::Song {
                        song_key: 98765,
                        title: "Other account's track".into(),
                        source_id: source.id,
                        ..Default::default()
                    },
                    1.0,
                )
                .unwrap();
            // Exercise a real legacy row whose identity must migrate before reconnecting its root.
            lw_sqlite::Connection::open(database.to_str().unwrap())
                .unwrap()
                .execute(
                    "UPDATE songs SET sourceId=NULL,relativePath=NULL WHERE id=?",
                    &[lw_sqlite::Value::Integer(id)],
                )
                .unwrap();
            (id, list.id, source, other_song)
        };
        let moved = base.join("Reconnected music 名前");
        std::fs::rename(&music, &moved).unwrap();
        let (selection, identity) = crate::host::test_grants::file_selection(&moved).unwrap();
        worker.reconnect_folder_selected(target, selection).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 4 && !snapshot.busy
        });
        assert_eq!(worker.snapshot().sources.len(), 1);
        assert_eq!(worker.snapshot().sources[0].id, target.source);
        crate::host::test_grants::assert_used(identity, 2);
        assert_ne!(worker.snapshot().sources[0].root, target.root);
        assert_eq!(
            worker.snapshot().directory.as_ref().unwrap().entries.len(),
            3,
            "Album, 02.flac and notes.txt: {}",
            worker.snapshot().message
        );
        {
            let repository = lw_core::LibraryRepository::open(database.to_str().unwrap()).unwrap();
            let song = repository.get_song(song_id).unwrap().unwrap();
            assert_eq!(song.source_id, Some(target.source));
            assert!(song.relative_path.is_some());
            assert_eq!(song.is_favorite, 1);
            assert_eq!(
                repository.playlist_songs(list_id).unwrap()[0].id,
                Some(song_id)
            );
        }
        worker.request(Request::Remove(target)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 5 && !snapshot.busy
        });
        assert_eq!(
            worker.snapshot().sources.len(),
            1,
            "the old root captured by a dialog must be rejected"
        );
        worker
            .request(Request::Remove(Target {
                user,
                source: other_source.id.unwrap(),
                root: other_source.path_id,
            }))
            .unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 6 && !snapshot.busy
        });
        assert_eq!(worker.snapshot().sources.len(), 1);
        let current = Target {
            root: worker.snapshot().sources[0].root,
            ..target
        };
        worker.request(Request::Remove(current)).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 7 && !snapshot.busy
        });
        assert!(worker.snapshot().sources.is_empty());
        assert!(worker.snapshot().directory.is_none());
        assert!(moved.join("Album/01.flac").is_file());
        assert!(moved.join("02.flac").is_file());
        let repository = lw_core::LibraryRepository::open(database.to_str().unwrap()).unwrap();
        assert!(repository.get_song(song_id).unwrap().is_none());
        assert!(repository.playlist_songs(list_id).unwrap().is_empty());
        assert_eq!(
            repository.source(other_source.id.unwrap()).unwrap(),
            Some(other_source)
        );
        assert_eq!(
            repository.get_song(other_song.id.unwrap()).unwrap(),
            Some(other_song)
        );
        let paths = vec![moved.join("02.flac"), moved.join("Album/01.flac")];
        let grants: Vec<_> = paths
            .iter()
            .map(|path| crate::host::test_grants::file_selection(path).unwrap())
            .collect();
        let identity = grants[1].1;
        assert!(
            worker
                .add_audio_granted(user, paths.clone(), vec![grants[0].0.clone()])
                .is_err()
        );
        worker
            .add_audio_granted(
                user,
                paths,
                grants.into_iter().map(|(file, _)| file).collect(),
            )
            .unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 8 && !snapshot.busy
        });
        crate::host::test_grants::assert_used(identity, 4);
        assert!(
            worker.snapshot().message.contains("selected tracks added"),
            "{}",
            worker.snapshot().message
        );
        assert_eq!(
            worker.snapshot().directory.as_ref().unwrap().title,
            "Added Files"
        );
        let selection = worker.snapshot().selection.as_ref().unwrap();
        assert_eq!(selection.revision, 8);
        assert_eq!(
            selection.songs.len(),
            1,
            "matching song keys are deduplicated in selection order"
        );
        let imported = repository.get_song(selection.songs[0]).unwrap().unwrap();
        let relative = imported.relative_path.as_deref().unwrap();
        assert!(["02.flac", "01.flac"].contains(&relative));
        assert_eq!(
            imported.local_file_path.as_deref(),
            Some(format!("Added Files/{relative}").as_str())
        );
        assert_eq!(imported.file_state, lw_core::FileState::Copied);
        assert!(moved.join("02.flac").is_file());
        worker.drop_files(None, vec![moved.clone()]).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 9 && !snapshot.busy
        });
        assert!(worker.snapshot().directory.is_none());
        let dropped = worker.snapshot().selection.as_ref().unwrap();
        assert!(dropped.dropped);
        assert!(!dropped.songs.is_empty());
        assert_eq!(dropped.context.title(), "Dropped music");
        let before = worker.snapshot().selection.as_ref().unwrap().revision;
        worker.drop_files(Some(user + 1), vec![moved]).unwrap();
        until(&mut worker, |snapshot| {
            snapshot.catalog_revision == 10 && !snapshot.busy
        });
        assert_eq!(
            worker.snapshot().selection.as_ref().unwrap().revision,
            before
        );
        assert!(!worker.snapshot().message.is_empty());
    }
}
