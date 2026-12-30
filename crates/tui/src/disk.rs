use super::{App, Doc, Focus, Overlay, recovery};
use std::{io, path::{Path, PathBuf}, sync::mpsc::{self, Receiver, Sender}, thread, time::{Duration, Instant}};
use zein_core::{Buffer, Text, storage::{self, Revision, SaveOutcome}};

enum Request {
    Save { id: u64, version: u64, path: PathBuf, text: Text, expected: Option<Revision> },
    Check { id: u64, path: PathBuf, expected: Option<Revision>, clean: bool },
    Backup { id: u64, version: u64, source: Option<PathBuf>, path: Option<PathBuf>, text: Text },
    Restore(PathBuf),
    Remove { id: u64, source: Option<PathBuf> },
    Finish(Vec<PathBuf>),
}

/// How often the editor looks at the active file on disk.
pub(super) const POLL: Duration = Duration::from_secs(2);

enum Check {
    Unchanged,
    Changed,
    Reload(Box<Buffer>),
}

enum Reply {
    Saved { id: u64, version: u64, result: io::Result<SaveOutcome> },
    Checked { id: u64, expected: Option<Revision>, result: io::Result<Check> },
    Found(Vec<recovery::Entry>),
    BackedUp { id: u64, version: u64, result: io::Result<()> },
    Restored { source: PathBuf, result: io::Result<Box<Buffer>> },
}

pub(super) struct Worker {
    send: Sender<Request>,
    receive: Receiver<Reply>,
    thread: thread::JoinHandle<()>,
}

impl Worker {
    pub(super) fn start(root: &Path) -> Self {
        let (send, requests) = mpsc::channel();
        let (replies, receive) = mpsc::channel();
        let mut recovery = recovery::Store::new(root);
        let thread = thread::spawn(move || {
            let _ = replies.send(Reply::Found(recovery.scan()));
            for req in requests {
                let reply = match req {
                    Request::Save { id, version, path, text, expected } => {
                        Reply::Saved { id, version, result: storage::save_text(&path, &text, expected) }
                    }
                    Request::Check { id, path, expected, clean } => {
                        Reply::Checked { id, expected, result: check(&path, expected, clean) }
                    }
                    Request::Backup { id, version, source, path, text } => {
                        Reply::BackedUp { id, version, result: recovery.save(id, source.as_deref(), path.as_deref(), &text) }
                    }
                    Request::Restore(source) => {
                        let result = recovery::load(&source).map(Box::new);
                        Reply::Restored { source, result }
                    }
                    Request::Remove { id, source } => {
                        recovery.remove(id, source);
                        continue;
                    }
                    Request::Finish(sources) => {
                        recovery.finish(sources);
                        break;
                    }
                };
                if replies.send(reply).is_err() {
                    break;
                }
            }
        });
        Self { send, receive, thread }
    }

    fn request(&self, req: Request) {
        let _ = self.send.send(req);
    }

    pub(super) fn finish(self, sources: Vec<PathBuf>) {
        self.request(Request::Finish(sources));
        let _ = self.thread.join();
    }
}

fn check(path: &Path, expected: Option<Revision>, clean: bool) -> io::Result<Check> {
    let revision = Revision::read(path)?;
    if revision == expected {
        return Ok(Check::Unchanged);
    }
    if clean && revision.is_some() {
        let buffer = Buffer::open(path)?;
        if buffer.revision().is_some() {
            return Ok(Check::Reload(Box::new(buffer)));
        }
    }
    Ok(Check::Changed)
}

impl App {
    pub(super) fn request_save(&mut self) {
        let Some(disk) = &self.disk else { return };
        let d = &mut self.docs[self.active];
        let Some(path) = d.buf.path.clone() else {
            self.msg = "Save failed: buffer has no file name".into();
            return;
        };
        if d.saving {
            self.msg = "Save in progress.".into();
            return;
        }
        let expected = self.save_confirm.take().filter(|(id, _)| *id == d.id)
            .map_or(d.buf.revision(), |(_, revision)| revision);
        d.buf.tidy(self.cfg.trim_trailing_whitespace, self.cfg.final_newline);
        d.saving = true;
        self.msg = "Saving...".into();
        self.disk_pending += 1;
        disk.request(Request::Save { id: d.id, version: d.buf.version(), path, text: d.buf.save_snapshot(), expected });
    }

    pub(super) fn check_on_focus(&mut self) {
        // Git may have changed in another pane: read the status again and refresh the marks.
        self.git_stale = true;
        for i in 0..self.docs.len() {
            self.docs[i].git_stale = true;
            self.check_doc(i);
        }
    }

    fn check_doc(&mut self, i: usize) {
        let Some(disk) = &self.disk else { return };
        let d = &mut self.docs[i];
        if !d.checking && !d.saving && let Some(path) = &d.buf.path {
            d.checking = true;
            self.disk_pending += 1;
            disk.request(Request::Check { id: d.id, path: path.clone(), expected: d.buf.revision(), clean: !d.buf.is_dirty() });
        }
    }

    /// Time until the next look at the file on disk. Another editor in another pane can change it.
    pub(super) fn poll_delay(&self) -> Option<Duration> {
        self.disk.is_some().then(|| self.next_poll.saturating_duration_since(Instant::now()))
    }

    /// Time until the active file is saved by itself. `None` if the setting is off or nothing waits.
    pub(super) fn autosave_delay(&self) -> Option<Duration> {
        let d = &self.docs[self.active];
        (self.cfg.autosave_delay > 0 && d.buf.is_dirty() && d.buf.path.is_some() && !d.saving && !d.check_failed && self.disk.is_some())
            .then(|| Duration::from_secs(self.cfg.autosave_delay).saturating_sub(d.git_edit.elapsed()))
    }

    pub(super) fn tick_disk(&mut self) {
        if self.autosave_delay() == Some(Duration::ZERO) {
            self.request_save();
        }
        if Instant::now() >= self.next_poll {
            self.next_poll = Instant::now() + Duration::from_secs(self.cfg.reload_interval);
            // A file with unsaved edits is not polled: the warning would repeat. Saving still checks it.
            let d = &self.docs[self.active];
            if !d.buf.is_dirty() && !d.check_failed {
                self.check_doc(self.active);
            }
        }
        if self.checked_doc != Some(self.docs[self.active].id) {
            self.checked_doc = Some(self.docs[self.active].id);
            self.check_doc(self.active);
        }
        while let Some(reply) = self.disk.as_ref().and_then(|disk| disk.receive.try_recv().ok()) {
            self.disk_pending = self.disk_pending.saturating_sub(1);
            self.disk_reply(reply);
        }
        if self.overlay.is_none() && !self.recoveries.is_empty() && !self.restoring {
            self.overlay = Some(Overlay::Recovery);
        }
        if Instant::now() >= self.next_backup {
            self.next_backup = Instant::now() + Duration::from_secs(1);
            self.back_up_edits();
        }
    }

    pub(super) fn backup_delay(&self) -> Option<Duration> {
        self.docs.iter().any(|d| d.buf.is_dirty() && !d.backing_up && d.backup_version != Some(d.buf.version()))
            .then(|| self.next_backup.saturating_duration_since(Instant::now()))
    }

    fn back_up_edits(&mut self) {
        let Some(disk) = &self.disk else { return };
        for d in &mut self.docs {
            let version = d.buf.version();
            if !d.buf.is_dirty() || d.backing_up || d.backup_version == Some(version) {
                continue;
            }
            d.backing_up = true;
            self.disk_pending += 1;
            let path = d.buf.path.as_ref().map(|p| self.root.join(p));
            disk.request(Request::Backup { id: d.id, version, source: d.recovery_source.clone(), path, text: d.buf.snapshot() });
        }
    }

    pub(super) fn remove_backup(&self, id: u64, source: Option<PathBuf>) {
        if let Some(disk) = &self.disk {
            disk.request(Request::Remove { id, source });
        }
    }

    pub(super) fn choose_recovery(&mut self, accept: bool) {
        let Some(entry) = self.recoveries.pop_front() else { return };
        if accept && let Some(disk) = &self.disk {
            self.restoring = true;
            self.disk_pending += 1;
            disk.request(Request::Restore(entry.snapshot));
        } else {
            self.remove_backup(0, Some(entry.snapshot));
        }
    }

    fn restore_backup(&mut self, mut buf: Buffer, source: PathBuf) {
        if let Some(i) = self.docs.iter().position(|d| {
            d.buf.path.as_ref().map(|p| self.root.join(p)).as_ref() == buf.path.as_ref() && buf.path.is_some()
        }) {
            if !self.docs[i].buf.is_dirty() && !self.docs[i].saving {
                self.docs[i].buf.apply_recovery(buf);
                self.show_recovery(i, source);
                return;
            }
            buf.path = None;
        }
        self.docs.push(Doc::new(buf));
        self.show_recovery(self.docs.len() - 1, source);
    }

    fn show_recovery(&mut self, i: usize, source: PathBuf) {
        let d = &mut self.docs[i];
        d.recovery_source = Some(source);
        d.backup_version = Some(d.buf.version());
        self.msg = format!("Recovered {}.", d.name());
        self.select_tab(i);
        self.focus = Focus::Editor;
        self.follow_cursor();
    }

    fn disk_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Saved { id, version, result } => {
                let Some(i) = self.docs.iter().position(|d| d.id == id) else { return };
                let d = &mut self.docs[i];
                d.saving = false;
                match result {
                    Ok(SaveOutcome::Saved(revision)) => {
                        d.buf.mark_saved(revision, version);
                        d.git_stale = true;
                        if !d.buf.is_dirty() {
                            let source = d.recovery_source.take();
                            d.backup_version = None;
                            self.remove_backup(id, source);
                        }
                        self.git_stale = true;
                        self.msg = "Saved.".into();
                        self.lsp_saved(i);
                        self.fire_at(i, "save");
                    }
                    Ok(SaveOutcome::Changed(revision)) => {
                        if i == self.active {
                            self.save_confirm = Some((id, revision));
                        }
                        self.msg = "File changed on disk. Press Ctrl+S again to overwrite.".into();
                    }
                    Err(e) => self.msg = format!("Save failed: {e}"),
                }
            }
            Reply::Checked { id, expected, result } => {
                let Some(d) = self.docs.iter_mut().find(|d| d.id == id) else { return };
                d.checking = false;
                let failed = result.is_err();
                let was_failed = std::mem::replace(&mut d.check_failed, failed);
                if d.saving || d.buf.revision() != expected {
                    return;
                }
                match result {
                    Ok(Check::Unchanged) => {}
                    Ok(Check::Reload(buf)) if !d.buf.is_dirty() => {
                        d.buf.reload(*buf);
                        d.sy = d.sy.min(d.buf.line_count() - 1);
                        d.hl = None;
                        d.diags.clear();
                        d.marks.clear();
                        d.git_stale = true;
                        self.git_stale = true;
                        self.save_confirm = None;
                        self.msg = format!("Reloaded {}.", d.name());
                    }
                    Ok(_) => self.msg = format!("{} changed on disk.", d.name()),
                    Err(e) if !was_failed => self.msg = format!("Cannot check {}: {e}", d.name()),
                    Err(_) => {}
                }
            }
            Reply::Found(entries) => self.recoveries.extend(entries),
            Reply::BackedUp { id, version, result } => {
                if let Some(d) = self.docs.iter_mut().find(|d| d.id == id) {
                    d.backing_up = false;
                    if d.buf.is_dirty() && result.is_ok() {
                        d.backup_version = Some(version);
                    }
                    if let Err(e) = result {
                        self.msg = format!("Cannot save recovery copy: {e}");
                    }
                }
            }
            Reply::Restored { source, result } => {
                self.restoring = false;
                match result {
                    Ok(buf) => self.restore_backup(*buf, source),
                    Err(e) => self.msg = format!("Cannot recover text: {e}"),
                }
            }
        }
    }
}
