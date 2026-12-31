//! Module E: CSS Colour 4 Parsing, Preview, Conversion & WCAG 2.1 Contrast Checker (local).
//!
//! Pure Rust, zero extra crates. Supports `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`,
//! `rgb()`/`rgba()`, `hsl()`/`hsla()` (comma and modern space/slash syntax),
//! `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, named CSS colour keywords, and `transparent`.

use crate::eval::grammar::{ConversionSpec, alias_prefix_matches};
use crate::eval::{
    EngineContext, EvalHint, EvalModule, EvaluationResult, VisualMetadata, WcagGrade,
};

/// CSS Color Level 4 named colours (alphabetical, including `rebeccapurple`).
const CSS_NAMED_COLORS: &[(&str, [u8; 4])] = &[
    ("aliceblue", [240, 248, 255, 255]),
    ("antiquewhite", [250, 235, 215, 255]),
    ("aqua", [0, 255, 255, 255]),
    ("aquamarine", [127, 255, 212, 255]),
    ("azure", [240, 255, 255, 255]),
    ("beige", [245, 245, 220, 255]),
    ("bisque", [255, 228, 196, 255]),
    ("black", [0, 0, 0, 255]),
    ("blanchedalmond", [255, 235, 205, 255]),
    ("blue", [0, 0, 255, 255]),
    ("blueviolet", [138, 43, 226, 255]),
    ("brown", [165, 42, 42, 255]),
    ("burlywood", [222, 184, 135, 255]),
    ("cadetblue", [95, 158, 160, 255]),
    ("chartreuse", [127, 255, 0, 255]),
    ("chocolate", [210, 105, 30, 255]),
    ("coral", [255, 127, 80, 255]),
    ("cornflowerblue", [100, 149, 237, 255]),
    ("cornsilk", [255, 248, 220, 255]),
    ("crimson", [220, 20, 60, 255]),
    ("cyan", [0, 255, 255, 255]),
    ("darkblue", [0, 0, 139, 255]),
    ("darkcyan", [0, 139, 139, 255]),
    ("darkgoldenrod", [184, 134, 11, 255]),
    ("darkgray", [169, 169, 169, 255]),
    ("darkgreen", [0, 100, 0, 255]),
    ("darkgrey", [169, 169, 169, 255]),
    ("darkkhaki", [189, 183, 107, 255]),
    ("darkmagenta", [139, 0, 139, 255]),
    ("darkolivegreen", [85, 107, 47, 255]),
    ("darkorange", [255, 140, 0, 255]),
    ("darkorchid", [153, 50, 204, 255]),
    ("darkred", [139, 0, 0, 255]),
    ("darksalmon", [233, 150, 122, 255]),
    ("darkseagreen", [143, 188, 143, 255]),
    ("darkslateblue", [72, 61, 139, 255]),
    ("darkslategray", [47, 79, 79, 255]),
    ("darkslategrey", [47, 79, 79, 255]),
    ("darkturquoise", [0, 206, 209, 255]),
    ("darkviolet", [148, 0, 211, 255]),
    ("deeppink", [255, 20, 147, 255]),
    ("deepskyblue", [0, 191, 255, 255]),
    ("dimgray", [105, 105, 105, 255]),
    ("dimgrey", [105, 105, 105, 255]),
    ("dodgerblue", [30, 144, 255, 255]),
    ("firebrick", [178, 34, 34, 255]),
    ("floralwhite", [255, 250, 240, 255]),
    ("forestgreen", [34, 139, 34, 255]),
    ("fuchsia", [255, 0, 255, 255]),
    ("gainsboro", [220, 220, 220, 255]),
    ("ghostwhite", [248, 248, 255, 255]),
    ("gold", [255, 215, 0, 255]),
    ("goldenrod", [218, 165, 32, 255]),
    ("gray", [128, 128, 128, 255]),
    ("green", [0, 128, 0, 255]),
    ("greenyellow", [173, 255, 47, 255]),
    ("grey", [128, 128, 128, 255]),
    ("honeydew", [240, 255, 240, 255]),
    ("hotpink", [255, 105, 180, 255]),
    ("indianred", [205, 92, 92, 255]),
    ("indigo", [75, 0, 130, 255]),
    ("ivory", [255, 255, 240, 255]),
    ("khaki", [240, 230, 140, 255]),
    ("lavender", [230, 230, 250, 255]),
    ("lavenderblush", [255, 240, 245, 255]),
    ("lawngreen", [124, 252, 0, 255]),
    ("lemonchiffon", [255, 250, 205, 255]),
    ("lightblue", [173, 216, 230, 255]),
    ("lightcoral", [240, 128, 128, 255]),
    ("lightcyan", [224, 255, 255, 255]),
    ("lightgoldenrodyellow", [250, 250, 210, 255]),
    ("lightgray", [211, 211, 211, 255]),
    ("lightgreen", [144, 238, 144, 255]),
    ("lightgrey", [211, 211, 211, 255]),
    ("lightpink", [255, 182, 193, 255]),
    ("lightsalmon", [255, 160, 122, 255]),
    ("lightseagreen", [32, 178, 170, 255]),
    ("lightskyblue", [135, 206, 250, 255]),
    ("lightslategray", [119, 136, 153, 255]),
    ("lightslategrey", [119, 136, 153, 255]),
    ("lightsteelblue", [176, 196, 222, 255]),
    ("lightyellow", [255, 255, 224, 255]),
    ("lime", [0, 255, 0, 255]),
    ("limegreen", [50, 205, 50, 255]),
    ("linen", [250, 240, 230, 255]),
    ("magenta", [255, 0, 255, 255]),
    ("maroon", [128, 0, 0, 255]),
    ("mediumaquamarine", [102, 205, 170, 255]),
    ("mediumblue", [0, 0, 205, 255]),
    ("mediumorchid", [186, 85, 211, 255]),
    ("mediumpurple", [147, 112, 219, 255]),
    ("mediumseagreen", [60, 179, 113, 255]),
    ("mediumslateblue", [123, 104, 238, 255]),
    ("mediumspringgreen", [0, 250, 154, 255]),
    ("mediumturquoise", [72, 209, 204, 255]),
    ("mediumvioletred", [199, 21, 133, 255]),
    ("midnightblue", [25, 25, 112, 255]),
    ("mintcream", [245, 255, 250, 255]),
    ("mistyrose", [255, 228, 225, 255]),
    ("moccasin", [255, 228, 181, 255]),
    ("navajowhite", [255, 222, 173, 255]),
    ("navy", [0, 0, 128, 255]),
    ("oldlace", [253, 245, 230, 255]),
    ("olive", [128, 128, 0, 255]),
    ("olivedrab", [107, 142, 35, 255]),
    ("orange", [255, 165, 0, 255]),
    ("orangered", [255, 69, 0, 255]),
    ("orchid", [218, 112, 214, 255]),
    ("palegoldenrod", [238, 232, 170, 255]),
    ("palegreen", [152, 251, 152, 255]),
    ("paleturquoise", [175, 238, 238, 255]),
    ("palevioletred", [219, 112, 147, 255]),
    ("papayawhip", [255, 239, 213, 255]),
    ("peachpuff", [255, 218, 185, 255]),
    ("peru", [205, 133, 63, 255]),
    ("pink", [255, 192, 203, 255]),
    ("plum", [221, 160, 221, 255]),
    ("powderblue", [176, 224, 230, 255]),
    ("purple", [128, 0, 128, 255]),
    ("rebeccapurple", [102, 51, 153, 255]),
    ("red", [255, 0, 0, 255]),
    ("rosybrown", [188, 143, 143, 255]),
    ("royalblue", [65, 105, 225, 255]),
    ("saddlebrown", [139, 69, 19, 255]),
    ("salmon", [250, 128, 114, 255]),
    ("sandybrown", [244, 164, 96, 255]),
    ("seagreen", [46, 139, 87, 255]),
    ("seashell", [255, 245, 238, 255]),
    ("sienna", [160, 82, 45, 255]),
    ("silver", [192, 192, 192, 255]),
    ("skyblue", [135, 206, 235, 255]),
    ("slateblue", [106, 90, 205, 255]),
    ("slategray", [112, 128, 144, 255]),
    ("slategrey", [112, 128, 144, 255]),
    ("snow", [255, 250, 250, 255]),
    ("springgreen", [0, 255, 127, 255]),
    ("steelblue", [70, 130, 180, 255]),
    ("tan", [210, 180, 140, 255]),
    ("teal", [0, 128, 128, 255]),
    ("thistle", [216, 191, 216, 255]),
    ("tomato", [255, 99, 71, 255]),
    ("turquoise", [64, 224, 208, 255]),
    ("violet", [238, 130, 238, 255]),
    ("wheat", [245, 222, 179, 255]),
    ("white", [255, 255, 255, 255]),
    ("whitesmoke", [245, 245, 245, 255]),
    ("yellow", [255, 255, 0, 255]),
    ("yellowgreen", [154, 205, 50, 255]),
];

/// All 148 CSS Color Level 4 named colours as `(canonical lowercase name, sRGBA)`,
/// sorted alphabetically. `transparent` is handled separately by [`parse_named_color`].
pub fn named_colors() -> &'static [(&'static str, [u8; 4])] {
    CSS_NAMED_COLORS
}

/// Normalise a CSS colour keyword into a stack buffer: case-insensitive, ignoring spaces and
/// hyphens so `yellow green` and `yellowgreen` resolve to the same name. Rejects non-ASCII,
/// non-letter characters (other than separators), and inputs longer than the longest CSS color.
fn normalize_color_keyword<'a>(text: &str, buf: &'a mut [u8; 20]) -> Option<&'a str> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut len = 0usize;
    for b in trimmed.bytes() {
        if matches!(b, b' ' | b'\t' | b'-') {
            continue;
        }
        if !b.is_ascii_alphabetic() || len >= buf.len() {
            return None;
        }
        buf[len] = b.to_ascii_lowercase();
        len += 1;
    }
    if len < 3 {
        return None;
    }
    std::str::from_utf8(&buf[..len]).ok()
}

/// Parse a CSS named colour keyword (`purple`, `yellow green`, `rebeccapurple`, `transparent`).
/// Returns the canonical lowercase name and 8-bit sRGBA.
pub fn parse_named_color(text: &str) -> Option<(&'static str, [u8; 4])> {
    let mut buf = [0u8; 20];
    let key = normalize_color_keyword(text, &mut buf)?;
    if key == "transparent" {
        return Some(("transparent", [0, 0, 0, 0]));
    }
    CSS_NAMED_COLORS
        .binary_search_by_key(&key, |&(name, _)| name)
        .ok()
        .map(|idx| CSS_NAMED_COLORS[idx])
}

/// Parse any supported CSS Colour 4 literal into 8-bit sRGBA `[r, g, b, a]`.
pub fn parse_any_color(text: &str) -> Option<[u8; 4]> {
    let trimmed = text.trim();
    if trimmed.starts_with('#') {
        return parse_hex_color(trimmed);
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("rgb(") || lower.starts_with("rgba(") {
        return parse_rgb_literal(trimmed);
    }
    if lower.starts_with("hsl(") || lower.starts_with("hsla(") {
        return parse_hsl_literal(trimmed);
    }
    if lower.starts_with("hwb(") {
        return parse_hwb_literal(trimmed);
    }
    if lower.starts_with("oklab(") {
        return parse_oklab_literal(trimmed);
    }
    if lower.starts_with("oklch(") {
        return parse_oklch_literal(trimmed);
    }
    if lower.starts_with("lab(") {
        return parse_lab_literal(trimmed);
    }
    if lower.starts_with("lch(") {
        return parse_lch_literal(trimmed);
    }
    parse_named_color(trimmed).map(|(_, rgba)| rgba)
}

/// Parse `#rgb`, `#rgba`, `#rrggbb`, or `#rrggbbaa` into `[r, g, b, a]`.
pub fn parse_hex_color(text: &str) -> Option<[u8; 4]> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        3 => Some([
            byte(&hex[0..1])? * 17,
            byte(&hex[1..2])? * 17,
            byte(&hex[2..3])? * 17,
            255,
        ]),
        4 => Some([
            byte(&hex[0..1])? * 17,
            byte(&hex[1..2])? * 17,
            byte(&hex[2..3])? * 17,
            byte(&hex[3..4])? * 17,
        ]),
        6 => Some([byte(&hex[0..2])?, byte(&hex[2..4])?, byte(&hex[4..6])?, 255]),
        8 => Some([
            byte(&hex[0..2])?,
            byte(&hex[2..4])?,
            byte(&hex[4..6])?,
            byte(&hex[6..8])?,
        ]),
        _ => None,
    }
}

/// Split CSS colour function arguments supporting both legacy comma syntax and modern space/slash.
fn split_color_args(inner: &str) -> Option<(&str, &str, &str, Option<&str>)> {
    let s = inner.trim();
    if let Some((rgb_part, alpha_part)) = s.split_once('/') {
        let alpha_part = alpha_part.trim();
        if alpha_part.is_empty() || alpha_part.contains('/') {
            return None;
        }
        let comps: Vec<&str> = if rgb_part.contains(',') {
            let comps: Vec<&str> = rgb_part.split(',').map(str::trim).collect();
            if comps.len() != 3
                || comps
                    .iter()
                    .any(|part| part.is_empty() || part.split_whitespace().count() != 1)
            {
                return None;
            }
            comps
        } else {
            let comps: Vec<&str> = rgb_part.split_whitespace().collect();
            if comps.len() != 3 {
                return None;
            }
            comps
        };
        return Some((comps[0], comps[1], comps[2], Some(alpha_part)));
    }
    let comps: Vec<&str> = if s.contains(',') {
        let comps: Vec<&str> = s.split(',').map(str::trim).collect();
        if comps.iter().any(|part| part.is_empty()) {
            return None;
        }
        comps
    } else {
        s.split_whitespace().collect()
    };
    match comps.as_slice() {
        [a, b, c] => Some((a, b, c, None)),
        [a, b, c, alpha] => Some((a, b, c, Some(alpha))),
        _ => None,
    }
}

fn parse_alpha(s: Option<&str>) -> Option<f64> {
    let Some(raw) = s else {
        return Some(1.0);
    };
    let a = if let Some(p) = raw.strip_suffix('%') {
        p.trim().parse::<f64>().ok()? / 100.0
    } else {
        raw.trim().parse::<f64>().ok()?
    };
    if !a.is_finite() {
        return None;
    }
    Some(a.clamp(0.0, 1.0))
}

fn parse_angle_deg(raw: &str) -> Option<f64> {
    let s = raw.trim().to_ascii_lowercase();
    let deg = if let Some(v) = s.strip_suffix("deg") {
        v.trim().parse::<f64>().ok()?
    } else if let Some(v) = s.strip_suffix("grad") {
        v.trim().parse::<f64>().ok()? * 0.9
    } else if let Some(v) = s.strip_suffix("rad") {
        v.trim().parse::<f64>().ok()?.to_degrees()
    } else if let Some(v) = s.strip_suffix("turn") {
        v.trim().parse::<f64>().ok()? * 360.0
    } else {
        s.parse::<f64>().ok()?
    };
    deg.is_finite().then_some(deg.rem_euclid(360.0))
}

fn parse_pct_or_num(raw: &str, max: f64) -> Option<f64> {
    let s = raw.trim();
    let v = if let Some(p) = s.strip_suffix('%') {
        p.trim().parse::<f64>().ok()? * (max / 100.0)
    } else {
        s.parse::<f64>().ok()?
    };
    v.is_finite().then_some(v)
}

pub fn parse_rgb_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let (r_s, g_s, b_s, a_s) = split_color_args(inner)?;
    let r = parse_pct_or_num(r_s, 255.0)?.clamp(0.0, 255.0).round() as u8;
    let g = parse_pct_or_num(g_s, 255.0)?.clamp(0.0, 255.0).round() as u8;
    let b = parse_pct_or_num(b_s, 255.0)?.clamp(0.0, 255.0).round() as u8;
    let a = (parse_alpha(a_s)? * 255.0).round() as u8;
    Some([r, g, b, a])
}

fn parse_hsl_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower
        .strip_prefix("hsla(")
        .or_else(|| lower.strip_prefix("hsl("))?
        .strip_suffix(')')?;
    let (h_s, s_s, l_s, a_s) = split_color_args(inner)?;
    let h = parse_angle_deg(h_s)?;
    let s = (parse_pct_or_num(s_s, 1.0)?).clamp(0.0, 1.0);
    let l = (parse_pct_or_num(l_s, 1.0)?).clamp(0.0, 1.0);
    let a = (parse_alpha(a_s)? * 255.0).round() as u8;
    let [r, g, b] = hsl_to_rgb(h, s, l);
    Some([r, g, b, a])
}

fn parse_hwb_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower.strip_prefix("hwb(")?.strip_suffix(')')?;
    let (h_s, w_s, b_s, a_s) = split_color_args(inner)?;
    let h = parse_angle_deg(h_s)?;
    let w = (parse_pct_or_num(w_s, 1.0)?).max(0.0);
    let b = (parse_pct_or_num(b_s, 1.0)?).max(0.0);
    let a = (parse_alpha(a_s)? * 255.0).round() as u8;
    if w + b >= 1.0 {
        let gray = (w / (w + b) * 255.0).round() as u8;
        return Some([gray, gray, gray, a]);
    }
    let rgb = hsl_to_rgb(h, 1.0, 0.5);
    let w = w.clamp(0.0, 1.0);
    let b = b.clamp(0.0, 1.0);
    let c = |ch: u8| -> u8 {
        (((f64::from(ch) / 255.0) * (1.0 - w - b) + w).clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Some([c(rgb[0]), c(rgb[1]), c(rgb[2]), a])
}

// ---- sRGB <-> Linear / OKLab / OKLCH / Lab / LCH ---------------------------------------------

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn to_u8(c: f64) -> u8 {
    (linear_to_srgb(c).clamp(0.0, 1.0) * 255.0).round() as u8
}

fn oklab_to_rgba(l: f64, a: f64, b: f64, alpha: f64) -> [u8; 4] {
    let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l - 0.089_484_177_5 * a - 1.291_485_548_0 * b;
    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;
    let r = 4.076_741_662_1 * l3 - 3.307_711_591_3 * m3 + 0.230_969_929_2 * s3;
    let g = -1.268_438_004_6 * l3 + 2.609_757_401_1 * m3 - 0.341_319_396_5 * s3;
    let bl = -0.004_196_086_3 * l3 - 0.703_418_614_7 * m3 + 1.707_614_701_0 * s3;
    [to_u8(r), to_u8(g), to_u8(bl), (alpha * 255.0).round() as u8]
}

fn rgba_to_oklab(rgba: [u8; 4]) -> (f64, f64, f64) {
    let r = srgb_to_linear(f64::from(rgba[0]) / 255.0);
    let g = srgb_to_linear(f64::from(rgba[1]) / 255.0);
    let b = srgb_to_linear(f64::from(rgba[2]) / 255.0);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    (
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    )
}

fn parse_oklab_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower.strip_prefix("oklab(")?.strip_suffix(')')?;
    let (l_s, a_s, b_s, al_s) = split_color_args(inner)?;
    let l = parse_pct_or_num(l_s, 1.0)?.clamp(0.0, 1.0);
    let a = parse_pct_or_num(a_s, 0.4)?;
    let b = parse_pct_or_num(b_s, 0.4)?;
    let alpha = parse_alpha(al_s)?;
    Some(oklab_to_rgba(l, a, b, alpha))
}

fn parse_oklch_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower.strip_prefix("oklch(")?.strip_suffix(')')?;
    let (l_s, c_s, h_s, al_s) = split_color_args(inner)?;
    let l = parse_pct_or_num(l_s, 1.0)?.clamp(0.0, 1.0);
    let c = parse_pct_or_num(c_s, 0.4)?.max(0.0);
    let h = parse_angle_deg(h_s)?.to_radians();
    let alpha = parse_alpha(al_s)?;
    Some(oklab_to_rgba(l, c * h.cos(), c * h.sin(), alpha))
}

fn lab_to_rgba(l: f64, a: f64, b: f64, alpha: f64) -> [u8; 4] {
    // CIE Lab (D50) -> XYZ D50 -> Bradford -> XYZ D65 -> linear sRGB.
    let fy = (l + 16.0) / 116.0;
    let fx = a / 500.0 + fy;
    let fz = fy - b / 200.0;
    let d = 6.0 / 29.0;
    let finv = |t: f64| {
        if t > d {
            t * t * t
        } else {
            3.0 * d * d * (t - 4.0 / 29.0)
        }
    };
    let x50 = 0.964_22 * finv(fx);
    let y50 = finv(fy);
    let z50 = 0.825_21 * finv(fz);
    let x65 = 0.955_576_6 * x50 - 0.023_039_3 * y50 + 0.063_163_6 * z50;
    let y65 = -0.028_289_5 * x50 + 1.009_941_6 * y50 + 0.021_007_7 * z50;
    let z65 = 0.012_298_2 * x50 - 0.020_483_0 * y50 + 1.329_909_8 * z50;
    let r = 3.240_454_2 * x65 - 1.537_138_5 * y65 - 0.498_531_4 * z65;
    let g = -0.969_266_0 * x65 + 1.876_010_8 * y65 + 0.041_556_0 * z65;
    let bl = 0.055_643_4 * x65 - 0.204_025_9 * y65 + 1.057_225_2 * z65;
    [to_u8(r), to_u8(g), to_u8(bl), (alpha * 255.0).round() as u8]
}

fn rgba_to_lab(rgba: [u8; 4]) -> (f64, f64, f64) {
    let r = srgb_to_linear(f64::from(rgba[0]) / 255.0);
    let g = srgb_to_linear(f64::from(rgba[1]) / 255.0);
    let b = srgb_to_linear(f64::from(rgba[2]) / 255.0);
    let x65 = 0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b;
    let y65 = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
    let z65 = 0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b;
    let x50 = 1.047_811_2 * x65 + 0.022_886_6 * y65 - 0.050_127_0 * z65;
    let y50 = 0.029_542_4 * x65 + 0.990_484_4 * y65 - 0.017_049_1 * z65;
    let z50 = -0.009_234_5 * x65 + 0.015_043_6 * y65 + 0.752_131_6 * z65;
    let d = 6.0 / 29.0;
    let f = |t: f64| {
        if t > d * d * d {
            t.cbrt()
        } else {
            t / (3.0 * d * d) + 4.0 / 29.0
        }
    };
    let fx = f(x50 / 0.964_22);
    let fy = f(y50);
    let fz = f(z50 / 0.825_21);
    (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
}

fn parse_lab_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower.strip_prefix("lab(")?.strip_suffix(')')?;
    let (l_s, a_s, b_s, al_s) = split_color_args(inner)?;
    let l = parse_pct_or_num(l_s, 100.0)?.clamp(0.0, 100.0);
    let a = parse_pct_or_num(a_s, 125.0)?;
    let b = parse_pct_or_num(b_s, 125.0)?;
    let alpha = parse_alpha(al_s)?;
    Some(lab_to_rgba(l, a, b, alpha))
}

fn parse_lch_literal(text: &str) -> Option<[u8; 4]> {
    let lower = text.trim().to_ascii_lowercase();
    let inner = lower.strip_prefix("lch(")?.strip_suffix(')')?;
    let (l_s, c_s, h_s, al_s) = split_color_args(inner)?;
    let l = parse_pct_or_num(l_s, 100.0)?.clamp(0.0, 100.0);
    let c = parse_pct_or_num(c_s, 150.0)?.max(0.0);
    let h = parse_angle_deg(h_s)?.to_radians();
    let alpha = parse_alpha(al_s)?;
    Some(lab_to_rgba(l, c * h.cos(), c * h.sin(), alpha))
}

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [u8; 3] {
    let h = (h.rem_euclid(360.0)) / 360.0;
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    [
        (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0).round() as u8,
        (hue_to_rgb(p, q, h) * 255.0).round() as u8,
        (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0).round() as u8,
    ]
}

fn rgb_to_hsl(rgb: [u8; 3]) -> (f64, f64, f64) {
    let r = f64::from(rgb[0]) / 255.0;
    let g = f64::from(rgb[1]) / 255.0;
    let b = f64::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let s = if d == 0.0 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs())
    };
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h.rem_euclid(360.0), s * 100.0, l * 100.0)
}

const COLOR_FORMATS: &str = "hex|rgb|rgba|hsl|hsla|hwb|oklab|oklch|lab|lch";

fn format_alpha_component(alpha: u8) -> String {
    let mut out = format!("{:.4}", f64::from(alpha) / 255.0);
    while out.ends_with('0') {
        out.pop();
    }
    if out.ends_with('.') {
        out.push('0');
    }
    out
}

fn format_color(rgba: [u8; 4], target: &str) -> Option<String> {
    let has_alpha = rgba[3] < 255;
    let a = format_alpha_component(rgba[3]);
    Some(match target {
        "hex" => {
            if has_alpha {
                format!(
                    "#{:02X}{:02X}{:02X}{:02X}",
                    rgba[0], rgba[1], rgba[2], rgba[3]
                )
            } else {
                format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
            }
        }
        "rgb" | "rgba" => {
            if has_alpha {
                format!("rgba({}, {}, {}, {a})", rgba[0], rgba[1], rgba[2])
            } else {
                format!("rgb({}, {}, {})", rgba[0], rgba[1], rgba[2])
            }
        }
        "hsl" | "hsla" => {
            let (h, s, l) = rgb_to_hsl([rgba[0], rgba[1], rgba[2]]);
            if has_alpha {
                format!("hsl({h:.0} {s:.0}% {l:.0}% / {a})")
            } else {
                format!("hsl({h:.0} {s:.0}% {l:.0}%)")
            }
        }
        "hwb" => {
            let (h, _, _) = rgb_to_hsl([rgba[0], rgba[1], rgba[2]]);
            let r = f64::from(rgba[0]) / 255.0;
            let g = f64::from(rgba[1]) / 255.0;
            let b = f64::from(rgba[2]) / 255.0;
            let w = r.min(g).min(b) * 100.0;
            let bl = (1.0 - r.max(g).max(b)) * 100.0;
            if has_alpha {
                format!("hwb({h:.0} {w:.0}% {bl:.0}% / {a})")
            } else {
                format!("hwb({h:.0} {w:.0}% {bl:.0}%)")
            }
        }
        "oklab" => {
            let (l, av, bv) = rgba_to_oklab(rgba);
            if has_alpha {
                format!("oklab({l:.3} {av:.3} {bv:.3} / {a})")
            } else {
                format!("oklab({l:.3} {av:.3} {bv:.3})")
            }
        }
        "oklch" => {
            let (l, av, bv) = rgba_to_oklab(rgba);
            let c = (av * av + bv * bv).sqrt();
            let h = bv.atan2(av).to_degrees().rem_euclid(360.0);
            if has_alpha {
                format!("oklch({l:.3} {c:.3} {h:.1} / {a})")
            } else {
                format!("oklch({l:.3} {c:.3} {h:.1})")
            }
        }
        "lab" => {
            let (l, av, bv) = rgba_to_lab(rgba);
            if has_alpha {
                format!("lab({l:.1}% {av:.1} {bv:.1} / {a})")
            } else {
                format!("lab({l:.1}% {av:.1} {bv:.1})")
            }
        }
        "lch" => {
            let (l, av, bv) = rgba_to_lab(rgba);
            let c = (av * av + bv * bv).sqrt();
            let h = bv.atan2(av).to_degrees().rem_euclid(360.0);
            if has_alpha {
                format!("lch({l:.1}% {c:.1} {h:.1} / {a})")
            } else {
                format!("lch({l:.1}% {c:.1} {h:.1})")
            }
        }
        _ => return None,
    })
}

fn relative_luminance(rgba: [u8; 4]) -> f64 {
    let r = srgb_to_linear(f64::from(rgba[0]) / 255.0);
    let g = srgb_to_linear(f64::from(rgba[1]) / 255.0);
    let b = srgb_to_linear(f64::from(rgba[2]) / 255.0);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn composite_over(fg: [u8; 4], bg: [u8; 4]) -> [u8; 4] {
    let a = f64::from(fg[3]) / 255.0;
    let mix = |f: u8, b: u8| ((f64::from(f) * a) + (f64::from(b) * (1.0 - a))).round() as u8;
    [mix(fg[0], bg[0]), mix(fg[1], bg[1]), mix(fg[2], bg[2]), 255]
}

pub fn wcag_contrast(fg: [u8; 4], bg: [u8; 4]) -> (f64, WcagGrade) {
    let fg_eff = if fg[3] < 255 {
        composite_over(fg, bg)
    } else {
        fg
    };
    let l1 = relative_luminance(fg_eff);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    let ratio = (hi + 0.05) / (lo + 0.05);
    let grade = if ratio >= 7.0 {
        WcagGrade::AAA
    } else if ratio >= 4.5 {
        WcagGrade::AA
    } else if ratio >= 3.0 {
        WcagGrade::AALarge
    } else {
        WcagGrade::Fail
    };
    (ratio, grade)
}

fn split_ci<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let pos = lower.find(needle)?;
    Some((input[..pos].trim(), input[pos + needle.len()..].trim()))
}

pub fn evaluate(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let lower = input.to_ascii_lowercase();

    // 1. WCAG Contrast Checker: `contrast #fff on #12F999`.
    if lower.starts_with("contrast ") {
        let orig_rest = input[9..].trim();
        let (fg_s, bg_s) = split_ci(orig_rest, " on ")
            .or_else(|| split_ci(orig_rest, " vs "))
            .or_else(|| split_ci(orig_rest, " and "))?;
        let fg = parse_any_color(fg_s)?;
        let bg = parse_any_color(bg_s)?;
        let (ratio, grade) = wcag_contrast(fg, bg);
        let ratio_str = format!("{}:1", ctx.locale.format_fixed(ratio, 2));
        let out = format!("{ratio_str} · {}", grade.badge());
        return Some(EvaluationResult::new(
            EvalModule::Color,
            input,
            format!("Contrast {fg_s} on {bg_s}"),
            out,
            ratio_str,
            Some(VisualMetadata::Contrast {
                fg,
                bg,
                ratio,
                grade,
            }),
            Vec::new(),
        ));
    }

    // 2. Explicit conversion: `#ff6363 to oklch`, `rgb(255 99 99 / 50%) to hex`.
    if let Some((left, right)) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))
        && let Some(rgba) = parse_any_color(left)
    {
        let target = right.trim_start_matches('#').to_ascii_lowercase();
        let converted = format_color(rgba, &target)?;
        let hex = format_color(rgba, "hex")?;
        return Some(EvaluationResult::new(
            EvalModule::Color,
            input,
            format!("{left} → {target}"),
            converted.clone(),
            converted,
            Some(VisualMetadata::ColorSwatch {
                rgba,
                hex,
                alts: Vec::new(),
            }),
            Vec::new(),
        ));
    }

    // 3. Standalone colour preview + conversions (`#ff6363`, `oklch(0.7 0.15 20)`, `yellow green`).
    if let Some(rgba) = parse_any_color(input) {
        let hex = format_color(rgba, "hex")?;
        let rgb = format_color(rgba, "rgb")?;
        let hsl = format_color(rgba, "hsl")?;
        let oklch = format_color(rgba, "oklch")?;
        let primary = if input.trim_start().starts_with('#') {
            rgb.clone()
        } else {
            hex.clone()
        };
        let expression = match parse_named_color(input) {
            Some((name, _)) => format!("{name} · {hsl}"),
            None => format!("{hex} · {hsl}"),
        };
        return Some(EvaluationResult::new(
            EvalModule::Color,
            input,
            expression,
            primary.clone(),
            primary,
            Some(VisualMetadata::ColorSwatch {
                rgba,
                hex,
                alts: vec![rgb, hsl, oklch],
            }),
            Vec::new(),
        ));
    }

    None
}

fn color_left_valid(left: &str) -> bool {
    parse_any_color(left).is_some()
}

fn color_target_prefix(raw: &str) -> bool {
    let target = raw.trim_start_matches('#').to_ascii_lowercase();
    if target.chars().count() > 16 || !target.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return false;
    }
    alias_prefix_matches(COLOR_FORMATS, &target)
}

const COLOR_CONVERSION: ConversionSpec = ConversionSpec {
    module: EvalModule::Color,
    key: "color-format",
    placeholder: "<format>",
    subtitle: "Add a colour format, e.g. rgb, hsl, or oklch",
    to_only: false,
    left_valid: color_left_valid,
    target_prefix: color_target_prefix,
};

pub(crate) fn incomplete_with_split(
    split: Option<&crate::eval::IncompleteConversion<'_>>,
) -> Option<EvalHint> {
    COLOR_CONVERSION.hint_from_split(split?)
}

/// Hint while a colour conversion is waiting for its target format (for example `#ff6363 to`).
#[cfg(test)]
pub fn incomplete(input: &str, _ctx: &EngineContext<'_>) -> Option<EvalHint> {
    COLOR_CONVERSION.hint(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::grammar::aliases;
    use crate::eval::{CurrencyRates, EngineConfig, LocaleFormat};

    fn run(q: &str) -> EvaluationResult {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        evaluate(q, &ctx).unwrap()
    }

    #[test]
    fn regression_linux_rejects_empty_rgb_components() {
        assert_eq!(parse_rgb_literal("rgb(255,,0,0)"), None);
        assert_eq!(parse_rgb_literal("rgb(255,0,0,)"), None);
        assert_eq!(parse_rgb_literal("rgb(255,,0,0 / 50%)"), None);
    }

    #[test]
    fn parses_all_css4_formats_and_wcag_contrast() {
        assert_eq!(parse_hex_color("#fff"), Some([255, 255, 255, 255]));
        assert_eq!(parse_hex_color("#ff08"), Some([255, 255, 0, 136]));
        assert_eq!(
            parse_rgb_literal("rgb(255 99 99 / 50%)"),
            Some([255, 99, 99, 128])
        );
        assert!(parse_hsl_literal("hsl(0 100% 69%)").is_some());
        assert!(parse_hwb_literal("hwb(120 0% 0%)").is_some());
        assert!(parse_oklab_literal("oklab(0.7 0.1 0.1)").is_some());
        assert!(parse_oklch_literal("oklch(0.7 0.15 20)").is_some());
        assert!(parse_lab_literal("lab(50% 40 59)").is_some());
        assert!(parse_lch_literal("lch(50% 70 50)").is_some());

        for name in aliases(COLOR_FORMATS) {
            assert!(color_target_prefix(name));
            assert!(format_color([255, 0, 0, 255], name).is_some());
        }

        let c = run("contrast #fff on #000");
        assert!(c.formatted_output.contains("21.00:1"));
        assert!(c.formatted_output.contains("AAA"));

        let fail = run("contrast #fff on #12F999");
        assert!(fail.formatted_output.contains("Fail"));

        assert_eq!(run("#ff6363 to rgb").formatted_output, "rgb(255, 99, 99)");
        assert!(
            run("#ff6363 to oklch")
                .formatted_output
                .starts_with("oklch(")
        );
    }

    #[test]
    fn parses_css_named_colors_and_spacing_variants() {
        assert_eq!(
            parse_named_color("purple"),
            Some(("purple", [128, 0, 128, 255]))
        );
        assert_eq!(
            parse_named_color("Purple"),
            Some(("purple", [128, 0, 128, 255]))
        );

        let yellow_green = [154, 205, 50, 255];
        for input in [
            "yellowgreen",
            "yellow green",
            "Yellow Green",
            "  YELLOW   GREEN  ",
            "yellow-green",
            "yellow\tgreen",
        ] {
            assert_eq!(
                parse_named_color(input),
                Some(("yellowgreen", yellow_green)),
                "{input:?}"
            );
            assert_eq!(parse_any_color(input), Some(yellow_green), "{input:?}");
        }

        assert_eq!(
            parse_named_color("rebeccapurple"),
            Some(("rebeccapurple", [102, 51, 153, 255]))
        );
        assert_eq!(
            parse_named_color("transparent"),
            Some(("transparent", [0, 0, 0, 0]))
        );
        assert_eq!(parse_named_color("notacolor"), None);
        assert_eq!(parse_named_color("red1"), None);
        assert_eq!(parse_named_color("red green"), None);
        assert_eq!(parse_named_color("#fff"), None);
        assert_eq!(parse_named_color(""), None);

        let purple = run("purple");
        assert_eq!(purple.module, EvalModule::Color);
        assert_eq!(purple.formatted_output, "#800080");
        assert_eq!(purple.copy_value, "#800080");
        assert!(purple.normalized_expression.starts_with("purple · hsl("));
        assert!(matches!(
            purple.visual,
            Some(VisualMetadata::ColorSwatch {
                rgba: [128, 0, 128, 255],
                ref hex,
                ..
            }) if hex.as_str() == "#800080"
        ));

        for query in ["yellowgreen", "yellow green"] {
            let yg = run(query);
            assert_eq!(yg.formatted_output, "#9ACD32", "{query:?}");
            assert_eq!(yg.copy_value, "#9ACD32", "{query:?}");
            assert!(
                yg.normalized_expression.starts_with("yellowgreen · hsl("),
                "{query:?}"
            );
            assert!(
                matches!(
                    yg.visual,
                    Some(VisualMetadata::ColorSwatch {
                        rgba: [154, 205, 50, 255],
                        ref hex,
                        ..
                    }) if hex.as_str() == "#9ACD32"
                ),
                "{query:?}"
            );
        }

        assert_eq!(run("purple to rgb").formatted_output, "rgb(128, 0, 128)");
        assert_eq!(run("yellow green to hex").formatted_output, "#9ACD32");
        assert_eq!(
            run("contrast purple on yellowgreen").formatted_output,
            run("contrast #800080 on #9ACD32").formatted_output
        );
    }

    #[test]
    fn css_named_color_table_is_complete_and_unique() {
        assert_eq!(CSS_NAMED_COLORS.len(), 148);
        let mut previous = "";
        for &(name, rgba) in CSS_NAMED_COLORS {
            assert!(name > previous, "table must be sorted and unique at {name}");
            previous = name;
            assert!(name.chars().all(|c| c.is_ascii_lowercase()), "{name}");
            assert_eq!(rgba[3], 255, "{name}");
            assert_eq!(parse_any_color(name), Some(rgba), "{name}");
        }
        assert_eq!(
            CSS_NAMED_COLORS
                .iter()
                .filter(|(name, _)| *name == "yellowgreen")
                .count(),
            1
        );
    }

    #[test]
    fn hints_incomplete_color_conversions() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        let hex = incomplete("#ff6363 to", &ctx).unwrap();
        assert_eq!(hex.module, EvalModule::Color);
        assert_eq!(hex.title, "#ff6363 to <format>");
        assert_eq!(hex.fill, "#ff6363 to ");
        assert_eq!(
            incomplete("purple in", &ctx).unwrap().title,
            "purple in <format>"
        );
        assert_eq!(
            incomplete("#ff6363 to ok", &ctx).unwrap().title,
            "#ff6363 to <format>"
        );
        assert!(incomplete("hello to", &ctx).is_none());
        assert!(incomplete("#ff6363 to extra words", &ctx).is_none());
        for query in [
            "gold to silver",
            "red to green",
            "green to blue",
            "black to white",
            "gold to go",
            "red to london",
        ] {
            assert!(incomplete(query, &ctx).is_none(), "{query}");
        }
    }

    #[test]
    fn regression_grad_angles_and_alpha_roundtrip() {
        assert_eq!(
            parse_any_color("hsl(0grad 100% 50%)"),
            Some([255, 0, 0, 255])
        );
        let hwb = format_color([255, 0, 0, 128], "hwb").unwrap();
        assert_eq!(parse_any_color(&hwb), Some([255, 0, 0, 128]));
        let rgb = format_color([255, 0, 0, 1], "rgb").unwrap();
        assert_eq!(parse_any_color(&rgb), Some([255, 0, 0, 1]));
    }
}
