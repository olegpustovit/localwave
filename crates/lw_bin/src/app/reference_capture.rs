//! Isolated debug screenshots and deterministic reference input.
use super::*;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

impl App {
    pub(super) fn capture_reference(
        &mut self,
        window: &mut Window,
        path: &Path,
        now: f64,
    ) -> Result<(), String> {
        if self.reference_canvas.is_some() {
            let parent = path.parent().ok_or("Missing reference capture directory")?;
            // Compositor-only steps may leave the last published accessibility rectangles behind.
            self.events.clear();
            self.reference_input_frame(window, now)?;
            reference::replay::geometry(&self.ui, self.top_inset, &parent.join("app-layout.tsv"))?;
            if let Some(steps) = reference::replay::load()? {
                let epoch = self.reference_startup.unwrap_or(now + 5.0);
                let mut next = 0;
                let mut previous: Option<f64> = None;
                let mut geometry = String::new();
                let mut timing = String::from("step\tscript_ms\tui_ms\troute\tcollection\n");
                let mut waits = std::fs::File::create(parent.join("worker-waits.tsv"))
                    .map_err(|e| e.to_string())?;
                writeln!(waits, "kind\tscript_ms\twait_ms\toutcome").map_err(|e| e.to_string())?;
                for sample in reference::replay::SAMPLES {
                    while next < steps.len() && steps[next].num("ms") <= sample as f64 {
                        let at = steps[next].num("ms");
                        let time = epoch + at / 1000.0;
                        self.events.clear();
                        if let Some(last) =
                            previous.filter(|last| *last < 0.0 && at - *last >= 150.0)
                        {
                            for prep in [16.0, 60.0, 120.0, 240.0, 480.0].map(|t| last + t) {
                                if prep < at {
                                    self.reference_input_frame(window, epoch + prep / 1000.0)?;
                                }
                            }
                        }
                        // An interrupted animation can move the input target before this press.
                        if previous.is_some_and(|last| at - last >= 16.0)
                            && steps[next].get("label").is_some()
                        {
                            self.reference_input_frame(window, time)?;
                        }
                        previous = Some(at);
                        let start = next;
                        while next < steps.len() && steps[next].num("ms") == at {
                            let step = &steps[next];
                            let target_start = window.time();
                            let deadline = target_start + 1.0;
                            let event = loop {
                                match reference::replay::event(step, &self.ui, time, self.top_inset)
                                {
                                    Ok(event) => break event,
                                    Err(error)
                                        if step.flag("wait")
                                            && self.events.is_empty()
                                            && window.time() < deadline
                                            && error
                                                .starts_with("Reference target unavailable") =>
                                    {
                                        window.wait(Some((window.time() + 0.02).min(deadline)));
                                        self.reference_input_frame(window, time)?;
                                    }
                                    Err(error) => {
                                        if step.flag("wait") {
                                            write_wait(
                                                &mut waits,
                                                "target",
                                                at,
                                                target_start,
                                                window,
                                                false,
                                            )?;
                                        }
                                        return Err(error);
                                    }
                                }
                            };
                            if step.flag("wait") {
                                write_wait(&mut waits, "target", at, target_start, window, true)?;
                            }
                            self.events.push(event);
                            next += 1;
                        }
                        let folders = self.files.snapshot().revision;
                        let queue_len = self
                            .player
                            .catalog()
                            .queue
                            .as_ref()
                            .map_or(0, |queue| queue.entries.len());
                        let lyric_before = self.reference_lyrics().cloned();
                        #[cfg(debug_assertions)]
                        if steps[start..next]
                            .iter()
                            .any(|step| step.str("fence") == "waiting-for-song")
                        {
                            self.player.hold_reference_preparation();
                        }
                        let released = window.time();
                        self.reference_input_frame(window, time)?;
                        for step in &steps[start..next] {
                            let fence = step.str("fence");
                            if !fence.is_empty() {
                                let deadline = released + 2.0;
                                while !self.reference_ready(
                                    step,
                                    folders,
                                    queue_len,
                                    lyric_before.as_ref(),
                                ) && window.time() < deadline
                                {
                                    window.wait(Some((window.time() + 0.008).min(deadline)));
                                    self.reference_input_frame(window, time)?;
                                }
                                let ready = self.reference_ready(
                                    step,
                                    folders,
                                    queue_len,
                                    lyric_before.as_ref(),
                                );
                                write_wait(&mut waits, fence, at, released, window, ready)?;
                                if !ready {
                                    return Err(format!(
                                        "Reference {fence} worker timed out at {at} ms ({})",
                                        step.str("song")
                                    ));
                                }
                            }
                            let _ = writeln!(
                                timing,
                                "{}\t{at}\t{:.3}\t{:?}\t{}",
                                step.str("kind"),
                                (self.ui.now() - epoch) * 1000.0,
                                self.shell_state.route,
                                self.player
                                    .catalog()
                                    .collection(self.shell_state.route)
                                    .map_or("", |group| group.title.as_str())
                                    .replace(['\t', '\r', '\n'], " ")
                            );
                        }
                    }
                    #[cfg(debug_assertions)]
                    lw_ui::motion::begin_reference_poses();
                    self.reference_input_frame(window, epoch + sample as f64 / 1000.0)?;
                    if let Some(step) = steps[..next]
                        .iter()
                        .find(|step| step.str("fence") == "waiting-for-song")
                    {
                        if !self.reference_ready(step, 0, 0, None) {
                            return Err(format!("Reference playback left loading at {sample} ms"));
                        }
                    }
                    #[cfg(debug_assertions)]
                    let (poses, named) = lw_ui::motion::end_reference_poses(&self.ui);
                    #[cfg(not(debug_assertions))]
                    let (poses, named): ([_; 0], [(&str, pxui::Rect, f32); 0]) = ([], []);
                    let route = self.shell_state.route;
                    let collection = self
                        .player
                        .catalog()
                        .collection(route)
                        .map_or("", |group| group.title.as_str());
                    let _ = writeln!(
                        timing,
                        "sample\t{sample}\t{:.3}\t{route:?}\t{}",
                        (self.ui.now() - epoch) * 1000.0,
                        collection.replace(['\t', '\r', '\n'], " ")
                    );
                    reference::replay::geometry_rows(
                        &self.ui,
                        self.top_inset,
                        &mut geometry,
                        Some(sample),
                        &poses,
                    );
                    for (part, rect, alpha) in named {
                        let _ = writeln!(
                            geometry,
                            "{sample}\tpose:{part}\t{alpha}\t0\t{}\t{}\t{}\t{}\t{part}",
                            rect.x,
                            f64::from(rect.y) - self.top_inset,
                            rect.w,
                            rect.h
                        );
                    }
                    self.save_reference_frame(
                        window,
                        &parent.join(format!("app-{sample:03}.png")),
                    )?;
                }
                std::fs::write(parent.join("app-motion.tsv"), geometry)
                    .map_err(|e| e.to_string())?;
                std::fs::write(parent.join("motion-clock.tsv"), timing)
                    .map_err(|e| e.to_string())?;
                return Ok(());
            }
        }
        self.save_reference_frame(window, path)
    }

    fn reference_lyrics(&self) -> Option<&std::sync::Arc<lw_core::discovery::Lyrics>> {
        let song = self.player.status().current?.song_id;
        self.player.catalog().discovery.lyrics.get(&song)
    }

    fn reference_ready(
        &self,
        step: &lw_bin::json::Json,
        folders: u64,
        queue_len: usize,
        lyric_before: Option<&std::sync::Arc<lw_core::discovery::Lyrics>>,
    ) -> bool {
        let status = self.player.status();
        let catalog = self.player.catalog();
        match step.str("fence") {
            "queue-remove" => catalog
                .queue
                .as_ref()
                .is_some_and(|queue| queue.entries.len().checked_add(1) == Some(queue_len)),
            "waiting-for-song" => {
                status.phase == lw_core::playback::Phase::Loading
                    && status.wants_playback
                    && status.title.as_ref() == step.str("song")
            }
            "playback" => {
                use lw_core::playback::Phase;
                status.current.is_some()
                    && status.title.as_ref() == step.str("song")
                    && status.duration > 0.0
                    && (status.phase == Phase::Playing
                        || !step.flag("playing") && status.phase == Phase::Paused)
                    && (!step.flag("waveform") || status.waveform.is_some())
            }
            "sources" => {
                let snapshot = self.files.snapshot();
                snapshot.account.is_some() && !snapshot.busy
            }
            "folder" => {
                let snapshot = self.files.snapshot();
                snapshot.revision != folders && !snapshot.busy && snapshot.directory.is_some()
            }
            "search" => {
                let query = step.str("query");
                if self
                    .shell_state
                    .request(catalog)
                    .is_some_and(|request| request.commands.is_some())
                {
                    catalog
                        .commands
                        .as_ref()
                        .is_some_and(|results| results.query.as_str() == query)
                } else {
                    catalog.view.as_ref().is_some_and(|view| {
                        view.find.is_some() && view.request.query.as_str() == query
                    })
                }
            }
            "artwork" => self.graphics_slot.as_ref().is_some_and(|graphics| {
                let mut pending = lw_ui::artwork::Request::default();
                graphics.images().requests(Some(&self.ui), &mut pending);
                pending.wants().is_empty()
            }),
            fence @ ("lyrics" | "lyrics-refresh") => {
                self.reference_lyrics().is_some_and(|lyrics| {
                    use lw_core::discovery::Lyrics;
                    if fence == "lyrics-refresh" {
                        !matches!(&**lyrics, Lyrics::Loading)
                            && lyric_before.is_none_or(|old| !std::sync::Arc::ptr_eq(old, lyrics))
                    } else {
                        matches!(&**lyrics, Lyrics::Plain(_) | Lyrics::Synced(_))
                    }
                })
            }
            _ => false,
        }
    }

    fn reference_input_frame(&mut self, window: &mut Window, time: f64) -> Result<(), String> {
        self.player
            .poll_with_catalog(&mut |previous, next| self.shell_state.refresh(previous, next))
            .map_err(|error| error.to_string())?;
        self.files.poll();
        self.artwork.poll();
        gpu::sync_artwork(
            self.graphics_slot
                .as_mut()
                .ok_or("App graphics have already closed")?,
            self.files.artwork_namespace(),
            self.artwork.ready_images(),
        )?;
        self.input(window)?;
        let mut frame = perf::Frame::new(self.frames, false);
        let (intent, duration) = self.draw(window, time, &mut frame, false)?;
        self.events.clear();
        if let Some(intent) = intent {
            if self.intent(intent, window, time, duration)? == Some(Schedule::Exit) {
                return Err("Reference input closed the app".into());
            }
            let mut frame = perf::Frame::new(self.frames, false);
            self.draw(window, time, &mut frame, false)?;
        }
        Ok(())
    }

    fn save_reference_frame(&mut self, window: &mut Window, path: &Path) -> Result<(), String> {
        let (w, h) = self.extent.logical;
        let inset = self.top_inset.ceil() as i64;
        let scale = self.reference_canvas.map_or(1, |(_, _, scale)| scale);
        let drawable = (w * scale, h * scale);
        if self.extent.drawable != drawable
            || self.ui.density() != scale as f32
            || self
                .reference_canvas
                .is_some_and(|(width, height, _)| (w, h - inset) != (width, height))
        {
            return Err(format!(
                "Reference capture expected {:?} at {scale}×, got {w}x{} with {:?} drawable and {}× UI density",
                self.reference_canvas,
                h - inset,
                self.extent.drawable,
                self.ui.density()
            ));
        }
        let graphics = self
            .graphics_slot
            .as_mut()
            .ok_or("App graphics have already closed")?;
        let (width, height, pixels) = graphics
            .screenshot(window, &self.ui)
            .map_err(|error| graphics_error(&self.ui, error))?;
        if (i64::from(width), i64::from(height)) != drawable {
            return Err(format!(
                "Reference drawable {width}x{height} does not match the {w}x{h} point canvas"
            ));
        }
        let png = reference::capture_png((width, height, &pixels), (inset * scale) as u32)?;
        std::fs::write(path, png)
            .map_err(|error| format!("Could not write {}: {error}", path.display()))?;
        println!(
            "LOCALWAVE_REFERENCE_CAPTURED={width}x{height} ui_density={scale} drawable_scale={scale}"
        );
        Ok(())
    }
}

fn write_wait(
    waits: &mut std::fs::File,
    kind: &str,
    at: f64,
    start: f64,
    window: &Window,
    ready: bool,
) -> Result<(), String> {
    writeln!(
        waits,
        "{kind}\t{at}\t{:.1}\t{}",
        (window.time() - start) * 1000.0,
        if ready { "ready" } else { "timeout" }
    )
    .map_err(|error| error.to_string())
}
