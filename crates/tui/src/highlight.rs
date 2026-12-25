//! Syntax highlighting on a worker thread, so typing never waits for it.
//!
//! The editor sends a snapshot of the text. The worker sends back the colours of each line.
//! A newer job for the same document replaces an older one that waits in the queue.

use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
};
use zein_syntax::{Class, Lang};
use zein_core::Text;

pub type Lines = Vec<Vec<(usize, usize, Class)>>;

pub struct Job {
    pub doc: u64,
    pub version: u64,
    pub lang: Lang,
    pub text: Text,
}

pub struct Done {
    pub doc: u64,
    pub version: u64,
    pub lines: Lines,
}

pub struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Worker {
    pub fn new() -> Self {
        let (jobs, job_rx) = channel::<Job>();
        let (done_tx, done) = channel::<Done>();
        thread::spawn(move || {
            while let Ok(first) = job_rx.recv() {
                let mut latest: HashMap<u64, Job> = HashMap::from([(first.doc, first)]);
                while let Ok(j) = job_rx.try_recv() {
                    latest.insert(j.doc, j);
                }
                for (_, j) in latest {
                    let lines = zein_syntax::highlight(j.lang, &j.text.to_string());
                    if done_tx.send(Done { doc: j.doc, version: j.version, lines }).is_err() {
                        return;
                    }
                }
            }
        });
        Self { jobs, done }
    }

    pub fn request(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    pub fn results(&self) -> impl Iterator<Item = Done> + '_ {
        self.done.try_iter()
    }
}
