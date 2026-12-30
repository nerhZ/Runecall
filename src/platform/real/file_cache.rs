use super::*;

pub(super) const FILE_INDEX_SAVE_DEBOUNCE: Duration = Duration::from_secs(15);

pub(super) struct CachedFileIndex {
    pub(super) generation: u64,
    pub(super) roots: Vec<PathBuf>,
    pub(super) options: crate::file_index::FileScanOptions,
    pub(super) cache_path: PathBuf,
    pub(super) files: Arc<Vec<FileEntry>>,
    /// Built lazily on the first watcher mutation so cache startup does not allocate a
    /// normalized path tree for millions of indexed files.
    pub(super) keys: Option<BTreeSet<Box<str>>>,
    pub(super) dirty: bool,
    pub(super) last_change: Instant,
    pub(super) revision: u64,
}

#[derive(Default)]
pub(super) struct FileIndexCache {
    pub(super) slot: Mutex<Option<CachedFileIndex>>,
    /// Bumped when the cache is cleared (for example when file search is disabled) so in-flight
    /// worker state cannot be written back over the cleared slot.
    pub(super) epoch: AtomicU64,
    /// Generation floor after a clear: watch requests from older generations are stale.
    pub(super) cleared_generation: AtomicU64,
    /// Monotonic state revision for rejecting stale debounced flushes.
    pub(super) revision: AtomicU64,
}

pub(super) fn next_cache_revision(cache: &FileIndexCache) -> u64 {
    cache.revision.fetch_add(1, Ordering::AcqRel) + 1
}

pub(super) type FileIndexCacheSlot = Arc<FileIndexCache>;
/// Generation-tagged snapshot of elevated-only file entries shared with worker threads.
pub(super) type PrivilegedFilesSlot = Arc<Mutex<(u64, Arc<Vec<FileEntry>>)>>;

pub(super) fn privileged_files_for_generation(
    slot: &PrivilegedFilesSlot,
    generation: u64,
) -> Arc<Vec<FileEntry>> {
    let guard = slot.lock().unwrap_or_else(|err| err.into_inner());
    if guard.0 == generation {
        Arc::clone(&guard.1)
    } else {
        Arc::new(Vec::new())
    }
}

pub(super) enum FileWatchMessage {
    Apply(FileWatchRequest),
    Flush(Option<mpsc::SyncSender<()>>),
    Nudge,
}

pub(super) fn file_index_flush_delay(cache: &FileIndexCacheSlot) -> Option<Duration> {
    let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    let state = slot.as_ref()?;
    if !state.dirty {
        return None;
    }
    Some(FILE_INDEX_SAVE_DEBOUNCE.saturating_sub(state.last_change.elapsed()))
}

#[cfg(test)]
pub(super) fn restore_flushed_state(
    cache: &FileIndexCacheSlot,
    epoch: u64,
    state: CachedFileIndex,
) {
    let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    if cache.epoch.load(Ordering::Acquire) == epoch && slot.is_none() {
        *slot = Some(state);
    }
}

pub(super) fn flush_file_index_cache(cache: &FileIndexCacheSlot, index_lock: &Mutex<()>) {
    let snapshot = {
        let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        let Some(state) = slot.as_ref() else {
            return;
        };
        if !state.dirty {
            return;
        }
        (
            cache.epoch.load(Ordering::Acquire),
            state.revision,
            state.cache_path.clone(),
            state.roots.clone(),
            state.options.clone(),
            Arc::clone(&state.files),
        )
    };
    let (epoch, revision, cache_path, roots, options, files) = snapshot;
    // JSON serialization, DPAPI encryption, and the temporary-file write/fsync are potentially
    // expensive on a multi-million-file index; perform them without holding either cache lock.
    let prepared = match crate::file_index::encode_cache(&roots, &options, &files)
        .and_then(|bytes| crate::config::prepare_atomic_bytes(&cache_path, &bytes))
    {
        Ok(tmp) => tmp,
        Err(err) => {
            let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
            if cache.epoch.load(Ordering::Acquire) == epoch
                && let Some(state) = slot.as_mut()
                && state.revision == revision
                && state.cache_path == cache_path
            {
                // Retry after another debounce window instead of spinning on every loop.
                state.last_change = Instant::now();
            }
            eprintln!("runecall: file index cache: {err}");
            return;
        }
    };
    let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
    let still_current = {
        let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        cache.epoch.load(Ordering::Acquire) == epoch
            && slot
                .as_ref()
                .is_some_and(|state| state.revision == revision && state.cache_path == cache_path)
    };
    if !still_current {
        let _ = std::fs::remove_file(&prepared);
        return;
    }
    // Drop the state lock across the short atomic rename so readers are not blocked by disk I/O.
    // Recheck the destination immediately before commit: this flush path does not call
    // save_cache, and a damaged existing cache must never be replaced.
    let result = match crate::file_index::ensure_cache_replaceable(&cache_path) {
        Ok(()) => crate::config::commit_atomic_bytes(&prepared, &cache_path),
        Err(err) => {
            let _ = std::fs::remove_file(&prepared);
            Err(err)
        }
    };
    let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    if cache.epoch.load(Ordering::Acquire) != epoch {
        return;
    }
    let Some(state) = slot.as_mut() else {
        return;
    };
    if state.revision != revision || state.cache_path != cache_path {
        return;
    }
    match result {
        Ok(()) => {
            state.dirty = false;
            // Release the normalized path B-tree once flushed so idle RAM drops back down;
            // a later watcher burst rebuilds it lazily.
            state.keys = None;
        }
        Err(err) => {
            // Retry after another debounce window instead of spinning on every loop.
            state.last_change = Instant::now();
            eprintln!("runecall: file index cache: {err}");
        }
    }
}

pub(super) fn spawn_file_watch_worker(
    handle: AppHandle<AppState>,
    index_lock: Arc<Mutex<()>>,
    cache: FileIndexCacheSlot,
    privileged_files: PrivilegedFilesSlot,
) -> mpsc::Sender<FileWatchMessage> {
    let (tx, rx) = mpsc::channel::<FileWatchMessage>();
    let spawned = std::thread::Builder::new()
        .name("runecall-files-watch".to_owned())
        .spawn(move || {
            loop {
                let message = match file_index_flush_delay(&cache) {
                    Some(delay) if delay.is_zero() => {
                        flush_file_index_cache(&cache, &index_lock);
                        continue;
                    }
                    Some(delay) => match rx.recv_timeout(delay) {
                        Ok(message) => message,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            flush_file_index_cache(&cache, &index_lock);
                            continue;
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            flush_file_index_cache(&cache, &index_lock);
                            break;
                        }
                    },
                    None => match rx.recv() {
                        Ok(message) => message,
                        Err(_) => {
                            flush_file_index_cache(&cache, &index_lock);
                            break;
                        }
                    },
                };
                match message {
                    FileWatchMessage::Nudge => {}
                    FileWatchMessage::Flush(ack) => {
                        flush_file_index_cache(&cache, &index_lock);
                        if let Some(ack) = ack {
                            let _ = ack.send(());
                        }
                    }
                    FileWatchMessage::Apply(mut request) => {
                        // Coalesce queued mutation batches for the same index generation/roots.
                        let mut flush_requested = false;
                        let mut flush_acks = Vec::new();
                        while let Ok(next) = rx.try_recv() {
                            match next {
                                FileWatchMessage::Flush(ack) => {
                                    flush_requested = true;
                                    if let Some(ack) = ack {
                                        flush_acks.push(ack);
                                    }
                                }
                                FileWatchMessage::Nudge => {}
                                FileWatchMessage::Apply(next) => {
                                    if next.generation == request.generation
                                        && next.cache_path == request.cache_path
                                        && next.roots == request.roots
                                    {
                                        for path in next.changed {
                                            if !request.changed.contains(&path) {
                                                request.changed.push(path);
                                            }
                                        }
                                    } else {
                                        request = next;
                                    }
                                }
                            }
                        }
                        apply_file_watch_request(
                            &handle,
                            &index_lock,
                            &cache,
                            &privileged_files,
                            request,
                        );
                        if flush_requested {
                            flush_file_index_cache(&cache, &index_lock);
                            for ack in flush_acks {
                                let _ = ack.send(());
                            }
                        }
                    }
                }
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start file watch worker: {err}");
    }
    tx
}

pub(super) enum FileWatchOutcome {
    Updated(Arc<Vec<FileEntry>>),
    Unchanged,
    MissingCache,
    Stale,
}

pub(super) fn apply_file_watch_to_cache_locked(
    cache: &FileIndexCacheSlot,
    generation: u64,
    roots: &[PathBuf],
    options: &crate::file_index::FileScanOptions,
    changed: &[PathBuf],
    cache_path: &Path,
) -> FileWatchOutcome {
    let (epoch, existing) = {
        let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
        if generation < cache.cleared_generation.load(Ordering::Acquire)
            || slot
                .as_ref()
                .is_some_and(|state| generation < state.generation)
        {
            return FileWatchOutcome::Stale;
        }
        let epoch = cache.epoch.load(Ordering::Acquire);
        let existing = if slot.as_ref().is_some_and(|state| {
            state.generation == generation
                && state.roots == roots
                && state.options == *options
                && state.cache_path == cache_path
        }) {
            slot.take()
        } else {
            None
        };
        (epoch, existing)
    };
    let mut state = match existing {
        Some(existing) => existing,
        None => {
            let Some(files) = crate::file_index::load_cache(cache_path, roots, options) else {
                return FileWatchOutcome::MissingCache;
            };
            CachedFileIndex {
                generation,
                roots: roots.to_vec(),
                options: options.clone(),
                cache_path: cache_path.to_path_buf(),
                files: Arc::new(files),
                keys: None,
                dirty: false,
                last_change: Instant::now(),
                revision: next_cache_revision(cache),
            }
        }
    };
    let CachedFileIndex { files, keys, .. } = &mut state;
    let keys = keys.get_or_insert_with(|| crate::file_index::file_index_keys(files));
    let modified =
        crate::file_index::apply_path_changes_to_arc(files, keys, roots, options, changed);
    if modified {
        state.dirty = true;
        state.last_change = Instant::now();
        state.revision = next_cache_revision(cache);
    }
    let files = modified.then(|| Arc::clone(&state.files));
    let mut slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    if cache.epoch.load(Ordering::Acquire) != epoch {
        return FileWatchOutcome::Stale;
    }
    *slot = Some(state);
    match files {
        Some(files) => FileWatchOutcome::Updated(files),
        None => FileWatchOutcome::Unchanged,
    }
}

#[cfg(test)]
pub(super) fn apply_file_watch_to_cache(
    cache: &FileIndexCacheSlot,
    index_lock: &Mutex<()>,
    generation: u64,
    roots: &[PathBuf],
    changed: &[PathBuf],
    cache_path: &Path,
) -> FileWatchOutcome {
    let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
    let options = crate::file_index::FileScanOptions::default();
    apply_file_watch_to_cache_locked(cache, generation, roots, &options, changed, cache_path)
}

pub(super) fn apply_file_watch_request(
    handle: &AppHandle<AppState>,
    index_lock: &Mutex<()>,
    cache: &FileIndexCacheSlot,
    privileged_files: &PrivilegedFilesSlot,
    request: FileWatchRequest,
) {
    let FileWatchRequest {
        generation,
        roots,
        options,
        changed,
        cache_path,
    } = request;
    let _index_guard = index_lock.lock().unwrap_or_else(|err| err.into_inner());
    match apply_file_watch_to_cache_locked(
        cache,
        generation,
        &roots,
        &options,
        &changed,
        &cache_path,
    ) {
        FileWatchOutcome::Updated(files) => {
            let privileged = privileged_files_for_generation(privileged_files, generation);
            let merged = if privileged.is_empty() {
                files
            } else {
                Arc::new(crate::file_index::merge_file_lists(
                    (*files).clone(),
                    &privileged,
                ))
            };
            handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                s.finish_file_watch_computed_for(generation, merged);
            });
        }
        FileWatchOutcome::MissingCache => {
            // The initial cache write may not have landed yet (or the cache is unreadable);
            // ask the UI thread for a fresh scan instead of dropping the update.
            handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                if generation == s.files.index.generation {
                    s.on_file_watch_rescan();
                }
            });
        }
        FileWatchOutcome::Unchanged | FileWatchOutcome::Stale => {}
    }
}

#[derive(Default)]
pub(super) struct FileScanSchedule {
    pub(super) in_flight: bool,
    pub(super) pending: Option<(FileScanRequest, Arc<AtomicBool>)>,
    pub(super) cancel: Option<Arc<AtomicBool>>,
}

pub(super) struct FileScanGuard {
    pub(super) schedule: Arc<Mutex<FileScanSchedule>>,
    pub(super) armed: bool,
}

impl Drop for FileScanGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let mut guard = self.schedule.lock().unwrap_or_else(|err| err.into_inner());
        guard.in_flight = false;
        guard.cancel = None;
    }
}
