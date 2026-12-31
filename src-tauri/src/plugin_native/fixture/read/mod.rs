//! Test-only read owner. The default source supplies fixed bytes without disk access.
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod disk;
mod tests;

use super::{
    memory::{read_memory, Pause, CONTENT},
    Start,
};
use crate::plugin_native::{
    requests::{Requests, Work},
    wire::{
        reply,
        request::{decode, Request, Route, Service},
        Code,
    },
};
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::{sync::oneshot, task::JoinHandle};

type Bytes = Result<Vec<u8>, Code>;
type Response = Result<Vec<u8>, Vec<u8>>;

#[derive(Clone, Default)]
enum Source {
    #[default]
    Memory,
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    Disk(std::sync::Arc<disk::Project>),
}

impl Source {
    fn read(self, work: Work, path: String, pause: Option<Pause>) -> Bytes {
        match self {
            Self::Memory => read_memory(work, path == "fixture.bin", pause),
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            Self::Disk(project) => project.read(&work, &path, pause),
        }
    }
}

struct Job {
    source: Source,
    work: Work,
    pause: Option<Pause>,
    worker: Option<JoinHandle<Bytes>>,
    response: Option<oneshot::Sender<Response>>,
}

impl Job {
    fn settle(&mut self, result: Bytes) {
        if let Some(sender) = self.response.take() {
            let _ = sender.send(result.map_err(|code| reply::failure(code).unwrap()));
        }
    }

    // Returning true means both the request and its underlying work have ended.
    async fn advance(&mut self, requests: &mut Requests, now: Instant) -> bool {
        if let Err(code) = self.work.check() {
            self.settle(Err(code));
            if self.worker.is_none() {
                return true;
            }
        }
        if let Some(worker) = &mut self.worker {
            if !worker.is_finished() {
                return false;
            }
            let result = worker.await.unwrap_or(Err(Code::Unavailable));
            // A completed worker may have lost authority before delivery.
            let delivery = requests.finish(&self.work, now).and(result);
            self.settle(delivery);
            return true;
        }
        match requests.start(&self.work, now) {
            Ok(None) => false,
            Ok(Some(Service::Read { path })) => {
                let path = path.clone();
                let source = self.source.clone();
                let work = self.work.clone();
                let pause = self.pause.take();
                self.worker = Some(tokio::task::spawn_blocking(move || {
                    source.read(work, path, pause)
                }));
                false
            }
            Ok(Some(_)) => unreachable!("fixture admits only reads"),
            Err(code) => {
                self.settle(Err(code));
                true
            }
        }
    }
}

#[derive(Default)]
struct Driver {
    source: Source,
    requests: Requests,
    jobs: Vec<Job>,
}

impl Driver {
    async fn submit(
        &mut self,
        run: &mut Start,
        raw: &str,
        pause: Option<Pause>,
    ) -> oneshot::Receiver<Response> {
        self.tick(run.now).await;
        let (sender, receiver) = oneshot::channel();
        match self.admit(run, raw) {
            Ok(work) => self.jobs.push(Job {
                source: self.source.clone(),
                work,
                pause,
                worker: None,
                response: Some(sender),
            }),
            Err(code) => {
                let _ = sender.send(Err(reply::failure(code).unwrap()));
            }
        }
        receiver
    }

    fn admit(&mut self, run: &mut Start, raw: &str) -> Result<Work, Code> {
        let request = decode(Route::Request, raw, false)?;
        if !matches!(
            request,
            Request::Service {
                operation: Service::Read { .. },
                ..
            }
        ) {
            return Err(Code::InvalidInput);
        }
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        if let Source::Disk(project) = &self.source {
            project.check_opening(run.opening.as_ref())?;
        }
        self.requests.admit(
            &mut run.activation,
            &run.document,
            run.opening.as_ref(),
            request,
            run.now,
        )
    }

    fn control(&mut self, run: &mut Start, raw: &str) -> Bytes {
        let request = decode(Route::Control, raw, false)?;
        self.requests
            .control(&mut run.activation, &run.document, request, run.now)?;
        reply::ack()
    }

    async fn tick(&mut self, now: Instant) {
        self.requests.poll(now);
        for index in (0..self.jobs.len()).rev() {
            if self.jobs[index].advance(&mut self.requests, now).await {
                self.jobs.swap_remove(index);
            }
        }
    }
}
