use super::*;
use lw_ui::browse::{Query, RecentSearches};
use lw_ui::{Intent, ShellState};

#[test]
fn recent_searches_survive_worker_reopen_and_clear() {
    let name = format!("lw-recent-searches-{}", std::process::id());
    let base = std::env::temp_dir().join(&name);
    let suite = format!("localwave.{name}");
    std::fs::create_dir_all(&base).unwrap();
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(base.clone());
    let query = |text| Query::new(text).unwrap();
    let restart = |loaded: RecentSearches,
                   early: Option<RecentSearches>,
                   next: Option<(RecentSearches, bool)>| {
        let owner = shared();
        if let Some(recent) = early {
            owner.inbox.lock().unwrap().record_searches(recent, false);
        }
        let (worker, base, suite) = (owner.clone(), base.clone(), suite.clone());
        let join = std::thread::spawn(move || {
            Worker::run(
                move || {
                    LibraryWorker::open(
                        &base.join("library.sqlite"),
                        lw_apple_sys::preferences::Preferences::open(Some(&suite))?,
                        lw_apple_sys::preferences::AppPaths {
                            documents: base.join("Documents"),
                            caches: base.join("Caches"),
                            temporary: base.join("tmp"),
                            test_database: None,
                        },
                        crate::library::headless_table_styles(),
                    )
                },
                worker,
            );
        });
        let inbox = owner.inbox.lock().unwrap();
        let (mut inbox, deadline) = owner
            .changed
            .wait_timeout_while(inbox, Duration::from_secs(2), |inbox| {
                !inbox.status.initialized
            })
            .unwrap();
        let restored = inbox.startup_searches.take();
        if let Some((recent, clear)) = next {
            inbox.record_searches(recent, clear);
        }
        inbox.closed = true;
        drop(inbox);
        owner.changed.notify_one();
        join.join().unwrap();
        assert!(!deadline.timed_out(), "worker did not initialize");
        assert_eq!(restored, Some(loaded));
    };
    let empty = RecentSearches::default();
    let mut shell = ShellState::default();
    let full = "x".repeat(lw_ui::browse::MAX_QUERY_BYTES);
    for value in [
        "Dismissed oldest",
        "Next oldest",
        "One\nTwo",
        "東京",
        "Björk",
        "Jazz",
        full.as_str(),
        "Jazz",
    ] {
        shell.apply(Intent::RememberSearch(query(value)));
    }
    let saved = shell.take_recent_searches_change().unwrap();
    assert_eq!(
        saved.map(|q| q.as_str().to_owned()),
        [
            "Jazz",
            full.as_str(),
            "Björk",
            "東京",
            "One\nTwo",
            "Next oldest"
        ]
    );
    restart(empty, None, Some((saved, false)));
    shell.apply(Intent::ForgetSearches);
    assert_eq!(shell.take_recent_searches_change(), Some(empty));
    let mut early = empty;
    early[0] = query("Before initialization");
    let mut merged = saved;
    merged.rotate_right(1);
    merged[0] = early[0];
    restart(merged, Some(early), Some((empty, true)));
    restart(empty, None, None);
}
