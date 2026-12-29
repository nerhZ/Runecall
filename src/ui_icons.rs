//! Crisp outline icons rasterised once from embedded SVG and tinted per state.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{Color, El, ElementShader, Pixels, ShaderSpec, SvgRasterOptions, el};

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
        "repeat" => {
            r##"<path d="m17 2 4 4-4 4" stroke-width="2.1"/><path d="M3 11v-1a4 4 0 0 1 4-4h14" stroke-width="2.1"/><path d="m7 22-4-4 4-4" stroke-width="2.1"/><path d="M21 13v1a4 4 0 0 1-4 4H3" stroke-width="2.1"/>"##
        }
        "repeat-one" => {
            r##"<path d="m17 2 4 4-4 4" stroke-width="2.0"/><path d="M3 11v-1a4 4 0 0 1 4-4h14" stroke-width="2.0"/><path d="m7 22-4-4 4-4" stroke-width="2.0"/><path d="M21 13v1a4 4 0 0 1-4 4H3" stroke-width="2.0"/><path d="M11 10h1v4" stroke-width="2.0"/><path d="M10.5 14h3" stroke-width="1.8"/>"##
        }
        "repeat-off" => {
            r##"<path d="m17 2 4 4-4 4" stroke-width="2.0"/><path d="M11 6h10" stroke-width="2.0"/><path d="M3 11v-1a4 4 0 0 1 1.2-2.9" stroke-width="2.0"/><path d="m7 22-4-4 4-4" stroke-width="2.0"/><path d="M21 13v1a4 4 0 0 1-4 4H3" stroke-width="2.0"/><path d="M2 2 22 22" stroke-width="2.1"/>"##
        }
        "search" => {
            r##"<circle cx="11" cy="11" r="7" stroke-width="2.0"/><path d="m20 20-3.5-3.5" stroke-width="2.0"/>"##
        }
        "refresh" => {
            r##"<path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" stroke-width="2.0"/><path d="M3 3v5h5" stroke-width="2.0"/><path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16" stroke-width="2.0"/><path d="M16 16h5v5" stroke-width="2.0"/>"##
        }
        "plus" => r##"<path d="M12 5v14M5 12h14" stroke-width="2.1"/>"##,
        "trash" => {
            r##"<path d="M3 6h18" stroke-width="2.0"/><path d="M8 6V4a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v2" stroke-width="2.0"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6" stroke-width="2.0"/><path d="M10 11v6M14 11v6" stroke-width="2.0"/>"##
        }
        "check" => r##"<path d="M20 6 9 17l-5-5" stroke-width="2.2"/>"##,
        "x" => r##"<path d="M18 6 6 18M6 6l12 12" stroke-width="2.1"/>"##,
        "external-link" => {
            r##"<path d="M15 3h6v6" stroke-width="2.0"/><path d="M10 14 21 3" stroke-width="2.0"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6" stroke-width="2.0"/>"##
        }
        "heart" => {
            r##"<path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" stroke-width="2.0"/>"##
        }
        "star" => {
            r##"<polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" stroke-width="2.0"/>"##
        }
        "pin" => {
            r##"<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1Z"/>"##
        }
        "download" => {
            r##"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" stroke-width="2.0"/><path d="m7 10 5 5 5-5" stroke-width="2.0"/><path d="M12 15V3" stroke-width="2.0"/>"##
        }
        "upload" => {
            r##"<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" stroke-width="2.0"/><path d="m17 8-5-5-5 5" stroke-width="2.0"/><path d="M12 3v12" stroke-width="2.0"/>"##
        }
        "globe" => {
            r##"<circle cx="12" cy="12" r="9.5" stroke-width="1.9"/><path d="M2.5 12h19" stroke-width="1.8"/><path d="M12 2.5a14.5 14.5 0 0 0 0 19 14.5 14.5 0 0 0 0-19" stroke-width="1.8"/>"##
        }
        "lock" => {
            r##"<rect x="4" y="11" width="16" height="10" rx="2" stroke-width="2.0"/><path d="M8 11V7a4 4 0 0 1 8 0v4" stroke-width="2.0"/>"##
        }
        "shuffle" => {
            r##"<path d="M2 18h1.4c1.3 0 2.5-.6 3.3-1.7l6.1-8.6c.7-1.1 2-1.7 3.3-1.7H22" stroke-width="2.0"/><path d="m18 2 4 4-4 4" stroke-width="2.0"/><path d="M2 6h1.9c1.5 0 2.9.9 3.6 2.2" stroke-width="2.0"/><path d="M22 18h-5.9c-1.3 0-2.6-.7-3.3-1.8l-.5-.8" stroke-width="2.0"/><path d="m18 14 4 4-4 4" stroke-width="2.0"/>"##
        }
        "volume-mute" => {
            r##"<polygon points="11 5 6 9 2.5 9 2.5 15 6 15 11 19 11 5" fill="#fff" stroke="#fff" stroke-width="1.4"/><path d="m22 9-6 6M16 9l6 6" stroke-width="2.1"/>"##
        }
        "music" => {
            r##"<path d="M9 18V5l12-2v13" stroke-width="2.0"/><circle cx="6" cy="18" r="3" stroke-width="2.0"/><circle cx="18" cy="16" r="3" stroke-width="2.0"/>"##
        }
        "runecall-rune" => {
            r##"<path d="M6.5 3.2 L18.5 9.8 L9.8 14.8 L17.2 21.0 L14.6 22.8 L9.2 18.0 L9.2 22.0 L6.5 22.0 Z M9.2 7.8 L9.2 12.1 L13.1 9.8 Z" fill="#fff" stroke="none"/>"##
        }
        "chevron-down" => r##"<path d="m6 9 6 6 6-6" stroke-width="2.0"/>"##,
        "chevron-up" => r##"<path d="m18 15-6-6-6 6" stroke-width="2.0"/>"##,
        "spinner-0" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(0 12 12)"/>"##
        }
        "spinner-1" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(30 12 12)"/>"##
        }
        "spinner-2" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(60 12 12)"/>"##
        }
        "spinner-3" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(90 12 12)"/>"##
        }
        "spinner-4" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(120 12 12)"/>"##
        }
        "spinner-5" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(150 12 12)"/>"##
        }
        "spinner-6" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(180 12 12)"/>"##
        }
        "spinner-7" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(210 12 12)"/>"##
        }
        "spinner-8" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(240 12 12)"/>"##
        }
        "spinner-9" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(270 12 12)"/>"##
        }
        "spinner-10" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(300 12 12)"/>"##
        }
        "spinner-11" => {
            r##"<circle cx="12" cy="12" r="8.5" stroke-width="2.2" opacity="0.22"/><path d="M12 3.5 A8.5 8.5 0 0 1 20.5 12" stroke-width="2.2" transform="rotate(330 12 12)"/>"##
        }
        "weather-sun" => {
            r##"<circle cx="12" cy="12" r="4"/><path d="M12 2v2.2M12 19.8V22M4.9 4.9l1.6 1.6M17.5 17.5l1.6 1.6M2 12h2.2M19.8 12H22M4.9 19.1l1.6-1.6M17.5 6.5l1.6-1.6"/>"##
        }
        "weather-moon" => {
            r##"<path d="M20.2 14.2A8.4 8.4 0 0 1 9.8 3.8 8.5 8.5 0 1 0 20.2 14.2Z"/>"##
        }
        "weather-cloud" => {
            r##"<path d="M7.2 18.5h9.6a4 4 0 0 0 .7-7.9 6 6 0 0 0-11.6 1.5 3.6 3.6 0 0 0 1.3 6.4Z"/>"##
        }
        "weather-partly" => {
            r##"<circle cx="7" cy="7" r="3"/><path d="M7 1.5v2M1.5 7h2M3.1 3.1l1.4 1.4M10.9 3.1l-1.4 1.4M12.5 7h-2M3.1 10.9l1.4-1.4"/><path d="M9.4 20.4h7.2a3 3 0 0 0 .5-5.9 4.5 4.5 0 0 0-8.7 1.1 2.7 2.7 0 0 0 1 4.8Z"/>"##
        }
        "weather-partly-night" => {
            r##"<path d="M11.1 7.1A4.2 4.2 0 0 1 5.9 1.9 4.25 4.25 0 1 0 11.1 7.1Z"/><path d="M9.4 20.4h7.2a3 3 0 0 0 .5-5.9 4.5 4.5 0 0 0-8.7 1.1 2.7 2.7 0 0 0 1 4.8Z"/>"##
        }
        "weather-drizzle" => {
            r##"<path d="M7.2 15.8h9.6a4 4 0 0 0 .7-7.9A6 6 0 0 0 6 9.4a3.6 3.6 0 0 0 1.2 6.4Z"/><path d="M9.2 18.5l-.7 1.8M13.2 18.5l-.7 1.8M17.2 18.5l-.7 1.8"/>"##
        }
        "weather-rain" => {
            r##"<path d="M7.2 15.2h9.6a4 4 0 0 0 .7-7.9A6 6 0 0 0 6 8.8a3.6 3.6 0 0 0 1.2 6.4Z"/><path d="M9 18l-1 2.4M13 18l-1 2.4M17 18l-1 2.4"/>"##
        }
        "weather-snow" => {
            r##"<path d="M7.2 15.2h9.6a4 4 0 0 0 .7-7.9A6 6 0 0 0 6 8.8a3.6 3.6 0 0 0 1.2 6.4Z"/><path d="M9 18.2v2.2M8.1 18.7l1.8 1.2M9.9 18.7l-1.8 1.2M15 18.2v2.2M14.1 18.7l1.8 1.2M15.9 18.7l-1.8 1.2"/>"##
        }
        "weather-fog" => {
            r##"<path d="M7.2 14.2h9.6a4 4 0 0 0 .7-7.9A6 6 0 0 0 6 7.8a3.6 3.6 0 0 0 1.2 6.4Z"/><path d="M5 17.5h14M7 20.2h10"/>"##
        }
        "weather-thunder" => {
            r##"<path d="M7.2 14.8h9.6a4 4 0 0 0 .7-7.9A6 6 0 0 0 6 8.4a3.6 3.6 0 0 0 1.2 6.4Z"/><path d="m12.7 16.2-2.2 3.1h2.3l-1.2 2.5 3.4-3.6h-2.3l1-2Z"/>"##
        }
        "map-pin" => {
            r##"<path d="M12 21s6.5-5.4 6.5-10.5a6.5 6.5 0 1 0-13 0C5.5 15.6 12 21 12 21Z"/><circle cx="12" cy="10.5" r="2.3"/>"##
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

const SPINNER_KEYS: [&str; 12] = [
    "spinner-0",
    "spinner-1",
    "spinner-2",
    "spinner-3",
    "spinner-4",
    "spinner-5",
    "spinner-6",
    "spinner-7",
    "spinner-8",
    "spinner-9",
    "spinner-10",
    "spinner-11",
];

/// WGSL source for the full-refresh-rate GPU loading spinner.
const SPINNER_SHADER: &str = include_str!("spinner.wgsl");

/// Cached content-hashed [`ShaderSpec`] for the loading spinner shader.
pub fn spinner_shader_spec() -> ShaderSpec {
    static SPEC: OnceLock<ShaderSpec> = OnceLock::new();
    SPEC.get_or_init(|| ShaderSpec::new(SPINNER_SHADER)).clone()
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// Crisp loading spinner: native display refresh rate via GPU `ElementShader` when available,
/// falling back to a 12-frame SVG spinner (>=30 FPS ticker) or static ring under reduced motion.
pub fn spinner(phase: u8, reduced_motion: bool, use_gpu: bool, size: f32, color: Color) -> El {
    if !reduced_motion && use_gpu && !rune::is_headless() {
        let shader = ElementShader::new(spinner_shader_spec())
            .clock(true)
            .uniform_f32(linear_to_srgb(color.r))
            .uniform_f32(linear_to_srgb(color.g))
            .uniform_f32(linear_to_srgb(color.b));
        return el()
            .size(size, size)
            .fill(Color::TRANSPARENT)
            .shader(shader);
    }
    let key = if reduced_motion {
        SPINNER_KEYS[0]
    } else {
        SPINNER_KEYS[usize::from(phase) % SPINNER_KEYS.len()]
    };
    icon(key, size, color)
}
