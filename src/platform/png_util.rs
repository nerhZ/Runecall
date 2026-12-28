//! Cross-platform pure-Rust PNG encoding, decoding, bounded downscaling, and icon cache naming.

use std::io::Cursor;
use std::path::{Path, PathBuf};

pub const MAX_PNG_DIM: u32 = 8_192;
pub const MAX_PNG_PIXELS: u64 = 16_000_000;

fn png_dimensions_ok(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > MAX_PNG_DIM || height > MAX_PNG_DIM {
        return Err("PNG dimensions exceed limits".to_owned());
    }
    if u64::from(width) * u64::from(height) > MAX_PNG_PIXELS {
        return Err("PNG pixel count exceeds limits".to_owned());
    }
    Ok(())
}

fn scaled_dimensions(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width <= max_width && height <= max_height {
        return (width, height);
    }
    let scale =
        (f64::from(max_width) / f64::from(width)).min(f64::from(max_height) / f64::from(height));
    (
        ((f64::from(width) * scale).floor() as u32).max(1),
        ((f64::from(height) * scale).floor() as u32).max(1),
    )
}

/// Fit RGBA pixels inside `(max_width, max_height)` using nearest-neighbour downscaling.
pub fn fit_rgba_to_bounds(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    max_width: u32,
    max_height: u32,
) -> (u32, u32, Vec<u8>) {
    let max_width = max_width.clamp(1, 1024);
    let max_height = max_height.clamp(1, 1024);
    if width <= max_width && height <= max_height {
        return (width, height, rgba);
    }
    let scale =
        (f64::from(max_width) / f64::from(width)).min(f64::from(max_height) / f64::from(height));
    let out_w = ((f64::from(width) * scale).floor() as u32).max(1);
    let out_h = ((f64::from(height) * scale).floor() as u32).max(1);
    let mut out = vec![0u8; out_w as usize * out_h as usize * 4];
    for y in 0..out_h {
        let src_y = ((u64::from(y) * u64::from(height)) / u64::from(out_h))
            .min(u64::from(height - 1)) as u32;
        for x in 0..out_w {
            let src_x = ((u64::from(x) * u64::from(width)) / u64::from(out_w))
                .min(u64::from(width - 1)) as u32;
            let src = ((src_y * width + src_x) * 4) as usize;
            let dst = ((y * out_w + x) * 4) as usize;
            out[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    (out_w, out_h, out)
}

/// Encode RGBA pixels as PNG.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|err| format!("PNG header: {err}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|err| format!("PNG data: {err}"))?;
    }
    Ok(out)
}

/// Decode a PNG directly to a bounded size without materialising the full-resolution frame.
/// Non-interlaced PNGs stream row by row into a box-averaged RGBA output buffer.
pub fn decode_png_scaled(
    bytes: &[u8],
    max_width: u32,
    max_height: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let max_width = max_width.clamp(1, MAX_PNG_DIM);
    let max_height = max_height.clamp(1, MAX_PNG_DIM);
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|err| format!("PNG decode: {err}"))?;
    let (width, height, interlaced) = {
        let header = reader.info();
        png_dimensions_ok(header.width, header.height)?;
        (header.width, header.height, header.interlaced)
    };
    if width <= max_width && height <= max_height {
        return decode_png(bytes);
    }
    if interlaced {
        let (width, height, rgba) = decode_png(bytes)?;
        let (out_w, out_h) = scaled_dimensions(width, height, max_width, max_height);
        return Ok(fit_rgba_to_bounds(width, height, rgba, out_w, out_h));
    }
    let (out_w, out_h) = scaled_dimensions(width, height, max_width, max_height);
    let (color, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight {
        return Err(format!("unsupported PNG bit depth {depth:?}"));
    }
    let bpp = match color {
        png::ColorType::Rgba => 4usize,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        other => return Err(format!("unsupported PNG colour type {other:?}")),
    };
    let expected_row = width as usize * bpp;
    let mut col_counts = vec![0u64; out_w as usize];
    for sx in 0..width {
        col_counts[(sx * out_w / width) as usize] += 1;
    }
    let mut row_sums = vec![[0u32; 4]; out_w as usize];
    let mut acc = vec![[0u64; 4]; out_w as usize];
    let mut acc_rows = 0u64;
    let mut current_dy: Option<u32> = None;
    let mut out = vec![0u8; out_w as usize * out_h as usize * 4];
    let finalize = |dy: u32, acc: &[[u64; 4]], rows: u64, col_counts: &[u64], out: &mut [u8]| {
        if rows == 0 {
            return;
        }
        for dx in 0..out_w as usize {
            let denom = rows * col_counts[dx].max(1);
            let dst = (dy as usize * out_w as usize + dx) * 4;
            for c in 0..4 {
                out[dst + c] = ((acc[dx][c] + denom / 2) / denom).min(255) as u8;
            }
        }
    };
    for y in 0..height {
        let row = reader
            .next_row()
            .map_err(|err| format!("PNG row: {err}"))?
            .ok_or_else(|| "PNG ended before all rows were decoded".to_owned())?;
        let data = row.data();
        if data.len() != expected_row {
            return Err("PNG decoded row size mismatch".to_owned());
        }
        row_sums.fill([0; 4]);
        for sx in 0..width as usize {
            let dx = (sx as u32 * out_w / width) as usize;
            let px = &data[sx * bpp..sx * bpp + bpp];
            let rgba = match color {
                png::ColorType::Rgba => [px[0], px[1], px[2], px[3]],
                png::ColorType::Rgb => [px[0], px[1], px[2], 255],
                png::ColorType::GrayscaleAlpha => [px[0], px[0], px[0], px[1]],
                png::ColorType::Grayscale => [px[0], px[0], px[0], 255],
                _ => unreachable!(),
            };
            let sum = &mut row_sums[dx];
            for c in 0..4 {
                sum[c] += u32::from(rgba[c]);
            }
        }
        let dy = y * out_h / height;
        if let Some(prev) = current_dy
            && prev != dy
        {
            finalize(prev, &acc, acc_rows, &col_counts, &mut out);
            acc.fill([0; 4]);
            acc_rows = 0;
        }
        current_dy = Some(dy);
        for dx in 0..out_w as usize {
            for c in 0..4 {
                acc[dx][c] += u64::from(row_sums[dx][c]);
            }
        }
        acc_rows += 1;
    }
    if let Some(dy) = current_dy {
        finalize(dy, &acc, acc_rows, &col_counts, &mut out);
    }
    Ok((out_w, out_h, out))
}

/// Composite one straight-alpha sRGB pixel over white and convert it to 8-bit luminance.
#[cfg(windows)]
pub fn composite_luma(r: u8, g: u8, b: u8, a: u8) -> u8 {
    let alpha = u32::from(a);
    let blend =
        |channel: u8| -> u32 { (u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255 };
    let r = blend(r) as f32;
    let g = blend(g) as f32;
    let b = blend(b) as f32;
    let value = (0.2126 * r + 0.7152 * g + 0.0722 * b).round();
    value.clamp(0.0, 255.0) as u8
}

/// Decode a PNG directly into luminance bytes (white-composited, matching [`composite_luma`]).
#[cfg(windows)]
pub fn decode_png_luma(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|err| format!("PNG decode: {err}"))?;
    let (width, height, interlaced) = {
        let header = reader.info();
        png_dimensions_ok(header.width, header.height)?;
        (header.width, header.height, header.interlaced)
    };
    if interlaced {
        let (width, height, rgba) = decode_png(bytes)?;
        let mut luma = Vec::with_capacity(rgba.len() / 4);
        for px in rgba.as_chunks::<4>().0 {
            luma.push(composite_luma(px[0], px[1], px[2], px[3]));
        }
        return Ok((width, height, luma));
    }
    let (color, depth) = reader.output_color_type();
    if depth != png::BitDepth::Eight {
        return Err(format!("unsupported PNG bit depth {depth:?}"));
    }
    let bpp = match color {
        png::ColorType::Rgba => 4usize,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Grayscale => 1,
        other => return Err(format!("unsupported PNG colour type {other:?}")),
    };
    let expected_row = width as usize * bpp;
    let mut luma = Vec::with_capacity(width as usize * height as usize);
    for _ in 0..height {
        let row = reader
            .next_row()
            .map_err(|err| format!("PNG row: {err}"))?
            .ok_or_else(|| "PNG ended before all rows were decoded".to_owned())?;
        let data = row.data();
        if data.len() != expected_row {
            return Err("PNG decoded row size mismatch".to_owned());
        }
        match color {
            png::ColorType::Rgba => {
                for px in data.as_chunks::<4>().0 {
                    luma.push(composite_luma(px[0], px[1], px[2], px[3]));
                }
            }
            png::ColorType::Rgb => {
                for px in data.as_chunks::<3>().0 {
                    luma.push(composite_luma(px[0], px[1], px[2], 255));
                }
            }
            png::ColorType::GrayscaleAlpha => {
                for px in data.as_chunks::<2>().0 {
                    luma.push(composite_luma(px[0], px[0], px[0], px[1]));
                }
            }
            png::ColorType::Grayscale => {
                for &g in data {
                    luma.push(composite_luma(g, g, g, 255));
                }
            }
            _ => unreachable!(),
        }
    }
    Ok((width, height, luma))
}

/// Read only the PNG header dimensions without decoding pixel data.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), String> {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let reader = decoder
        .read_info()
        .map_err(|err| format!("PNG decode: {err}"))?;
    let header = reader.info();
    Ok((header.width, header.height))
}

/// Decode an RGBA, RGB, indexed, or greyscale PNG into bounded RGBA8 pixels.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|err| format!("PNG decode: {err}"))?;
    let header = reader.info();
    png_dimensions_ok(header.width, header.height)?;
    let buf_len = reader.output_buffer_size();
    let max_buf = (MAX_PNG_PIXELS as usize).saturating_mul(4);
    if buf_len > max_buf {
        return Err("PNG buffer exceeds limits".to_owned());
    }
    let mut buf = vec![0u8; buf_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|err| format!("PNG frame: {err}"))?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(format!("unsupported PNG bit depth {:?}", info.bit_depth));
    }
    let expected_rgba = (info.width as usize)
        .checked_mul(info.height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "PNG size overflow".to_owned())?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => {
            if data.len() != expected_rgba {
                return Err("PNG RGBA buffer size mismatch".to_owned());
            }
            data.to_vec()
        }
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(expected_rgba);
            for px in data.as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(expected_rgba);
            for &g in data {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(expected_rgba);
            for px in data.as_chunks::<2>().0 {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        other => return Err(format!("unsupported PNG colour type {other:?}")),
    };
    if rgba.len() != expected_rgba {
        return Err("PNG decoded size mismatch".to_owned());
    }
    Ok((info.width, info.height, rgba))
}

/// Whether a PNG decodes to exactly the supplied RGBA capture.
pub fn png_matches_rgba(
    bytes: &[u8],
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<bool, String> {
    let (actual_width, actual_height, actual) = decode_png(bytes)?;
    Ok(actual_width == width && actual_height == height && actual.as_slice() == rgba)
}

/// Stable cache file name for an icon source (versioned so old flattened-alpha cache entries
/// are ignored).
pub fn cache_path(cache_dir: &Path, source: &str) -> PathBuf {
    let hash = crate::theme::stable_hash(source);
    cache_dir.join(format!("icon-{hash:016x}.png"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_header_dimensions_match_encoded_image() {
        let png = encode_png(3, 2, &[0u8; 3 * 2 * 4]).unwrap();
        assert_eq!(png_dimensions(&png).unwrap(), (3, 2));
        assert!(png_dimensions(b"not a png").is_err());
    }

    #[test]
    fn png_roundtrip_preserves_rgba() {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 255, 255, 255, 0,
        ];
        let png = encode_png(2, 2, &pixels).unwrap();
        let (w, h, decoded) = decode_png(&png).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, pixels);
    }

    #[test]
    fn scaled_png_decode_streams_to_a_bounded_box_averaged_image() {
        let mut pixels = Vec::new();
        for y in 0..4u8 {
            for x in 0..4u8 {
                let color = match (x < 2, y < 2) {
                    (true, true) => [255, 0, 0, 255],
                    (false, true) => [0, 255, 0, 255],
                    (true, false) => [0, 0, 255, 128],
                    (false, false) => [255, 255, 255, 0],
                };
                pixels.extend_from_slice(&color);
            }
        }
        let png = encode_png(4, 4, &pixels).unwrap();
        let (w, h, scaled) = decode_png_scaled(&png, 2, 2).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&scaled[0..4], &[255, 0, 0, 255]);
        assert_eq!(&scaled[4..8], &[0, 255, 0, 255]);
        assert_eq!(&scaled[8..12], &[0, 0, 255, 128]);
        assert_eq!(&scaled[12..16], &[255, 255, 255, 0]);

        // Aspect-preserving bounded dimensions use floor scaling.
        let (w, h, scaled) = decode_png_scaled(&png, 3, 1).unwrap();
        assert_eq!((w, h), (1, 1));
        assert_eq!(scaled.len(), 4);
    }

    #[cfg(windows)]
    #[test]
    fn streaming_luma_matches_composite_luma_across_png_colour_types() {
        fn encode(color: png::ColorType, data: &[u8], width: u32, height: u32) -> Vec<u8> {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(color);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(data)
                .unwrap();
            out
        }
        let cases = [
            (png::ColorType::Rgb, vec![255, 0, 0, 10, 20, 30]),
            (png::ColorType::Rgba, vec![0, 0, 255, 128, 255, 255, 255, 0]),
            (png::ColorType::Grayscale, vec![40, 200]),
            (png::ColorType::GrayscaleAlpha, vec![80, 255, 180, 64]),
        ];
        for (color, data) in cases {
            let width = 2;
            let height = data.len() as u32 / (color.samples() as u32) / width;
            let png = encode(color, &data, width, height);
            let (w, h, luma) = decode_png_luma(&png).unwrap();
            let (dw, dh, rgba) = decode_png(&png).unwrap();
            assert_eq!((w, h), (dw, dh));
            let expected: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| composite_luma(px[0], px[1], px[2], px[3]))
                .collect();
            assert_eq!(luma, expected, "colour type {color:?}");
        }
    }

    #[test]
    fn thumbnail_bounds_downscale_without_upscaling() {
        let small = vec![1u8, 2, 3, 4];
        let (w, h, _) = fit_rgba_to_bounds(1, 1, small, 480, 360);
        assert_eq!((w, h), (1, 1));
        let pixels = vec![255u8; 4 * 4 * 4];
        let (w, h, out) = fit_rgba_to_bounds(4, 4, pixels, 2, 2);
        assert_eq!((w, h), (2, 2));
        assert_eq!(out.len(), 16);
    }
}
