//! Single-flight background search worker with generation-based stale-result cancellation.
//!
//! The UI thread owns only the latest generation. Requests carry an `Arc<SearchSnapshot>` so
//! cloning state for a keystroke is cheap; matching, ranking, and highlight computation run on
//! a dedicated worker thread and stale generations are discarded before touching app state.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};

use rune::{AppHandle, Tx};

use crate::app::AppState;
use crate::model::Scope;
use crate::search::{SearchSnapshot, search_snapshot_with_cancel};

pub struct SearchRequest {
    pub generation: u64,
    pub snapshot: Arc<SearchSnapshot>,
    pub query: String,
    pub scope: Scope,
}

#[derive(Clone)]
pub struct SearchService {
    tx: Sender<SearchRequest>,
    latest: Arc<AtomicU64>,
}

impl SearchService {
    /// Spawn the worker. Completion is delivered with `AppState::finish_search`.
    pub fn spawn(handle: AppHandle<AppState>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<SearchRequest>();
        let latest = Arc::new(AtomicU64::new(0));
        let worker_latest = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("runecall-search".to_owned())
            .spawn(move || worker_loop(rx, worker_latest, handle))
            .map_err(|err| format!("could not start search worker: {err}"))?;
        Ok(Self { tx, latest })
    }

    /// Queue a search. Superseded generations are dropped before delivery.
    pub fn request(&self, request: SearchRequest) {
        self.latest.fetch_max(request.generation, Ordering::AcqRel);
        let _ = self.tx.send(request);
    }

    /// Test-only service whose requests go nowhere and which never delivers: attaches the async
    /// search path so tests can prove picker switches still apply results synchronously.
    #[cfg(test)]
    pub(crate) fn detached() -> Self {
        let (tx, rx) = mpsc::channel::<SearchRequest>();
        drop(rx);
        Self {
            tx,
            latest: Arc::new(AtomicU64::new(0)),
        }
    }
}

fn worker_loop(rx: Receiver<SearchRequest>, latest: Arc<AtomicU64>, handle: AppHandle<AppState>) {
    // Drain the queue and always jump to the highest-generation pending request after each run.
    while let Ok(mut request) = rx.recv() {
        loop {
            while let Ok(next) = rx.try_recv() {
                if next.generation >= request.generation {
                    request = next;
                }
            }
            let generation = request.generation;
            if generation < latest.load(Ordering::Acquire) {
                match rx.recv() {
                    Ok(next) => {
                        if next.generation >= request.generation {
                            request = next;
                        }
                        continue;
                    }
                    Err(_) => return,
                }
            }
            let output = search_snapshot_with_cancel(
                &request.snapshot,
                &request.query,
                request.scope,
                Some((&latest, generation)),
            );
            if generation < latest.load(Ordering::Acquire) {
                // A newer request arrived while computing; skip delivery and compute it instead.
                match rx.recv() {
                    Ok(next) => {
                        if next.generation >= request.generation {
                            request = next;
                        }
                        continue;
                    }
                    Err(_) => return,
                }
            }
            let snapshot = Arc::clone(&request.snapshot);
            handle.update(move |s: &mut AppState, tx: &mut Tx| {
                s.finish_search(generation, output, snapshot, tx);
            });
            break;
        }
    }
}
