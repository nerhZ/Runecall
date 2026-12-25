//! Crisp outline icons rasterised once from embedded SVG and tinted per state.

use std::cell::RefCell;
use std::collections::HashMap;

use rune::{Color, El, Pixels, SvgRasterOptions, el};

const ICON_RASTER_SIZE: u32 = 64;
const SVG_OPEN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">"##;
const SVG_CLOSE: &str = "</svg>";

thread_local! {
    static ICON_CACHE: RefCell<HashMap<&'static str, Pixels>> = RefCell::new(HashMap::new());
}

fn svg_source(key: &'static str) -> Option<String> {
    let body = match key {
        "sliders" => {
            r##"<path d="M4 6h8"/><path d="M16 6h4"/><path d="M4 12h3"/><path d="M11 12h9"/><path d="M4 18h10"/><path d="M18 18h2"/><circle cx="14" cy="6" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="16" cy="18" r="2"/>"##
        }
        "palette" => {
            r##"<path d="M12 3a9 9 0 1 0 0 18c1.4 0 2.2-1.1 1.7-2.2-.5-1.2.4-2.5 1.8-2.5H18a3 3 0 0 0 3-3c0-5.5-4-10.3-9-10.3Z"/><circle cx="7.5" cy="10.5" r="1" fill="#fff" stroke="none"/><circle cx="10.5" cy="7.5" r="1" fill="#fff" stroke="none"/><circle cx="14.5" cy="7.5" r="1" fill="#fff" stroke="none"/><circle cx="17.5" cy="10.5" r="1" fill="#fff" stroke="none"/>"##
        }
        "keyboard" => {
            r##"<rect x="3" y="5.5" width="18" height="13" rx="2.2"/><path d="M7 10h.01M10.5 10h.01M14 10h.01M17.5 10h.01M7 14h.01M17 14h.01M10 14h4"/>"##
        }
        "calculator" => {
            r##"<rect x="5" y="3" width="14" height="18" rx="2.2"/><rect x="8" y="6" width="8" height="3" rx="0.8"/><path d="M8 13h.01M12 13h.01M16 13h.01M8 17h.01M12 17h.01M16 17h.01"/>"##
        }
        "grid" => {
            r##"<rect x="4" y="4" width="6" height="6" rx="1.5"/><rect x="14" y="4" width="6" height="6" rx="1.5"/><rect x="4" y="14" width="6" height="6" rx="1.5"/><rect x="14" y="14" width="6" height="6" rx="1.5"/>"##
        }
        "folder" => {
            r##"<path d="M3 7.2A2.2 2.2 0 0 1 5.2 5h4l2 2h7.6A2.2 2.2 0 0 1 21 9.2v8.6a2.2 2.2 0 0 1-2.2 2.2H5.2A2.2 2.2 0 0 1 3 17.8Z"/>"##
        }
        "terminal" => {
            r##"<rect x="3" y="4" width="18" height="16" rx="2.2"/><path d="m7 9 3 3-3 3"/><path d="M13 15h4"/>"##
        }
        "book-open" => {
            r##"<path d="M12 6C10.2 4.6 7.7 4 4 4v14c3.7 0 6.2.6 8 2 1.8-1.4 4.3-2 8-2V4c-3.7 0-6.2.6-8 2Z"/><path d="M12 6v14"/>"##
        }
        "tags" => {
            r##"<path d="M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8Z"/><circle cx="8" cy="8" r="1.3"/>"##
        }
        "activity" => r##"<path d="M3 12h4l2.5-7 5 14 2.5-7h4"/>"##,
        "plug" => {
            r##"<path d="M9 3v5M15 3v5"/><path d="M6 8h12v3a6 6 0 0 1-12 0V8Z"/><path d="M12 17v4"/>"##
        }
        "smile" => {
            r##"<circle cx="12" cy="12" r="9"/><path d="M8.4 14.2c.9 1.5 2.2 2.2 3.6 2.2s2.7-.7 3.6-2.2"/><path d="M9 9.6h.01M15 9.6h.01"/>"##
        }
        "clipboard" => {
            r##"<rect x="5" y="4" width="14" height="16" rx="2.2"/><path d="M9 4.2v2.4h6V4.2"/><path d="M9 11h6M9 15h4"/>"##
        }
        "windows" => {
            r##"<rect x="3.5" y="3.5" width="7" height="7" rx="1.6"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.6"/><rect x="3.5" y="13.5" width="7" height="7" rx="1.6"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.6"/>"##
        }
        "notes" => r##"<path d="M8.5 17V7l7 10V7"/>"##,
        "play" => {
            r##"<polygon points="6 4 20 12 6 20 6 4" fill="#fff" stroke="#fff" stroke-width="1.5"/>"##
        }
        "pause" => {
            r##"<rect x="6" y="4.5" width="4.5" height="15" rx="1.2" fill="#fff" stroke="none"/><rect x="13.5" y="4.5" width="4.5" height="15" rx="1.2" fill="#fff" stroke="none"/>"##
        }
        "skip-back" => {
            r##"<polygon points="19 19 9.5 12 19 5 19 19" fill="#fff" stroke="#fff" stroke-width="1.5"/><rect x="5" y="5" width="2.5" height="14" rx="1" fill="#fff" stroke="none"/>"##
        }
        "skip-forward" => {
            r##"<polygon points="5 5 14.5 12 5 19 5 5" fill="#fff" stroke="#fff" stroke-width="1.5"/><rect x="16.5" y="5" width="2.5" height="14" rx="1" fill="#fff" stroke="none"/>"##
        }
        "rewind-15" => {
            r##"<path d="M3 12a9 9 0 1 0 3-6.7L3 8" stroke-width="2.1"/><path d="M3 3v5h5" stroke-width="2.1"/>"##
        }
        "forward-15" => {
            r##"<path d="M21 12a9 9 0 1 1-3-6.7L21 8" stroke-width="2.1"/><path d="M21 3v5h-5" stroke-width="2.1"/>"##
        }
        "volume-down" => {
            r##"<polygon points="11 5 6 9 2.5 9 2.5 15 6 15 11 19 11 5" fill="#fff" stroke="#fff" stroke-width="1.4"/><path d="M15.5 8.5a5 5 0 0 1 0 7" stroke-width="2.1"/>"##
        }
        "volume-up" => {
            r##"<polygon points="11 5 6 9 2.5 9 2.5 15 6 15 11 19 11 5" fill="#fff" stroke="#fff" stroke-width="1.4"/><path d="M15.5 8.5a5 5 0 0 1 0 7" stroke-width="2.1"/><path d="M19 5.5a9 9 0 0 1 0 13" stroke-width="2.1"/>"##
        }
        "settings" => {
            r##"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"##
        }
        _ => return None,
    };
    Some(format!("{SVG_OPEN}{body}{SVG_CLOSE}"))
}

fn rasterize(key: &'static str) -> Pixels {
    let Some(source) = svg_source(key) else {
        return Pixels::from_rgba(1, 1, vec![0, 0, 0, 0]);
    };
    let options = SvgRasterOptions::new(ICON_RASTER_SIZE);
    match rune::svg_rgba_with_options(source.as_bytes(), &options) {
        Ok((width, height, rgba)) => Pixels::from_rgba(width, height, rgba),
        Err(err) => {
            eprintln!("runecall: icon '{key}' could not be rasterised: {err}");
            Pixels::from_rgba(1, 1, vec![0, 0, 0, 0])
        }
    }
}

fn cached(key: &'static str) -> Pixels {
    ICON_CACHE.with(|cache| {
        if let Some(pixels) = cache.borrow().get(key) {
            return pixels.clone();
        }
        let pixels = rasterize(key);
        cache.borrow_mut().insert(key, pixels.clone());
        pixels
    })
}

/// Outline icon tinted for the current active, muted, or focus state.
pub fn icon(key: &'static str, size: f32, color: Color) -> El {
    let pixels = cached(key);
    el().size(size, size).pixels(&pixels).pixels_tint(color)
}
