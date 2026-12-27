//! Linux local OCR backed by `tesseract`.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::platform::png_util::encode_png;

pub const MAX_OCR_CHARS: usize = 16_000;

/// Distro-neutral install hint shared by OCR and Text from Screen errors.
pub const TESSERACT_INSTALL_HINT: &str = "`tesseract` with English language data (Arch: `tesseract` + `tesseract-data-eng`; Debian/Ubuntu: `tesseract-ocr` + `tesseract-ocr-eng`; Fedora: `tesseract` + `tesseract-langpack-eng`)";

fn run_tesseract(png_bytes: &[u8]) -> Result<String, String> {
    if !super::command_exists("tesseract") {
        return Err(format!(
            "Text recognition requires {TESSERACT_INSTALL_HINT}"
        ));
    }
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "--psm", "6"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Could not start tesseract: {err}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(png_bytes)
            .map_err(|err| format!("Could not send image to tesseract: {err}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|err| format!("tesseract failed: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("tesseract error: {}", stderr.trim()));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let capped: String = text.chars().take(MAX_OCR_CHARS).collect();
    Ok(capped)
}

pub fn recognize_file(path: &Path) -> Result<String, String> {
    let bytes =
        crate::secure_store::read_bytes_with_format(path, crate::secure_store::LegacyFormat::Png)?
            .ok_or_else(|| format!("Image file missing: {}", path.display()))?;
    recognize_image_bytes(&bytes)
}

pub fn recognize_image_bytes(bytes: &[u8]) -> Result<String, String> {
    run_tesseract(bytes)
}

pub fn recognize_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<String, String> {
    let png = encode_png(width, height, rgba)?;
    run_tesseract(&png)
}
