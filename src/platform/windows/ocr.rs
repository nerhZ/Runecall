//! Local OCR for clipboard images using the built-in Windows.Media.Ocr engine.
//!
//! Runs entirely offline with installed Windows OCR language packs. Callers invoke this from a
//! background worker; async WinRT operations are awaited on that worker thread.

use std::path::Path;

use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

pub const MAX_OCR_CHARS: usize = 16_000;

pub fn recognize_file(path: &Path) -> Result<String, String> {
    let bytes = crate::secure_store::read_bytes(path)
        .map_err(|err| format!("could not read {}: {err}", path.display()))?
        .ok_or_else(|| format!("{} no longer exists", path.display()))?;
    recognize_image_bytes(&bytes)
}

/// Capture the monitor containing the pointer and extract its visible text.
pub fn recognize_pointer_monitor() -> Result<String, String> {
    let (width, height, rgba) = super::capture::capture_pointer_monitor()?;
    let png = super::icons::encode_png(width, height, &rgba)?;
    recognize_image_bytes(&png)
}

pub fn recognize_image_bytes(bytes: &[u8]) -> Result<String, String> {
    // OCR runs on background worker threads; MTA avoids requiring a message pump while waiting
    // on WinRT async operations.
    let _com = super::shortcut::ComGuard::init_mta();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|err| format!("Windows OCR is unavailable: {err}"))?;

    let stream = InMemoryRandomAccessStream::new().map_err(|err| format!("OCR stream: {err}"))?;
    let writer =
        DataWriter::CreateDataWriter(&stream).map_err(|err| format!("OCR writer: {err}"))?;
    writer
        .WriteBytes(bytes)
        .map_err(|err| format!("OCR write: {err}"))?;
    let _ = writer
        .StoreAsync()
        .map_err(|err| format!("OCR store: {err}"))?
        .get()
        .map_err(|err| format!("OCR store: {err}"))?;
    let _ = writer
        .FlushAsync()
        .map_err(|err| format!("OCR flush: {err}"))?
        .get()
        .map_err(|err| format!("OCR flush: {err}"))?;
    let _ = writer.DetachStream();
    stream.Seek(0).map_err(|err| format!("OCR seek: {err}"))?;

    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|err| format!("OCR decode: {err}"))?
        .get()
        .map_err(|err| format!("OCR decode: {err}"))?;
    let width = decoder
        .PixelWidth()
        .map_err(|err| format!("OCR dimensions: {err}"))?;
    let height = decoder
        .PixelHeight()
        .map_err(|err| format!("OCR dimensions: {err}"))?;
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(4096).max(1);
    // Always normalise through the transform path so JPEG/EXIF orientation, alpha mode, and
    // pixel format match what Windows.Media.Ocr expects even when no downscaling is needed.
    let scale = if width > max_dim || height > max_dim {
        f64::from(max_dim) / f64::from(width.max(height).max(1))
    } else {
        1.0
    };
    let scaled_w = ((f64::from(width) * scale).floor() as u32).max(1);
    let scaled_h = ((f64::from(height) * scale).floor() as u32).max(1);
    let transform = BitmapTransform::new().map_err(|err| format!("OCR transform: {err}"))?;
    transform
        .SetScaledWidth(scaled_w)
        .map_err(|err| format!("OCR scale: {err}"))?;
    transform
        .SetScaledHeight(scaled_h)
        .map_err(|err| format!("OCR scale: {err}"))?;
    let bitmap = decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .map_err(|err| format!("OCR bitmap: {err}"))?
        .get()
        .map_err(|err| format!("OCR bitmap: {err}"))?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|err| format!("OCR recognise: {err}"))?
        .get()
        .map_err(|err| format!("OCR recognise: {err}"))?;
    let text = result
        .Text()
        .map_err(|err| format!("OCR text: {err}"))?
        .to_string_lossy();
    let trimmed = text.trim();
    Ok(trimmed.chars().take(MAX_OCR_CHARS).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_rejects_invalid_image_bytes_cleanly() {
        assert!(recognize_image_bytes(b"not an image").is_err());
    }

    #[test]
    fn ocr_reads_rendered_settings_screenshot_when_available() {
        let path = std::path::Path::new("docs/images/settings.png");
        if !path.exists() {
            return;
        }
        match recognize_file(path) {
            Ok(text) => {
                println!("OCR sample: {}", text.chars().take(300).collect::<String>());
                assert!(!text.trim().is_empty());
            }
            Err(err) if err.contains("unavailable") => {
                eprintln!("skipping OCR assertion: {err}");
            }
            Err(err) => panic!("OCR failed: {err}"),
        }
    }
}
