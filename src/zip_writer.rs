//! Minimal streaming ZIP archive writer (deflate, UTF-8 names) for **Compress to ZIP**.
//!
//! Uses only `flate2` and `crc32fast`, writes standard PKZIP local/central records, skips
//! symlinks, and enforces entry and size bounds so a selection cannot exhaust memory or disk.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::DeflateEncoder;

pub const MAX_ZIP_ENTRIES: usize = 2_000;
pub const MAX_ZIP_TOTAL_BYTES: u64 = 512 * 1024 * 1024;
const MAX_ZIP_DEPTH: usize = 64;
const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;

struct Entry {
    name: String,
    is_dir: bool,
    method: u16,
    dos_time: u16,
    dos_date: u16,
    crc: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    local_offset: u32,
}

struct Root {
    path: PathBuf,
    name: String,
    metadata: fs::Metadata,
}

/// Compress the selected files/folders into a new ZIP archive at `dest`.
pub fn compress_paths(paths: &[PathBuf], dest: &Path) -> Result<(), String> {
    if paths.is_empty() {
        return Err("No files or folders selected".to_owned());
    }
    if dest.exists() {
        return Err(format!("{} already exists", dest.display()));
    }
    let mut roots = Vec::with_capacity(paths.len());
    let mut root_names: Vec<String> = Vec::with_capacity(paths.len());
    for path in paths {
        let metadata = fs::symlink_metadata(path)
            .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
        if metadata.file_type().is_symlink() {
            return Err(format!("Cannot archive symbolic link {}", path.display()));
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            return Err(format!("Cannot archive {}", path.display()));
        };
        if name.is_empty() || name == "." || name == ".." {
            return Err(format!("Cannot archive {}", path.display()));
        }
        if root_names.iter().any(|seen| seen == name) {
            return Err(format!("Duplicate archive entry name `{name}`"));
        }
        root_names.push(name.to_owned());
        roots.push(Root {
            path: path.clone(),
            name: name.to_owned(),
            metadata,
        });
    }

    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|err| format!("Could not create {}: {err}", dest.display()))?;
    let mut writer = BufWriter::new(file);
    let mut entries: Vec<Entry> = Vec::new();
    let mut total_bytes = 0u64;
    let result = (|| -> Result<(), String> {
        let dest_canonical = fs::canonicalize(dest)
            .map_err(|err| format!("Could not resolve {}: {err}", dest.display()))?;
        for root in &roots {
            write_path(
                &mut writer,
                &mut entries,
                &root.path,
                &root.name,
                &root.metadata,
                0,
                &mut total_bytes,
                &dest_canonical,
            )?;
        }
        let central_offset = writer
            .stream_position()
            .map_err(|err| format!("Could not write archive: {err}"))?;
        let mut central_size = 0u64;
        for entry in &entries {
            let name_bytes = entry.name.as_bytes();
            let name_len = u16::try_from(name_bytes.len())
                .map_err(|_| "Archive entry name is too long".to_owned())?;
            let mut record = Vec::with_capacity(46 + name_bytes.len());
            push_u32(&mut record, CENTRAL_SIG);
            push_u16(&mut record, 20); // version made by
            push_u16(&mut record, 20); // version needed
            push_u16(&mut record, 0x0800); // UTF-8 names
            push_u16(&mut record, entry.method);
            push_u16(&mut record, entry.dos_time);
            push_u16(&mut record, entry.dos_date);
            push_u32(&mut record, entry.crc);
            push_u32(&mut record, entry.compressed_size);
            push_u32(&mut record, entry.uncompressed_size);
            push_u16(&mut record, name_len);
            push_u16(&mut record, 0); // extra length
            push_u16(&mut record, 0); // comment length
            push_u16(&mut record, 0); // disk number
            push_u16(&mut record, 0); // internal attributes
            push_u32(&mut record, if entry.is_dir { 0x10 } else { 0 });
            push_u32(&mut record, entry.local_offset);
            record.extend_from_slice(name_bytes);
            writer
                .write_all(&record)
                .map_err(|err| format!("Could not write archive: {err}"))?;
            central_size += record.len() as u64;
        }
        let entry_count =
            u16::try_from(entries.len()).map_err(|_| "Too many items to archive".to_owned())?;
        let mut eocd = Vec::with_capacity(22);
        push_u32(&mut eocd, EOCD_SIG);
        push_u16(&mut eocd, 0);
        push_u16(&mut eocd, 0);
        push_u16(&mut eocd, entry_count);
        push_u16(&mut eocd, entry_count);
        push_u32(
            &mut eocd,
            u32::try_from(central_size).map_err(|_| "Archive is too large".to_owned())?,
        );
        push_u32(
            &mut eocd,
            u32::try_from(central_offset).map_err(|_| "Archive is too large".to_owned())?,
        );
        push_u16(&mut eocd, 0);
        writer
            .write_all(&eocd)
            .map_err(|err| format!("Could not write archive: {err}"))?;
        writer
            .flush()
            .map_err(|err| format!("Could not write archive: {err}"))?;
        writer
            .get_ref()
            .sync_all()
            .map_err(|err| format!("Could not write archive: {err}"))?;
        Ok(())
    })();
    if let Err(err) = result {
        drop(writer);
        let _ = fs::remove_file(dest);
        return Err(err);
    }
    Ok(())
}

fn ensure_capacity(entries: &[Entry]) -> Result<(), String> {
    if entries.len() >= MAX_ZIP_ENTRIES {
        return Err(format!(
            "Too many items to archive (limit {MAX_ZIP_ENTRIES} entries)"
        ));
    }
    Ok(())
}

fn check_size(total: &mut u64, len: u64) -> Result<(), String> {
    *total = total.saturating_add(len);
    if *total > MAX_ZIP_TOTAL_BYTES {
        return Err(format!(
            "Selection is too large to archive (limit {} MB)",
            MAX_ZIP_TOTAL_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_path(
    writer: &mut BufWriter<File>,
    entries: &mut Vec<Entry>,
    path: &Path,
    name: &str,
    metadata: &fs::Metadata,
    depth: usize,
    total_bytes: &mut u64,
    skip_path: &Path,
) -> Result<(), String> {
    ensure_capacity(entries)?;
    let (dos_time, dos_date) = dos_datetime(metadata.modified().ok());
    if metadata.is_dir() {
        if depth > MAX_ZIP_DEPTH {
            return Err("Folder nesting is too deep to archive".to_owned());
        }
        let dir_name = format!("{name}/");
        write_entry(
            writer,
            entries,
            &dir_name,
            true,
            0,
            dos_time,
            dos_date,
            0,
            &[],
            0,
        )?;
        let mut children: Vec<(PathBuf, String, fs::Metadata)> = Vec::new();
        let read_dir = fs::read_dir(path)
            .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
        for child in read_dir {
            let child = child.map_err(|err| format!("Could not read {}: {err}", path.display()))?;
            let child_path = child.path();
            if fs::canonicalize(&child_path).ok().as_deref() == Some(skip_path) {
                continue;
            }
            let child_meta = fs::symlink_metadata(&child_path)
                .map_err(|err| format!("Could not read {}: {err}", child_path.display()))?;
            if child_meta.file_type().is_symlink() {
                continue;
            }
            let Some(child_name) = child.file_name().to_str().map(str::to_owned) else {
                return Err(format!(
                    "Cannot archive non-UTF-8 file name in {}",
                    path.display()
                ));
            };
            children.push((child_path, child_name, child_meta));
        }
        children.sort_by(|a, b| {
            a.1.to_lowercase()
                .cmp(&b.1.to_lowercase())
                .then_with(|| a.1.cmp(&b.1))
        });
        for (child_path, child_name, child_meta) in children {
            let child_entry = format!("{name}/{child_name}");
            write_path(
                writer,
                entries,
                &child_path,
                &child_entry,
                &child_meta,
                depth + 1,
                total_bytes,
                skip_path,
            )?;
        }
        Ok(())
    } else if metadata.is_file() {
        check_size(total_bytes, metadata.len())?;
        let mut file =
            File::open(path).map_err(|err| format!("Could not read {}: {err}", path.display()))?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| "Archive entry name is too long".to_owned())?;
        let offset = writer
            .stream_position()
            .map_err(|err| format!("Could not write archive: {err}"))?;
        let offset_u32 = u32::try_from(offset).map_err(|_| "Archive is too large".to_owned())?;
        // Write a placeholder local header, stream deflate data directly to disk, then patch
        // the CRC and sizes in place so a large file never needs a full compressed copy in RAM.
        let mut header = Vec::with_capacity(30 + name_bytes.len());
        push_u32(&mut header, LOCAL_SIG);
        push_u16(&mut header, 20);
        push_u16(&mut header, 0x0800);
        push_u16(&mut header, 8);
        push_u16(&mut header, dos_time);
        push_u16(&mut header, dos_date);
        push_u32(&mut header, 0);
        push_u32(&mut header, 0);
        push_u32(&mut header, 0);
        push_u16(&mut header, name_len);
        push_u16(&mut header, 0);
        header.extend_from_slice(name_bytes);
        writer
            .write_all(&header)
            .map_err(|err| format!("Could not write archive: {err}"))?;
        let data_start = writer
            .stream_position()
            .map_err(|err| format!("Could not write archive: {err}"))?;
        let mut hasher = crc32fast::Hasher::new();
        let mut read_total = 0u64;
        {
            let mut encoder = DeflateEncoder::new(&mut *writer, Compression::default());
            let mut buffer = [0u8; 64 * 1024];
            loop {
                let read = file
                    .read(&mut buffer)
                    .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
                if read == 0 {
                    break;
                }
                read_total = read_total.saturating_add(read as u64);
                hasher.update(&buffer[..read]);
                encoder
                    .write_all(&buffer[..read])
                    .map_err(|err| format!("Could not compress {}: {err}", path.display()))?;
            }
            encoder
                .finish()
                .map_err(|err| format!("Could not compress {}: {err}", path.display()))?;
        }
        let end = writer
            .stream_position()
            .map_err(|err| format!("Could not write archive: {err}"))?;
        let compressed_size = end.saturating_sub(data_start);
        let compressed_u32 = u32::try_from(compressed_size)
            .map_err(|_| format!("File is too large to archive: {name}"))?;
        let uncompressed_u32 = u32::try_from(read_total)
            .map_err(|_| format!("File is too large to archive: {name}"))?;
        let crc = hasher.finalize();
        writer
            .seek(SeekFrom::Start(offset + 14))
            .map_err(|err| format!("Could not write archive: {err}"))?;
        writer
            .write_all(&crc.to_le_bytes())
            .and_then(|_| writer.write_all(&compressed_u32.to_le_bytes()))
            .and_then(|_| writer.write_all(&uncompressed_u32.to_le_bytes()))
            .map_err(|err| format!("Could not write archive: {err}"))?;
        writer
            .seek(SeekFrom::Start(end))
            .map_err(|err| format!("Could not write archive: {err}"))?;
        entries.push(Entry {
            name: name.to_owned(),
            is_dir: false,
            method: 8,
            dos_time,
            dos_date,
            crc,
            compressed_size: compressed_u32,
            uncompressed_size: uncompressed_u32,
            local_offset: offset_u32,
        });
        Ok(())
    } else {
        Err(format!("Cannot archive {}", path.display()))
    }
}

#[allow(clippy::too_many_arguments)]
fn write_entry(
    writer: &mut BufWriter<File>,
    entries: &mut Vec<Entry>,
    name: &str,
    is_dir: bool,
    method: u16,
    dos_time: u16,
    dos_date: u16,
    crc: u32,
    data: &[u8],
    uncompressed_size: u64,
) -> Result<(), String> {
    ensure_capacity(entries)?;
    let name_bytes = name.as_bytes();
    let name_len =
        u16::try_from(name_bytes.len()).map_err(|_| "Archive entry name is too long".to_owned())?;
    let compressed_size =
        u32::try_from(data.len()).map_err(|_| format!("File is too large to archive: {name}"))?;
    let uncompressed_u32 = u32::try_from(uncompressed_size)
        .map_err(|_| format!("File is too large to archive: {name}"))?;
    let offset = u32::try_from(
        writer
            .stream_position()
            .map_err(|err| format!("Could not write archive: {err}"))?,
    )
    .map_err(|_| "Archive is too large".to_owned())?;
    let mut header = Vec::with_capacity(30 + name_bytes.len());
    push_u32(&mut header, LOCAL_SIG);
    push_u16(&mut header, 20);
    push_u16(&mut header, 0x0800);
    push_u16(&mut header, method);
    push_u16(&mut header, dos_time);
    push_u16(&mut header, dos_date);
    push_u32(&mut header, crc);
    push_u32(&mut header, compressed_size);
    push_u32(&mut header, uncompressed_u32);
    push_u16(&mut header, name_len);
    push_u16(&mut header, 0);
    header.extend_from_slice(name_bytes);
    writer
        .write_all(&header)
        .map_err(|err| format!("Could not write archive: {err}"))?;
    writer
        .write_all(data)
        .map_err(|err| format!("Could not write archive: {err}"))?;
    entries.push(Entry {
        name: name.to_owned(),
        is_dir,
        method,
        dos_time,
        dos_date,
        crc,
        compressed_size,
        uncompressed_size: uncompressed_u32,
        local_offset: offset,
    });
    Ok(())
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn dos_datetime(modified: Option<SystemTime>) -> (u16, u16) {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let unix = modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let dt = Local
        .timestamp_opt(unix, 0)
        .single()
        .unwrap_or_else(|| Local.timestamp_opt(0, 0).unwrap());
    let year = dt.year().clamp(1980, 2107);
    let date = (((year - 1980) as u16) << 9) | ((dt.month() as u16) << 5) | (dt.day() as u16);
    let time =
        ((dt.hour() as u16) << 11) | ((dt.minute() as u16) << 5) | ((dt.second() as u16) / 2);
    (time, date)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u16_at(bytes: &[u8], offset: usize) -> u16 {
        u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
    }

    fn u32_at(bytes: &[u8], offset: usize) -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    }

    fn read_local_entries(bytes: &[u8]) -> Vec<(String, Vec<u8>, u32)> {
        let mut out = Vec::new();
        let mut pos = 0usize;
        while pos + 30 <= bytes.len() && u32_at(bytes, pos) == LOCAL_SIG {
            let method = u16_at(bytes, pos + 8);
            let crc = u32_at(bytes, pos + 14);
            let compressed = u32_at(bytes, pos + 18) as usize;
            let name_len = u16_at(bytes, pos + 26) as usize;
            let extra_len = u16_at(bytes, pos + 28) as usize;
            let name_start = pos + 30;
            let data_start = name_start + name_len + extra_len;
            let name =
                String::from_utf8(bytes[name_start..name_start + name_len].to_vec()).unwrap();
            let data = &bytes[data_start..data_start + compressed];
            let content = if name.ends_with('/') {
                Vec::new()
            } else if method == 8 {
                let mut decoder = flate2::read::DeflateDecoder::new(data);
                let mut out = Vec::new();
                decoder.read_to_end(&mut out).unwrap();
                out
            } else {
                data.to_vec()
            };
            out.push((name, content, crc));
            pos = data_start + compressed;
        }
        out
    }

    #[test]
    fn compresses_files_folders_and_empty_directories() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("docs");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::write(src.join("a.txt"), b"hello world\n").unwrap();
        fs::write(src.join("sub").join("b.txt"), b"second file contents").unwrap();
        let zip = dir.path().join("docs.zip");
        compress_paths(std::slice::from_ref(&src), &zip).unwrap();

        let bytes = fs::read(&zip).unwrap();
        assert_eq!(&bytes[0..4], &LOCAL_SIG.to_le_bytes());
        let entries = read_local_entries(&bytes);
        let names: Vec<&str> = entries.iter().map(|(name, _, _)| name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "docs/",
                "docs/a.txt",
                "docs/empty/",
                "docs/sub/",
                "docs/sub/b.txt"
            ]
        );
        let a = &entries[1];
        assert_eq!(a.1, b"hello world\n");
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&a.1);
        assert_eq!(a.2, hasher.finalize());
        assert_eq!(entries[4].1, b"second file contents");
        assert!(
            bytes
                .windows(4)
                .any(|window| window == EOCD_SIG.to_le_bytes())
        );
        assert!(
            bytes
                .windows(4)
                .any(|window| window == CENTRAL_SIG.to_le_bytes())
        );

        // Existing destinations are never overwritten.
        assert!(compress_paths(&[src], &zip).is_err());
    }

    #[test]
    fn compresses_multiple_files_and_rejects_duplicate_names() {
        let dir = tempfile::tempdir().unwrap();
        let one = dir.path().join("one.txt");
        let two = dir.path().join("two.txt");
        fs::write(&one, b"1").unwrap();
        fs::write(&two, b"2").unwrap();
        let zip = dir.path().join("both.zip");
        compress_paths(&[one.clone(), two.clone()], &zip).unwrap();
        let entries = read_local_entries(&fs::read(&zip).unwrap());
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "one.txt");
        assert_eq!(entries[1].0, "two.txt");

        let other = dir.path().join("other");
        fs::create_dir_all(&other).unwrap();
        let duplicate = other.join("one.txt");
        fs::write(&duplicate, b"dup").unwrap();
        let dup_zip = dir.path().join("dup.zip");
        let err = compress_paths(&[one, duplicate], &dup_zip).unwrap_err();
        assert!(err.contains("Duplicate archive entry name"));
        assert!(!dup_zip.exists());
    }

    #[test]
    fn regression_destination_inside_source_is_not_archived() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("a.txt"), b"a").unwrap();
        let zip = src.join("out.zip");
        compress_paths(&[src], &zip).unwrap();
        let entries = read_local_entries(&fs::read(&zip).unwrap());
        assert_eq!(entries.len(), 2);
        assert!(!entries.iter().any(|(name, _, _)| name.ends_with("out.zip")));
    }
}
