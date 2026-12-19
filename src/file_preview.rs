//! Bounded, off-thread preview data for selected files and folders.
//!
//! Text files expose a bounded UTF-8 snippet, images expose a shell thumbnail (or decoded PNG
//! pixels), folders expose a bounded entry count, and binary files fall back to metadata only.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, Local};
use rune::Pixels;

pub const MAX_PREVIEW_BYTES: usize = 64 * 1024;
pub const MAX_PREVIEW_CHARS: usize = 24_000;
pub const MAX_FOLDER_ENTRIES: usize = 500;
pub const THUMBNAIL_WIDTH: u32 = 480;
pub const THUMBNAIL_HEIGHT: u32 = 360;

const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "gif", "webp", "tif", "tiff", "ico",
];

#[derive(Clone)]
pub struct FilePreview {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub modified: Option<String>,
    pub content: FilePreviewContent,
}

#[derive(Clone)]
pub enum FilePreviewContent {
    Text {
        text: String,
        truncated: bool,
    },
    Image {
        width: u32,
        height: u32,
        pixels: Option<Pixels>,
    },
    Folder {
        entries: Option<usize>,
        truncated: bool,
    },
    Binary,
    Unavailable(String),
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
}

fn format_modified(time: SystemTime) -> String {
    let dt: DateTime<Local> = time.into();
    dt.format("%Y-%m-%d %H:%M").to_string()
}

fn count_folder_entries(path: &Path) -> (Option<usize>, bool) {
    let Ok(read) = fs::read_dir(path) else {
        return (None, false);
    };
    let mut count = 0usize;
    let mut truncated = false;
    for entry in read.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        if count >= MAX_FOLDER_ENTRIES {
            truncated = true;
            break;
        }
        count += 1;
    }
    (Some(count), truncated)
}

fn read_text_preview(path: &Path) -> Result<Option<(String, bool)>, String> {
    let mut file = fs::File::open(path).map_err(|err| err.to_string())?;
    // Read one byte past the preview cap so an exact-cap file is not falsely marked truncated.
    let mut buf = vec![0u8; MAX_PREVIEW_BYTES + 1];
    let mut len = 0usize;
    loop {
        match file.read(&mut buf[len..]) {
            Ok(0) => break,
            Ok(n) => {
                len += n;
                if len == buf.len() {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    let truncated = len > MAX_PREVIEW_BYTES;
    buf.truncate(len.min(MAX_PREVIEW_BYTES));
    let len = buf.len();
    if buf.is_empty() {
        return Ok(Some((String::new(), false)));
    }
    let sniff = &buf[..len.min(8_192)];
    if sniff.contains(&0) {
        return Ok(None);
    }
    let control = sniff
        .iter()
        .filter(|&&byte| byte < 0x20 && !matches!(byte, b'\n' | b'\r' | b'\t'))
        .count();
    if control > sniff.len() / 20 {
        return Ok(None);
    }
    let mut text = match std::str::from_utf8(&buf) {
        Ok(valid) => valid.to_owned(),
        Err(err) if err.error_len().is_none() => {
            // The byte cap split a multi-byte UTF-8 sequence; drop the incomplete suffix.
            String::from_utf8_lossy(&buf[..err.valid_up_to()]).into_owned()
        }
        Err(_) => String::from_utf8_lossy(&buf).into_owned(),
    };
    let mut truncated = truncated;
    if text.chars().count() > MAX_PREVIEW_CHARS {
        text = text.chars().take(MAX_PREVIEW_CHARS).collect();
        truncated = true;
    }
    Ok(Some((text, truncated)))
}

#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

#[cfg(windows)]
fn windows_preview_block_reason(attributes: u32, is_cloud_reparse: bool) -> Option<&'static str> {
    const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
    const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
    const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    if attributes
        & (FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
    {
        return Some("Cloud-only file - open it to download before previewing");
    }
    // Locally hydrated OneDrive files and Known Folder Move directories still carry
    // FILE_ATTRIBUTE_REPARSE_POINT with a cloud tag; only non-cloud links are blocked.
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && !is_cloud_reparse {
        return Some("Preview unavailable for links or reparse points");
    }
    None
}

fn link_or_cloud_reason(path: &Path, metadata: &fs::Metadata) -> Option<&'static str> {
    if metadata.file_type().is_symlink() {
        return Some("Preview unavailable for symbolic links");
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let attributes = metadata.file_attributes();
        let is_cloud_reparse = attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            && crate::platform::is_cloud_reparse_point(path);
        if let Some(reason) = windows_preview_block_reason(attributes, is_cloud_reparse) {
            return Some(reason);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
    }
    None
}

/// Build a bounded preview snapshot for `path`. Runs on the preview worker thread.
pub fn build_preview(path: &Path) -> FilePreview {
    let name = file_name(path);
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) => {
            return FilePreview {
                path: path.to_path_buf(),
                name,
                size: 0,
                modified: None,
                content: FilePreviewContent::Unavailable(err.to_string()),
            };
        }
    };
    let modified = metadata.modified().ok().map(format_modified);
    if let Some(reason) = link_or_cloud_reason(path, &metadata) {
        return FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Unavailable(reason.to_owned()),
        };
    }
    if !metadata.is_dir() && !metadata.is_file() {
        return FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Unavailable("Not a regular file".to_owned()),
        };
    }
    if metadata.is_dir() {
        let (entries, truncated) = count_folder_entries(path);
        return FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Folder { entries, truncated },
        };
    }
    if metadata.is_file() && is_image_path(path) {
        let image = crate::platform::load_image_thumbnail(path, THUMBNAIL_WIDTH, THUMBNAIL_HEIGHT);
        let (width, height, pixels) = match image {
            Some((width, height, rgba)) => {
                (width, height, Some(Pixels::from_rgba(width, height, rgba)))
            }
            None => (0, 0, None),
        };
        return FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Image {
                width,
                height,
                pixels,
            },
        };
    }
    if metadata.len() == 0 {
        return FilePreview {
            path: path.to_path_buf(),
            name,
            size: 0,
            modified,
            content: FilePreviewContent::Text {
                text: String::new(),
                truncated: false,
            },
        };
    }
    match read_text_preview(path) {
        Ok(Some((text, truncated))) => FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Text { text, truncated },
        },
        Ok(None) => FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Binary,
        },
        Err(err) => FilePreview {
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            modified,
            content: FilePreviewContent::Unavailable(err),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_text_binary_folders_and_missing_paths() {
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("notes.txt");
        fs::write(&text, "line one\nline two\n").unwrap();
        let preview = build_preview(&text);
        assert_eq!(preview.name, "notes.txt");
        assert_eq!(preview.size, 18);
        assert!(matches!(
            preview.content,
            FilePreviewContent::Text { ref text, truncated: false } if text.contains("line two")
        ));

        let binary = dir.path().join("data.bin");
        fs::write(&binary, [0u8, 1, 2, 3]).unwrap();
        assert!(matches!(
            build_preview(&binary).content,
            FilePreviewContent::Binary
        ));

        fs::write(dir.path().join("a.txt"), "a").unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let folder = build_preview(dir.path());
        assert!(matches!(
            folder.content,
            FilePreviewContent::Folder {
                entries: Some(4),
                truncated: false
            }
        ));

        assert!(matches!(
            build_preview(&dir.path().join("missing")).content,
            FilePreviewContent::Unavailable(_)
        ));
    }

    #[cfg(windows)]
    #[test]
    fn previews_png_images_as_pixels() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("pixel.png");
        let rgba = vec![255u8, 0, 0, 255, 0, 255, 0, 128];
        let png = crate::platform::windows::icons::encode_png(2, 1, &rgba).unwrap();
        fs::write(&image, png).unwrap();
        let preview = build_preview(&image);
        assert_eq!(preview.name, "pixel.png");
        assert!(matches!(
            preview.content,
            FilePreviewContent::Image {
                width: 2,
                height: 1,
                pixels: Some(_)
            }
        ));
    }

    #[test]
    fn text_preview_cap_is_exact_and_respects_utf8_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        // Stay under MAX_PREVIEW_CHARS while hitting the exact byte cap (3-byte chars + 1).
        let mut exact_text = "€".repeat((MAX_PREVIEW_BYTES - 1) / 3);
        exact_text.push('a');
        assert_eq!(exact_text.len(), MAX_PREVIEW_BYTES);
        let exact = dir.path().join("exact.txt");
        fs::write(&exact, &exact_text).unwrap();
        let (text, truncated) = read_text_preview(&exact).unwrap().unwrap();
        assert!(!truncated, "exact byte-cap file is not truncated");
        assert_eq!(text.len(), MAX_PREVIEW_BYTES);

        let over = dir.path().join("over.txt");
        fs::write(&over, format!("{exact_text}b")).unwrap();
        let (_, truncated) = read_text_preview(&over).unwrap().unwrap();
        assert!(truncated, "one byte past cap is truncated");

        // A multi-byte character split by the byte cap must not produce U+FFFD.
        let utf8 = dir.path().join("utf8.txt");
        let mut bytes = vec![b'a'; MAX_PREVIEW_BYTES - 1];
        bytes.extend_from_slice("é".as_bytes());
        fs::write(&utf8, bytes).unwrap();
        let preview = build_preview(&utf8);
        match preview.content {
            FilePreviewContent::Text { text, .. } => {
                assert!(
                    !text.contains('\u{FFFD}'),
                    "split UTF-8 leaked replacement char"
                );
            }
            _ => panic!("expected text preview"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn hydrated_cloud_reparse_points_preview_but_links_and_cloud_only_files_do_not() {
        const REPARSE: u32 = 0x0400;
        const OFFLINE: u32 = 0x1000;
        const RECALL_OPEN: u32 = 0x0004_0000;
        assert_eq!(windows_preview_block_reason(0, false), None);
        assert_eq!(windows_preview_block_reason(REPARSE, true), None);
        assert!(windows_preview_block_reason(REPARSE, false).is_some());
        assert!(windows_preview_block_reason(REPARSE | OFFLINE, true).is_some());
        assert!(windows_preview_block_reason(RECALL_OPEN, true).is_some());
    }
}
