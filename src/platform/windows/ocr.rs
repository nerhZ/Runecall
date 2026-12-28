//! Local OCR for clipboard images and screen captures using Windows.Media.Ocr.
//!
//! Runs entirely offline with installed Windows OCR language packs. Inputs are normalised
//! before recognition: luminance conversion, automatic contrast stretch, dark-background
//! inversion, adaptive upscaling for small text, and padding. Images up to 1,400 px long are
//! tried at 1.5x, 2x, and 1x; images up to 1,000 px long also get a 1.5x binarised pass, and
//! the richest result wins. Output is assembled line by line so line breaks survive in copied
//! text. Callers invoke this from a background worker; async WinRT operations are awaited on
//! that worker thread.

use std::path::Path;

use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
    ExifOrientationMode,
};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

pub const MAX_OCR_CHARS: usize = 16_000;

const OCR_MARGIN: u32 = 24;
const SMALL_IMAGE_LONGEST: u32 = 1_000;

pub fn recognize_file(path: &Path) -> Result<String, String> {
    let bytes =
        crate::secure_store::read_bytes_with_format(path, crate::secure_store::LegacyFormat::Png)
            .map_err(|err| format!("could not read {}: {err}", path.display()))?
            .ok_or_else(|| format!("{} no longer exists", path.display()))?;
    recognize_image_bytes(&bytes)
}

pub fn recognize_image_bytes(bytes: &[u8]) -> Result<String, String> {
    let (width, height, luma) = super::icons::decode_png_luma(bytes)?;
    recognize_luma(width, height, luma)
}

pub(crate) fn recognize_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<String, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "Image size overflow".to_owned())?;
    if width == 0 || height == 0 || rgba.len() != expected {
        return Err("Image has invalid dimensions".to_owned());
    }
    recognize_luma(width, height, luminance_from_rgba(rgba))
}

fn recognize_luma(width: u32, height: u32, mut luma: Vec<u8>) -> Result<String, String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| "Image size overflow".to_owned())?;
    if width == 0 || height == 0 || luma.len() != expected {
        return Err("Image has invalid dimensions".to_owned());
    }

    // OCR runs on background worker threads; MTA avoids requiring a message pump while waiting
    // on WinRT async operations.
    let _com = super::shortcut::ComGuard::init_mta();
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|err| format!("Text recognition is unavailable: {err}"))?;
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(4096).max(1);
    normalise_luma(&mut luma);
    let plans = variant_plans(width, height, max_dim);

    let mut best: Option<(usize, String)> = None;
    let mut last_error: Option<String> = None;
    for plan in plans {
        let variant = build_variant(&luma, width, height, plan);
        match recognize_prepared(&engine, &variant) {
            Ok(text) => {
                let score = text_quality(&text);
                if best
                    .as_ref()
                    .is_none_or(|(best_score, _)| score > *best_score)
                {
                    best = Some((score, text));
                }
            }
            Err(err) => last_error = Some(err),
        }
    }

    let Some((_, text)) = best else {
        return Err(last_error.unwrap_or_else(|| "Text recognition produced no result".to_owned()));
    };
    let trimmed = text.trim();
    Ok(trimmed.chars().take(MAX_OCR_CHARS).collect())
}

fn recognize_prepared(engine: &OcrEngine, image: &PreparedImage) -> Result<String, String> {
    let png = luma_to_png(image)?;
    let stream = InMemoryRandomAccessStream::new()
        .map_err(|err| format!("Text recognition stream: {err}"))?;
    let writer = DataWriter::CreateDataWriter(&stream)
        .map_err(|err| format!("Text recognition writer: {err}"))?;
    writer
        .WriteBytes(&png)
        .map_err(|err| format!("Text recognition write: {err}"))?;
    let _ = writer
        .StoreAsync()
        .map_err(|err| format!("Text recognition store: {err}"))?
        .get()
        .map_err(|err| format!("Text recognition store: {err}"))?;
    let _ = writer
        .FlushAsync()
        .map_err(|err| format!("Text recognition flush: {err}"))?
        .get()
        .map_err(|err| format!("Text recognition flush: {err}"))?;
    let _ = writer.DetachStream();
    stream
        .Seek(0)
        .map_err(|err| format!("Text recognition seek: {err}"))?;

    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|err| format!("Text recognition decode: {err}"))?
        .get()
        .map_err(|err| format!("Text recognition decode: {err}"))?;
    let transform =
        BitmapTransform::new().map_err(|err| format!("Text recognition transform: {err}"))?;
    transform
        .SetScaledWidth(image.width)
        .map_err(|err| format!("Text recognition scale: {err}"))?;
    transform
        .SetScaledHeight(image.height)
        .map_err(|err| format!("Text recognition scale: {err}"))?;
    let bitmap = decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .map_err(|err| format!("Text recognition bitmap: {err}"))?
        .get()
        .map_err(|err| format!("Text recognition bitmap: {err}"))?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|err| format!("Text recognition engine: {err}"))?
        .get()
        .map_err(|err| format!("Text recognition engine: {err}"))?;
    ocr_result_text(&result)
}

fn ocr_result_text(result: &OcrResult) -> Result<String, String> {
    let lines = result
        .Lines()
        .map_err(|err| format!("Text recognition lines: {err}"))?;
    let mut out = Vec::new();
    for line in lines {
        let text = line
            .Text()
            .map_err(|err| format!("Text recognition line text: {err}"))?
            .to_string_lossy();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_owned());
        }
    }
    Ok(out.join("\n"))
}

#[derive(Clone, Debug)]
struct PreparedImage {
    width: u32,
    height: u32,
    luma: Vec<u8>,
}

#[derive(Clone, Copy)]
struct VariantPlan {
    scaled_w: u32,
    scaled_h: u32,
    binary: bool,
}

fn variant_plans(width: u32, height: u32, max_dim: u32) -> Vec<VariantPlan> {
    let content_max = max_dim.saturating_sub(OCR_MARGIN.saturating_mul(2)).max(1);
    let longest_px = width.max(height).max(1);
    let longest = f64::from(longest_px);
    // Windows OCR is sensitive to glyph size: small screenshots need upscaling, but too much
    // upscaling (for example 2x on already-16px text) can make it merge or drop narrow tokens
    // such as times. Small images therefore try 1.5x first, then 2x and 1x, and the richest
    // result wins. Large inputs are not upscaled and use a single pass.
    let scales: &[f64] = if longest_px <= 1_400 {
        &[1.5, 2.0, 1.0]
    } else {
        &[1.0]
    };
    let mut plans = Vec::new();
    let mut seen: Vec<(u32, u32)> = Vec::new();
    for &target_scale in scales {
        let scale = target_scale
            .min(f64::from(content_max) / longest)
            .max(1.0 / longest);
        let scaled_w = ((f64::from(width) * scale).round() as u32).max(1);
        let scaled_h = ((f64::from(height) * scale).round() as u32).max(1);
        if seen.contains(&(scaled_w, scaled_h)) {
            continue;
        }
        seen.push((scaled_w, scaled_h));
        plans.push(VariantPlan {
            scaled_w,
            scaled_h,
            binary: false,
        });
        if target_scale == 1.5 && longest_px <= SMALL_IMAGE_LONGEST {
            plans.push(VariantPlan {
                scaled_w,
                scaled_h,
                binary: true,
            });
        }
    }
    plans
}

fn build_variant(luma: &[u8], width: u32, height: u32, plan: VariantPlan) -> PreparedImage {
    let scaled = resize_luma(luma, width, height, plan.scaled_w, plan.scaled_h);
    if plan.binary {
        let binary = binarize_otsu(&scaled);
        pad_luma(&binary, plan.scaled_w, plan.scaled_h, OCR_MARGIN, 255)
    } else {
        pad_luma(&scaled, plan.scaled_w, plan.scaled_h, OCR_MARGIN, 250)
    }
}

#[cfg(test)]
fn prepare_variants(width: u32, height: u32, rgba: &[u8], max_dim: u32) -> Vec<PreparedImage> {
    let mut luma = luminance_from_rgba(rgba);
    normalise_luma(&mut luma);
    variant_plans(width, height, max_dim)
        .into_iter()
        .map(|plan| build_variant(&luma, width, height, plan))
        .collect()
}

fn luma_to_png(image: &PreparedImage) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity(image.luma.len() * 4);
    for &value in &image.luma {
        rgba.extend_from_slice(&[value, value, value, 255]);
    }
    super::icons::encode_png(image.width, image.height, &rgba)
}

fn luminance_from_rgba(rgba: &[u8]) -> Vec<u8> {
    let mut luma = Vec::with_capacity(rgba.len() / 4);
    for px in rgba.as_chunks::<4>().0 {
        // Composite transparency over white so transparent captures keep dark marks visible.
        luma.push(super::icons::composite_luma(px[0], px[1], px[2], px[3]));
    }
    luma
}

fn normalise_luma(luma: &mut [u8]) {
    if luma.is_empty() {
        return;
    }
    let mut hist = [0u32; 256];
    for &px in luma.iter() {
        hist[px as usize] += 1;
    }
    let total = luma.len() as u32;
    let low = percentile(&hist, total, 0.02);
    let high = percentile(&hist, total, 0.98);
    let median = percentile(&hist, total, 0.50);
    let mut stretched_median = median;
    if high > low.saturating_add(8) {
        let span = f32::from(high - low);
        for px in luma.iter_mut() {
            let scaled = (f32::from(*px) - f32::from(low)) * 255.0 / span;
            *px = scaled.round().clamp(0.0, 255.0) as u8;
        }
        stretched_median = ((f32::from(median) - f32::from(low)) * 255.0 / span)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    // Dark backgrounds (dark-mode screenshots, white HUD text over imagery) recognise more
    // reliably after inversion to dark text on a light background. Use the median after the
    // stretch so mid-tone panels are classified by their normalised brightness.
    if stretched_median < 128 {
        for px in luma.iter_mut() {
            *px = 255 - *px;
        }
    }
}

fn percentile(hist: &[u32; 256], total: u32, fraction: f32) -> u8 {
    let target = ((total as f64) * f64::from(fraction)).floor() as u32;
    let mut seen = 0u32;
    for (value, &count) in hist.iter().enumerate() {
        seen = seen.saturating_add(count);
        if seen >= target.max(1) {
            return value as u8;
        }
    }
    255
}

fn resize_luma(src: &[u8], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u8> {
    if sw == dw && sh == dh {
        return src.to_vec();
    }
    let mut out = vec![0u8; dw as usize * dh as usize];
    let sx_ratio = sw as f32 / dw as f32;
    let sy_ratio = sh as f32 / dh as f32;
    let max_x = sw.saturating_sub(1) as f32;
    let max_y = sh.saturating_sub(1) as f32;
    for y in 0..dh {
        let sy = (((y as f32 + 0.5) * sy_ratio) - 0.5).clamp(0.0, max_y);
        let y0 = sy.floor() as u32;
        let y1 = (y0 + 1).min(sh.saturating_sub(1));
        let fy = sy - y0 as f32;
        let row0 = y0 as usize * sw as usize;
        let row1 = y1 as usize * sw as usize;
        let out_row = y as usize * dw as usize;
        for x in 0..dw {
            let sx = (((x as f32 + 0.5) * sx_ratio) - 0.5).clamp(0.0, max_x);
            let x0 = sx.floor() as u32;
            let x1 = (x0 + 1).min(sw.saturating_sub(1));
            let fx = sx - x0 as f32;
            let p00 = f32::from(src[row0 + x0 as usize]);
            let p10 = f32::from(src[row0 + x1 as usize]);
            let p01 = f32::from(src[row1 + x0 as usize]);
            let p11 = f32::from(src[row1 + x1 as usize]);
            let top = p00 + (p10 - p00) * fx;
            let bottom = p01 + (p11 - p01) * fx;
            out[out_row + x as usize] = (top + (bottom - top) * fy).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

fn pad_luma(src: &[u8], sw: u32, sh: u32, margin: u32, fill: u8) -> PreparedImage {
    let width = sw + margin * 2;
    let height = sh + margin * 2;
    let mut luma = vec![fill; width as usize * height as usize];
    for y in 0..sh {
        let src_start = y as usize * sw as usize;
        let dst_start = (y + margin) as usize * width as usize + margin as usize;
        luma[dst_start..dst_start + sw as usize]
            .copy_from_slice(&src[src_start..src_start + sw as usize]);
    }
    PreparedImage {
        width,
        height,
        luma,
    }
}

fn binarize_otsu(src: &[u8]) -> Vec<u8> {
    let threshold = otsu_threshold(src);
    src.iter()
        .map(|&px| if px <= threshold { 0 } else { 255 })
        .collect()
}

fn otsu_threshold(src: &[u8]) -> u8 {
    let mut hist = [0u64; 256];
    for &px in src {
        hist[px as usize] += 1;
    }
    let total = src.len() as f64;
    if total == 0.0 {
        return 128;
    }
    let sum_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(value, &count)| value as f64 * count as f64)
        .sum();
    let mut sum_back = 0.0f64;
    let mut weight_back = 0.0f64;
    let mut best_threshold = 0u8;
    let mut best_variance = -1.0f64;
    for (value, &count) in hist.iter().enumerate().take(255) {
        weight_back += count as f64;
        if weight_back == 0.0 {
            continue;
        }
        let weight_fore = total - weight_back;
        if weight_fore == 0.0 {
            break;
        }
        sum_back += value as f64 * count as f64;
        let mean_back = sum_back / weight_back;
        let mean_fore = (sum_all - sum_back) / weight_fore;
        let variance = weight_back * weight_fore * (mean_back - mean_fore).powi(2);
        if variance > best_variance {
            best_variance = variance;
            best_threshold = value as u8;
        }
    }
    best_threshold
}

fn text_quality(text: &str) -> usize {
    let alnum = text.chars().filter(|ch| ch.is_alphanumeric()).count();
    let meaningful_words = text
        .split_whitespace()
        .filter(|word| word.chars().filter(|ch| ch.is_alphanumeric()).count() >= 2)
        .count();
    let lines = text
        .lines()
        .filter(|line| line.chars().any(|ch| ch.is_alphanumeric()))
        .count();
    alnum + meaningful_words * 2 + lines * 6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_rejects_invalid_image_bytes_cleanly() {
        assert!(recognize_image_bytes(b"not an image").is_err());
    }

    #[test]
    fn streaming_png_luma_matches_the_full_rgba_luminance_pipeline() {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 255, 255, 255, 255, 20, 30, 40, 200, 250,
            240, 230, 64, 0, 0, 0, 255, 127, 127, 127, 255,
        ];
        let png = super::super::icons::encode_png(4, 2, &pixels).unwrap();
        let (width, height, luma) = super::super::icons::decode_png_luma(&png).unwrap();
        let (full_width, full_height, rgba) = super::super::icons::decode_png(&png).unwrap();
        assert_eq!((width, height), (full_width, full_height));
        assert_eq!(
            luma,
            luminance_from_rgba(&rgba),
            "streaming luminance must match decode_png plus luminance_from_rgba"
        );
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

    #[test]
    fn ocr_recovers_small_multiline_text_with_times_and_coordinates() {
        let bytes = include_bytes!("../../../tests/fixtures/ocr-navman.png");
        match recognize_image_bytes(bytes) {
            Ok(text) => {
                // Query the recognizer language only after a cold OCR pass has warmed the engine;
                // creating and querying an engine before any recognition can crash Windows OCR.
                let language_tag = {
                    let _com = super::super::shortcut::ComGuard::init_mta();
                    OcrEngine::TryCreateFromUserProfileLanguages()
                        .ok()
                        .and_then(|engine| engine.RecognizerLanguage().ok())
                        .and_then(|language| language.LanguageTag().ok())
                        .map(|tag| tag.to_string_lossy().to_ascii_lowercase())
                };
                if !language_tag
                    .as_deref()
                    .is_some_and(|tag| tag.split('-').next().is_some_and(|primary| primary == "en"))
                {
                    eprintln!(
                        "skipping strict OCR fixture assertions for recognizer language {:?}",
                        language_tag
                    );
                    assert!(!text.trim().is_empty(), "OCR returned empty text");
                    return;
                }
                let lines: Vec<&str> = text.lines().collect();
                assert!(
                    lines.iter().any(|line| line.contains("Navman")),
                    "missing first line in {text:?}"
                );
                assert!(
                    lines.iter().any(|line| {
                        line.contains("2026/10/26")
                            && line.contains("09:49:46")
                            && line.contains("0 km/h")
                    }),
                    "missing time or speed in {text:?}"
                );
                assert!(
                    lines.iter().any(|line| {
                        line.contains("42")
                            && line.contains("40.9")
                            && line.contains("147")
                            && line.contains("38.9")
                    }),
                    "missing coordinate line in {text:?}"
                );
                assert!(lines.len() >= 3, "line breaks were flattened: {text:?}");
            }
            Err(err) if err.contains("unavailable") => {
                eprintln!("skipping OCR assertion: {err}");
            }
            Err(err) => panic!("OCR failed: {err}"),
        }
    }

    #[test]
    fn preprocessing_inverts_dark_backgrounds_and_preserves_light_ones() {
        let dark = vec![20u8; 400];
        let mut luma = luminance_from_rgba(
            &dark
                .iter()
                .flat_map(|&v| [v, v, v, 255])
                .collect::<Vec<_>>(),
        );
        luma[0] = 220;
        normalise_luma(&mut luma);
        assert!(
            luma[0] < 100,
            "light text should become dark after inversion"
        );
        assert!(luma[1] > 180, "dark background should become light");

        let light = vec![240u8; 400];
        let mut luma = luminance_from_rgba(
            &light
                .iter()
                .flat_map(|&v| [v, v, v, 255])
                .collect::<Vec<_>>(),
        );
        luma[0] = 20;
        normalise_luma(&mut luma);
        assert!(
            luma[0] < 100,
            "dark text should stay dark on a light background"
        );
        assert!(luma[1] > 180, "light background should stay light");

        // Mid-tone backgrounds need polarity based on the stretched image, not the raw median.
        let mut mid_dark_text = vec![20u8; 5];
        mid_dark_text.extend(vec![100u8; 95]);
        let mut luma = luminance_from_rgba(
            &mid_dark_text
                .iter()
                .flat_map(|&v| [v, v, v, 255])
                .collect::<Vec<_>>(),
        );
        normalise_luma(&mut luma);
        assert!(
            luma[0] < 80,
            "dark text on a mid-grey panel should stay dark"
        );
        assert!(
            luma[5] > 180,
            "mid-grey panel background should normalise light"
        );

        let mut mid_light_text = vec![140u8; 95];
        mid_light_text.extend(vec![250u8; 5]);
        let mut luma = luminance_from_rgba(
            &mid_light_text
                .iter()
                .flat_map(|&v| [v, v, v, 255])
                .collect::<Vec<_>>(),
        );
        normalise_luma(&mut luma);
        assert!(
            luma[95] < 80,
            "light text on a mid-grey panel should normalise dark"
        );
        assert!(luma[0] > 180, "mid-grey panel background should stay light");
    }

    #[test]
    fn preprocessing_upscales_small_images_and_respects_max_dimension() {
        let rgba = vec![255u8; 100 * 40 * 4];
        let variants = prepare_variants(100, 40, &rgba, 4096);
        assert_eq!(
            variants.len(),
            4,
            "small images get 1.5x soft, 1.5x binary, 2x, and 1x passes"
        );
        let soft = &variants[0];
        assert_eq!(soft.width, 150 + OCR_MARGIN * 2);
        assert_eq!(soft.height, 60 + OCR_MARGIN * 2);
        let original = &variants[3];
        assert_eq!(original.width, 100 + OCR_MARGIN * 2);
        assert_eq!(original.height, 40 + OCR_MARGIN * 2);

        let big_variants = prepare_variants(8_000, 1_000, &vec![128u8; 8_000 * 1_000 * 4], 4096);
        assert_eq!(big_variants.len(), 1, "large images use one pass");
        let big = &big_variants[0];
        assert!(big.width <= 4096 && big.height <= 4096);
        assert!(big.width >= 4000, "only downscales enough to fit the limit");
    }

    #[test]
    fn text_quality_prefers_complete_multiline_results() {
        let partial = "Navman 2026/10/26 0 km/h";
        let complete = "Navman\n2026/10/26 09:49:46 0 km/h\nS 42°52'40.9\" E 147°19'38.9\"";
        assert!(text_quality(complete) > text_quality(partial));
    }
}
