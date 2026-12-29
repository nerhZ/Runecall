//! Deletion of data owned by the removed built-in Notes feature.

use std::fs;
use std::io;
use std::path::Path;

/// Delete only the legacy Notes paths inside Runecall's data directory.
///
/// Interactive startup calls this after legacy folder migration. Headless runs skip it. Symbolic
/// links and reparse points are unlinked without deleting their targets.
pub fn delete_legacy_notes(data_dir: &Path) -> Vec<String> {
    let mut issues = Vec::new();
    for path in [data_dir.join("notes"), data_dir.join("notes.json")] {
        if let Err(err) = delete_path(&path) {
            issues.push(format!(
                "Could not delete legacy notes path {}: {err}",
                path.display()
            ));
        }
    }
    issues
}

fn delete_path(path: &Path) -> io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    #[cfg(windows)]
    let (is_reparse_point, is_directory_link) = {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        let attributes = metadata.file_attributes();
        (
            attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            attributes & FILE_ATTRIBUTE_DIRECTORY != 0,
        )
    };
    #[cfg(not(windows))]
    let (is_reparse_point, is_directory_link) = (false, false);
    // Never recurse through a link, junction, or other reparse point.
    if metadata.file_type().is_symlink() || is_reparse_point {
        return if is_directory_link {
            fs::remove_dir(path)
        } else {
            fs::remove_file(path)
        };
    }
    if metadata.file_type().is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn deletes_only_legacy_notes_paths() {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("runecall");
        let notes_dir = data_dir.join("notes");
        fs::create_dir_all(notes_dir.join("nested")).unwrap();
        fs::write(notes_dir.join("one.md"), "one").unwrap();
        fs::write(notes_dir.join("nested/two.txt"), "two").unwrap();
        fs::write(data_dir.join("notes.json"), "legacy").unwrap();
        fs::write(data_dir.join("state.json"), "keep").unwrap();
        fs::write(data_dir.join("notes.txt"), "keep").unwrap();

        let vault_dir = temp.path().join("vault");
        fs::create_dir_all(&vault_dir).unwrap();
        fs::write(vault_dir.join("one.md"), "keep").unwrap();

        let issues = delete_legacy_notes(&data_dir);

        assert!(issues.is_empty(), "{issues:?}");
        assert!(!notes_dir.exists());
        assert!(!data_dir.join("notes.json").exists());
        assert_eq!(
            fs::read_to_string(data_dir.join("state.json")).unwrap(),
            "keep"
        );
        assert_eq!(
            fs::read_to_string(data_dir.join("notes.txt")).unwrap(),
            "keep"
        );
        assert_eq!(
            fs::read_to_string(vault_dir.join("one.md")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn missing_notes_are_a_repeatable_noop() {
        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("runecall");
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(data_dir.join("state.json"), "keep").unwrap();

        for _ in 0..2 {
            let issues = delete_legacy_notes(&data_dir);
            assert!(issues.is_empty(), "{issues:?}");
        }

        assert_eq!(
            fs::read_to_string(data_dir.join("state.json")).unwrap(),
            "keep"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_unlinked_without_deleting_targets() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let data_dir = temp.path().join("runecall");
        fs::create_dir_all(&data_dir).unwrap();
        let external_dir = temp.path().join("external-dir");
        fs::create_dir_all(&external_dir).unwrap();
        fs::write(external_dir.join("keep.md"), "keep").unwrap();
        let external_file = temp.path().join("external.txt");
        fs::write(&external_file, "keep").unwrap();
        symlink(&external_dir, data_dir.join("notes")).unwrap();
        symlink(&external_file, data_dir.join("notes.json")).unwrap();

        let issues = delete_legacy_notes(&data_dir);

        assert!(issues.is_empty(), "{issues:?}");
        assert!(fs::symlink_metadata(data_dir.join("notes")).is_err());
        assert!(fs::symlink_metadata(data_dir.join("notes.json")).is_err());
        assert_eq!(
            fs::read_to_string(external_dir.join("keep.md")).unwrap(),
            "keep"
        );
        assert_eq!(fs::read_to_string(external_file).unwrap(), "keep");
    }
}
