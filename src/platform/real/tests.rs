use super::*;
use std::io::Cursor;

#[test]
fn read_capped_keeps_prefix_and_flags_truncation() {
    assert_eq!(
        read_capped(Cursor::new(b"hello".to_vec())),
        ("hello".to_owned(), false)
    );
    let (text, truncated) = read_capped(Cursor::new(vec![b'a'; SCRIPT_OUTPUT_CAP + 10]));
    assert_eq!(text.len(), SCRIPT_OUTPUT_CAP);
    assert!(truncated);
}

#[test]
fn disarmed_file_scan_guard_leaves_new_scan_state_untouched() {
    let schedule = Arc::new(Mutex::new(FileScanSchedule {
        in_flight: true,
        pending: None,
        cancel: None,
    }));
    let mut guard = FileScanGuard {
        schedule: Arc::clone(&schedule),
        armed: true,
    };
    guard.armed = false;
    drop(guard);
    assert!(
        schedule
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .in_flight,
        "disarmed guard must not clear a successor scan"
    );
    drop(FileScanGuard {
        schedule: Arc::clone(&schedule),
        armed: true,
    });
    assert!(
        !schedule
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .in_flight
    );
}

#[test]
fn noop_watch_events_do_not_clone_shared_file_index() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join(".git")).unwrap();
    let keep = root.join("keep.txt");
    std::fs::write(&keep, "x").unwrap();
    let ignored = root.join(".git").join("index");
    std::fs::write(&ignored, "y").unwrap();
    let roots = vec![root.clone()];
    let files = vec![FileEntry::from_path(keep.clone())];
    let shared = Arc::new(files.clone());
    let cache: FileIndexCacheSlot = Arc::new(FileIndexCache::default());
    let lock = Mutex::new(());
    let cache_path = dir.path().join("file-index.json");
    *cache.slot.lock().unwrap_or_else(|err| err.into_inner()) = Some(CachedFileIndex {
        generation: 1,
        roots: roots.clone(),
        options: crate::file_index::FileScanOptions::default(),
        cache_path: cache_path.clone(),
        files: Arc::clone(&shared),
        keys: Some(crate::file_index::file_index_keys(&files)),
        dirty: false,
        last_change: Instant::now(),
        revision: 1,
    });
    let outcome = apply_file_watch_to_cache(
        &cache,
        &lock,
        1,
        &roots,
        std::slice::from_ref(&ignored),
        &cache_path,
    );
    assert!(matches!(outcome, FileWatchOutcome::Unchanged));
    let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    let state = slot.as_ref().expect("state restored");
    assert!(
        Arc::ptr_eq(&state.files, &shared),
        "ignored watcher event must not deep-clone the shared index"
    );
    drop(slot);

    let empty_dir = root.join("empty");
    std::fs::create_dir(&empty_dir).unwrap();
    let outcome = apply_file_watch_to_cache(
        &cache,
        &lock,
        1,
        &roots,
        std::slice::from_ref(&empty_dir),
        &cache_path,
    );
    assert!(matches!(outcome, FileWatchOutcome::Unchanged));
    let slot = cache.slot.lock().unwrap_or_else(|err| err.into_inner());
    let state = slot.as_ref().expect("state restored");
    assert!(
        Arc::ptr_eq(&state.files, &shared),
        "empty new directory must not deep-clone the shared index"
    );
}

#[test]
fn file_watch_cache_reuses_memory_and_debounces_disk_writes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let keep = root.join("keep.txt");
    std::fs::write(&keep, "x").unwrap();
    let roots = vec![root.clone()];
    let files = vec![FileEntry::from_path(keep.clone())];
    let cache_path = dir.path().join("file-index.json");
    let options = crate::file_index::FileScanOptions::default();
    crate::file_index::save_cache(&cache_path, &roots, &options, &files).unwrap();
    let cache: FileIndexCacheSlot = Arc::new(FileIndexCache::default());
    let lock = Mutex::new(());

    let created = root.join("new.txt");
    std::fs::write(&created, "y").unwrap();
    let outcome = apply_file_watch_to_cache(
        &cache,
        &lock,
        1,
        &roots,
        std::slice::from_ref(&created),
        &cache_path,
    );
    assert!(matches!(outcome, FileWatchOutcome::Updated(ref files) if files.len() == 2));
    assert!(
        cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .as_ref()
            .unwrap()
            .dirty
    );

    // A valid dirty cache still flushes normally.
    flush_file_index_cache(&cache, &lock);
    assert!(
        !cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .as_ref()
            .unwrap()
            .dirty
    );
    let saved = crate::file_index::load_cache(&cache_path, &roots, &options).unwrap();
    assert_eq!(saved.len(), 2);

    // Corrupt the disk cache: a same-generation update must reuse memory, not reload disk,
    // and the flush must preserve the damaged destination instead of replacing it.
    std::fs::write(&cache_path, b"corrupt").unwrap();
    let damaged = std::fs::read(&cache_path).unwrap();
    std::fs::remove_file(&keep).unwrap();
    let outcome = apply_file_watch_to_cache(
        &cache,
        &lock,
        1,
        &roots,
        std::slice::from_ref(&keep),
        &cache_path,
    );
    assert!(matches!(outcome, FileWatchOutcome::Updated(ref files) if files.len() == 1));
    assert!(file_index_flush_delay(&cache).is_some());
    flush_file_index_cache(&cache, &lock);
    assert!(
        cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .as_ref()
            .unwrap()
            .dirty
    );
    assert_eq!(std::fs::read(&cache_path).unwrap(), damaged);
    assert!(crate::file_index::load_cache(&cache_path, &roots, &options).is_none());

    let stale = apply_file_watch_to_cache(
        &cache,
        &lock,
        0,
        &roots,
        std::slice::from_ref(&created),
        &cache_path,
    );
    assert!(matches!(stale, FileWatchOutcome::Stale));

    // Clearing the cache raises the cleared-generation floor; older watch requests are stale.
    cache
        .slot
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take();
    cache.epoch.fetch_add(1, Ordering::AcqRel);
    cache.cleared_generation.store(5, Ordering::Release);
    let stale_after_clear = apply_file_watch_to_cache(
        &cache,
        &lock,
        4,
        &roots,
        std::slice::from_ref(&created),
        &cache_path,
    );
    assert!(matches!(stale_after_clear, FileWatchOutcome::Stale));

    // Post-save restore only resurrects state when the epoch is unchanged.
    let make_state = || CachedFileIndex {
        generation: 5,
        roots: roots.clone(),
        options: options.clone(),
        cache_path: cache_path.clone(),
        files: Arc::new(files.clone()),
        keys: Some(crate::file_index::file_index_keys(&files)),
        dirty: false,
        last_change: Instant::now(),
        revision: 1,
    };
    let epoch = cache.epoch.load(Ordering::Acquire);
    restore_flushed_state(&cache, epoch, make_state());
    assert!(
        cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .is_some()
    );
    cache
        .slot
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take();
    cache.epoch.fetch_add(1, Ordering::AcqRel);
    restore_flushed_state(&cache, epoch, make_state());
    assert!(
        cache
            .slot
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .is_none()
    );
}
