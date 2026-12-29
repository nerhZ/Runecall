use super::*;

pub(super) struct ResetFlag(pub(super) Arc<AtomicBool>);

#[derive(Clone, Copy)]
pub(super) struct CaptureRequest {
    pub(super) generation: u64,
    pub(super) epoch: u64,
}

pub(super) fn ocr_screen_capture(
    selection: Result<Option<RegionCapture>, String>,
) -> Result<Option<String>, String> {
    selection.and_then(|selection| match selection {
        Some(RegionCapture::Rgba {
            width,
            height,
            rgba,
        }) => native::ocr::recognize_rgba(width, height, &rgba).map(Some),
        Some(RegionCapture::Png(bytes)) => native::ocr::recognize_image_bytes(&bytes).map(Some),
        None => Ok(None),
    })
}

impl Drop for ResetFlag {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Clears the icon worker's in-flight flag under the pending-queue lock so a concurrent
/// `refresh_icons` call can never enqueue work after the worker has decided to exit.
pub(super) struct IconWorkerReset {
    pub(super) in_flight: Arc<AtomicBool>,
    pub(super) pending: Arc<Mutex<Vec<IconRequest>>>,
    pub(super) disarmed: bool,
}

impl Drop for IconWorkerReset {
    fn drop(&mut self) {
        if self.disarmed {
            return;
        }
        let _pending = self.pending.lock().unwrap_or_else(|err| err.into_inner());
        self.in_flight.store(false, Ordering::Release);
    }
}

pub(super) const SCRIPT_OUTPUT_CAP: usize = 32 * 1024;

pub(super) fn spawn_clip_image_worker(
    handle: AppHandle<AppState>,
    latest_generation: Arc<AtomicU64>,
    latest_preview: Arc<AtomicU64>,
) -> mpsc::Sender<ClipImageRequest> {
    let (tx, rx) = mpsc::channel::<ClipImageRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-clipimage".to_owned())
        .spawn(move || {
            let is_current = |request: &ClipImageRequest| {
                request.generation >= latest_generation.load(Ordering::Acquire)
                    && (request.kind != ClipImageKind::Preview
                        || request.sequence >= latest_preview.load(Ordering::Acquire))
            };
            while let Ok(request) = rx.recv() {
                if !is_current(&request) {
                    continue;
                }
                let max_side = request.kind.max_side();
                let pixels = crate::secure_store::read_bytes_with_format(
                    &request.path,
                    crate::secure_store::LegacyFormat::Png,
                )
                .ok()
                .flatten()
                .and_then(|bytes| icons::decode_png_scaled(&bytes, max_side, max_side).ok())
                .map(|(width, height, rgba)| Pixels::from_rgba(width, height, rgba));
                if !is_current(&request) {
                    continue;
                }
                let generation = request.generation;
                let clip_id = request.clip_id;
                let kind = request.kind;
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_clip_image(generation, &clip_id, kind, pixels);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start clipboard image worker: {err}");
    }
    tx
}

pub(super) fn spawn_preview_worker(
    handle: AppHandle<AppState>,
) -> mpsc::Sender<FilePreviewRequest> {
    let (tx, rx) = mpsc::channel::<FilePreviewRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-preview".to_owned())
        .spawn(move || {
            while let Ok(mut request) = rx.recv() {
                // Hovering quickly across rows changes selection often; only the latest matters.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                let preview = crate::file_preview::build_preview(&request.path);
                let generation = request.generation;
                handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                    s.finish_file_preview(generation, preview);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start preview worker: {err}");
    }
    tx
}

pub(super) fn spawn_color_picker_worker(
    handle: AppHandle<AppState>,
    capture_cancel: CaptureCancel,
) -> mpsc::Sender<CaptureRequest> {
    let (tx, rx) = mpsc::channel::<CaptureRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-color-picker".to_owned())
        .spawn(move || {
            while let Ok(mut request) = rx.recv() {
                // Let the Rune window finish hiding before capturing the desktop.
                std::thread::sleep(Duration::from_millis(150));
                // Superseded picks queued while hiding must not each show a picker window.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                let generation = request.generation;
                if capture_cancel.epoch() != request.epoch {
                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                        s.finish_color_pick(generation, Ok(None), tx);
                    });
                    continue;
                }
                #[cfg(target_os = "linux")]
                let result = native::colors::pick_color(&capture_cancel, request.epoch);
                #[cfg(not(target_os = "linux"))]
                let result = native::colors::pick_color();
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_color_pick(generation, result, tx);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start colour picker worker: {err}");
    }
    tx
}

pub(super) fn spawn_screen_ocr_worker(
    handle: AppHandle<AppState>,
    capture_cancel: CaptureCancel,
) -> mpsc::Sender<CaptureRequest> {
    let (tx, rx) = mpsc::channel::<CaptureRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-screen-ocr".to_owned())
        .spawn(move || {
            while let Ok(mut request) = rx.recv() {
                // Let the Rune window finish hiding before capturing the desktop.
                std::thread::sleep(Duration::from_millis(150));
                // Superseded captures queued while hiding must not run stale OCR passes.
                while let Ok(next) = rx.try_recv() {
                    request = next;
                }
                let generation = request.generation;
                if capture_cancel.epoch() != request.epoch {
                    handle.update(move |s: &mut AppState, tx: &mut Tx| {
                        s.finish_screen_ocr(generation, Ok(None), tx);
                    });
                    continue;
                }
                #[cfg(target_os = "linux")]
                let capture =
                    native::region_select::select_screen_region(&capture_cancel, request.epoch);
                #[cfg(not(target_os = "linux"))]
                let capture = native::region_select::select_screen_region();
                let result = ocr_screen_capture(capture);
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_screen_ocr(generation, result, tx);
                });
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start screen OCR worker: {err}");
    }
    tx
}

pub(super) fn spawn_ocr_worker(handle: AppHandle<AppState>) -> mpsc::Sender<OcrRequest> {
    let (tx, rx) = mpsc::channel::<OcrRequest>();
    let spawned = std::thread::Builder::new()
        .name("runecall-ocr".to_owned())
        .spawn(move || {
            while let Ok(request) = rx.recv() {
                let result = native::ocr::recognize_file(&request.path);
                let id = request.id;
                match result {
                    Ok(text) => handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                        s.finish_clipboard_ocr(&id, Some(text));
                    }),
                    Err(err) => {
                        eprintln!("runecall: OCR failed: {err}");
                        handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                            s.finish_clipboard_ocr(&id, None);
                        });
                    }
                }
            }
        });
    if let Err(err) = spawned {
        eprintln!("runecall: could not start OCR worker: {err}");
    }
    tx
}

#[derive(Clone)]
pub(super) struct ScriptChildSlot {
    pub(super) child: Arc<Mutex<Option<Child>>>,
    pub(super) job: Arc<shell::ScriptJob>,
    pub(super) cancelled: Arc<AtomicBool>,
}

/// Read a child pipe to EOF while keeping at most `SCRIPT_OUTPUT_CAP` bytes.
pub(super) fn read_capped(mut reader: impl Read) -> (String, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut buf = [0u8; 8192];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let room = SCRIPT_OUTPUT_CAP.saturating_sub(kept.len());
                if room > 0 {
                    let take = n.min(room);
                    kept.extend_from_slice(&buf[..take]);
                    if take < n {
                        truncated = true;
                    }
                } else {
                    truncated = true;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    (String::from_utf8_lossy(&kept).into_owned(), truncated)
}
