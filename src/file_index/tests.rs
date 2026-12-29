use super::cache::*;
use super::ignore::*;
use super::paths::*;
use super::ranking::*;
use super::scan::*;
use super::*;
use crate::model::{FileEntry, Settings};
use std::fs;
use std::path::Path;
use std::path::PathBuf;

fn touch(path: &Path) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, "x").unwrap();
}

#[cfg(unix)]
#[test]
fn regression_linux_non_utf8_filenames_are_not_collapsed() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let a = root.join(OsString::from_vec(b"a\xff".to_vec()));
    let b = root.join(OsString::from_vec(b"a\xfe".to_vec()));
    touch(&a);
    touch(&b);
    let scan = scan_file_roots(std::slice::from_ref(&root));
    assert_eq!(scan.files.len(), 2);
}

#[cfg(unix)]
#[test]
fn regression_linux_binary_cache_preserves_non_utf8_roots_and_excludes() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(OsString::from_vec(b"root-\xff".to_vec()));
    let alias = dir.path().join("root-\u{fffd}");
    let excluded = root.join(OsString::from_vec(b"skip-\xfe".to_vec()));
    let keep = root.join("keep.txt");
    let secret = excluded.join("secret.txt");
    touch(&keep);
    touch(&secret);
    let options = FileScanOptions {
        include_system: false,
        excludes: vec![excluded],
    };
    let files = vec![
        FileEntry::from_path(keep.clone()),
        FileEntry::from_path(secret),
    ];
    let bytes = encode_binary_cache(std::slice::from_ref(&root), &options, &files).unwrap();
    let loaded = decode_binary_cache(&bytes, std::slice::from_ref(&root), &options).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].path, keep);
    assert!(decode_binary_cache(&bytes, std::slice::from_ref(&alias), &options).is_none());
}

#[cfg(unix)]
#[test]
fn regression_linux_binary_cache_preserves_non_utf8_paths() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let path = root.join(OsString::from_vec(b"a\xff".to_vec()));
    touch(&path);
    let options = FileScanOptions::default();
    let entry = FileEntry::from_path(path.clone());
    let bytes = encode_binary_cache(std::slice::from_ref(&root), &options, &[entry]).unwrap();
    let loaded = decode_binary_cache(&bytes, &[root], &options).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].path, path);
}

#[test]
fn regression_linux_binary_cache_applies_excludes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let excluded = root.join("skip");
    let keep = root.join("keep.txt");
    let secret = excluded.join("secret.txt");
    let options = FileScanOptions {
        include_system: false,
        excludes: vec![excluded],
    };
    let files = vec![FileEntry::from_path(keep), FileEntry::from_path(secret)];
    let bytes = encode_binary_cache(std::slice::from_ref(&root), &options, &files).unwrap();
    let loaded = decode_binary_cache(&bytes, &[root], &options).unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(loaded.iter().all(|entry| entry.name != "secret.txt"));
}

#[cfg(unix)]
#[test]
fn regression_linux_colon_relative_path_is_contained_by_dot_root() {
    assert!(path_within_roots(
        Path::new("a:b/file"),
        &[PathBuf::from(".")]
    ));
}

#[cfg(unix)]
#[test]
fn regression_linux_merge_deduplicates_normalized_paths() {
    let a = FileEntry::from_path(PathBuf::from("/tmp/root/./a.txt"));
    let b = FileEntry::from_path(PathBuf::from("/tmp/root/a.txt"));
    assert_eq!(merge_file_lists(vec![a], &[b]).len(), 1);
}

#[cfg(windows)]
#[test]
fn regression_windows_drive_relative_parent_paths_are_not_collapsed() {
    let a = FileEntry::from_path(PathBuf::from(r"C:..\outside.txt"));
    let b = FileEntry::from_path(PathBuf::from(r"C:outside.txt"));
    assert_ne!(normalized_path_key(&a.path), normalized_path_key(&b.path));
    assert_eq!(merge_file_lists(vec![a], &[b]).len(), 2);

    // Parent traversal is still clamped at an actual rooted drive path.
    assert_eq!(
        normalized_path_key(Path::new(r"C:\..\outside.txt")),
        normalized_path_key(Path::new(r"C:\outside.txt"))
    );
}

#[test]
fn scans_nested_files_and_skips_hidden_and_system_folders() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    touch(&root.join("notes.txt"));
    touch(&root.join("src/main.rs"));
    touch(&root.join(".hidden/secret.txt"));
    touch(&root.join(".dotfile"));
    touch(&root.join(".git/config"));
    touch(&root.join("$RECYCLE.BIN/junk.bin"));
    touch(&root.join("deep/a/b/c/d/e/f/g/h/i/too-deep.txt"));
    let scan = scan_file_roots(std::slice::from_ref(&root));
    let names: Vec<&str> = scan.files.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"notes.txt"));
    assert!(names.contains(&"main.rs"));
    assert!(
        !names
            .iter()
            .any(|n| *n == "secret.txt" || *n == "config" || *n == "junk.bin")
    );
    assert!(
        names.contains(&"too-deep.txt"),
        "every depth is indexed: {names:?}"
    );
    // Sorted by normalized path (the cache can front-code neighbouring paths).
    let keys: Vec<&str> = scan.files.iter().map(|f| f.search.as_str()).collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
}

#[test]
fn missing_or_file_roots_are_reported_without_panicking() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("plain.txt");
    fs::write(&file, "x").unwrap();
    let scan = scan_file_roots(&[dir.path().join("missing"), file]);
    assert!(scan.files.is_empty());
    assert_eq!(scan.issues.len(), 2);
    assert!(scan.issues[0].contains("File search"));
}

#[test]
fn file_relevance_ranking_prioritizes_images_docs_and_code_over_blobs() {
    assert_eq!(file_search_rank("photo.png"), 0);
    assert_eq!(file_search_rank("report-notes.txt"), 1);
    assert_eq!(file_search_rank("main.rs"), 2);
    assert_eq!(file_search_rank("song.mp3"), 3);
    assert_eq!(file_search_rank("README"), 1);
    assert_eq!(file_search_rank("mystery.xyz"), 4);
    assert!(file_search_rank("0000000000A5A0E.bin") > file_search_rank("mystery.xyz"));
    assert!(file_search_rank("0000000000A5A0E.bin") > file_search_rank("main.rs"));
    assert!(file_search_rank("#e089c5.txt") > file_search_rank("report-notes.txt"));
    assert!(
        file_search_weight("photo.png") > file_search_weight("0000000000A5A0E.bin"),
        "useful files get a stronger broad-query multiplier"
    );
}

#[test]
fn file_prefix_detection_and_needle() {
    assert_eq!(file_prefix_len("f "), Some(2));
    assert_eq!(file_prefix_len("f report"), Some(2));
    assert_eq!(file_prefix_len("F REPORT"), Some(2));
    assert_eq!(file_prefix_len("file report"), None);
    assert_eq!(file_prefix_len("file"), None);
    assert_eq!(file_prefix_len("find"), None);
    assert_eq!(file_prefix_len("report"), None);
    assert_eq!(file_query_needle("f  report").unwrap(), "report");
    assert_eq!(file_query_needle("f src/main").unwrap(), "src/main");
    assert_eq!(file_query_needle("f ").unwrap(), "");
    assert_eq!(file_query_needle("file src/main"), None);
    assert!(!has_explicit_file_prefix("f"));
    assert!(!has_explicit_file_prefix("f "));
    assert!(!has_explicit_file_prefix("file "));
    assert!(has_explicit_file_prefix("f report"));
    assert!(!has_explicit_file_prefix("file report"));
    assert!(has_file_prefix("f "));
    assert!(!has_file_prefix("file "));
    assert!(!has_file_prefix("f"));
    assert!(!has_file_prefix("file"));
}

#[test]
fn configured_roots_cover_enabled_drives_and_specific_folders() {
    let custom = PathBuf::from("C:/definitely/custom-root");
    let default_settings = Settings::default();
    let defaults = configured_roots(&default_settings);
    assert!(!default_settings.file_search_index_drives);
    assert!(default_settings.file_search_disabled_drives.is_empty());
    assert!(default_settings.file_search_specific_folders);
    for default in default_root_entries() {
        assert!(
            defaults.iter().any(|root| same_root(root, &default.path)),
            "missing default root {}",
            default.path.display()
        );
    }
    for system in crate::platform::system_index_roots() {
        assert!(
            !defaults.iter().any(|root| same_root(root, &system)),
            "whole-drive indexing is off by default: {}",
            system.display()
        );
    }
    assert!(
        !defaults.iter().any(|root| same_root(root, &custom)),
        "custom folders are empty by default"
    );
    if !default_root_entries().is_empty() {
        assert!(
            same_root(&defaults[0], &default_root_entries()[0].path),
            "standard user folders are seeded first for scan priority"
        );
    }

    let all_drives_on = Settings {
        file_search_index_drives: true,
        file_search_specific_folders: false,
        ..Settings::default()
    };
    let drive_roots = configured_roots(&all_drives_on);
    for system in crate::platform::system_index_roots() {
        if !system.is_dir() {
            continue;
        }
        assert!(
            drive_roots.iter().any(|root| same_root(root, &system)),
            "missing system root {}",
            system.display()
        );
    }

    let all_drives: Vec<String> = crate::platform::system_index_roots()
        .into_iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();
    let specific = Settings {
        file_search_index_drives: false,
        file_search_disabled_drives: all_drives.clone(),
        file_search_specific_folders: true,
        file_search_roots: vec![
            " C:/definitely/custom-root ".into(),
            "C:/definitely/custom-root/".into(),
            String::new(),
        ],
        ..Settings::default()
    };
    let roots = configured_roots(&specific);
    for default in default_root_entries() {
        assert!(
            roots.iter().any(|root| same_root(root, &default.path)),
            "missing default root {}",
            default.path.display()
        );
    }
    assert_eq!(
        roots.iter().filter(|root| same_root(root, &custom)).count(),
        1,
        "duplicate and trailing-slash custom roots are folded: {roots:?}"
    );
    for system in crate::platform::system_index_roots() {
        assert!(
            !roots.iter().any(|root| same_root(root, &system)),
            "disabled drives stay off when only specific folders are enabled"
        );
    }

    let none = Settings {
        file_search_index_drives: false,
        file_search_disabled_drives: all_drives.clone(),
        file_search_specific_folders: false,
        ..Settings::default()
    };
    assert!(configured_roots(&none).is_empty());

    if let Some(first) = crate::platform::system_index_roots().first() {
        let one_enabled = Settings {
            file_search_index_drives: true,
            file_search_specific_folders: false,
            file_search_disabled_drives: all_drives
                .iter()
                .filter(|root| !same_root(Path::new(root), first))
                .cloned()
                .collect(),
            ..Settings::default()
        };
        assert!(drive_enabled(&one_enabled, first));
        let roots = configured_roots(&one_enabled);
        assert!(roots.iter().any(|root| same_root(root, first)));
        for system in crate::platform::system_index_roots().iter().skip(1) {
            assert!(!roots.iter().any(|root| same_root(root, system)));
        }
        assert!(!drive_enabled(&specific, first));
    }

    let disabled = Settings {
        file_search: false,
        file_search_specific_folders: false,
        file_search_roots: vec![custom.to_string_lossy().into_owned()],
        ..Settings::default()
    };
    assert!(configured_roots(&disabled).is_empty());
}

#[test]
fn disabled_owning_drive_drops_default_folders_but_other_drives_remain() {
    let Some(default) = default_root_entries().first() else {
        return;
    };
    let Some(owner_drive) = crate::platform::system_index_roots()
        .into_iter()
        .find(|drive| path_within_roots(&default.path, std::slice::from_ref(drive)))
    else {
        return;
    };
    let other = tempfile::tempdir().unwrap();
    let settings = Settings {
        file_search_index_drives: true,
        file_search_specific_folders: false,
        file_search_disabled_drives: vec![owner_drive.to_string_lossy().into_owned()],
        ..Settings::default()
    };
    let roots = configured_roots_with_drives(
        &settings,
        &[owner_drive.clone(), other.path().to_path_buf()],
    );
    assert!(
        !roots.iter().any(|root| same_root(root, &default.path)),
        "default folder on a disabled drive must not be seeded"
    );
    assert!(roots.iter().any(|root| same_root(root, other.path())));
}

#[cfg(unix)]
#[test]
fn unix_single_letter_root_examples_normalize_consistently() {
    assert_eq!(
        normalized_path_key(Path::new("/a/")),
        normalized_path_key(Path::new("/a"))
    );
    assert_eq!(
        normalized_path_key(Path::new("/")),
        normalized_path_key(Path::new("/"))
    );
}

#[test]
fn removal_prefix_matches_unix_root_descendants() {
    let prefixes = vec!["\\".to_owned()];
    assert!(removal_prefixes_match(
        "\\home\\alice\\notes.txt",
        &prefixes
    ));
    assert!(removal_prefixes_match("\\", &prefixes));
    assert!(!removal_prefixes_match("x", &prefixes));
}

#[test]
fn path_aware_ranking_demotes_app_game_and_cache_assets() {
    let user_doc = file_search_rank_for_path(r"c:\users\me\documents\text.md", "text.md");
    let user_img = file_search_rank_for_path(r"c:\users\me\pictures\text.png", "text.png");
    let cache_named_doc =
        file_search_rank_for_path(r"c:\users\me\documents\cache-design.md", "cache-design.md");
    let mc_tex = file_search_rank_for_path(
        r"c:\users\me\curseforge\minecraft\instances\aof7\kubejs\assets\heracles\textures\gui\text.png",
        "text.png",
    );
    let obs_asset = file_search_rank_for_path(
        r"c:\program files\obs-studio\data\obs-studio\themes\text.png",
        "text.png",
    );
    let flutter_sdk = file_search_rank_for_path(
        r"c:\flutter\bin\cache\dart-sdk\bin\resources\text.png",
        "text.png",
    );
    let tabletop_sim = file_search_rank_for_path(
        r"c:\users\me\documents\my games\tabletop simulator\mods\images\card.png",
        "card.png",
    );
    assert_eq!(user_doc, 0);
    assert_eq!(user_img, 0);
    assert_eq!(
        cache_named_doc, 0,
        "filename containing 'cache' must not trigger noise path penalty"
    );
    assert!(mc_tex >= 8, "mc_tex rank {mc_tex}");
    assert!(obs_asset >= 8, "obs_asset rank {obs_asset}");
    assert!(flutter_sdk >= 8, "flutter_sdk rank {flutter_sdk}");
    assert!(tabletop_sim >= 8, "tabletop_sim rank {tabletop_sim}");
    assert!(file_search_weight_for_rank(user_doc) > file_search_weight_for_rank(mc_tex) * 5.0);
}

#[test]
fn virtual_mount_names_only_skip_at_filesystem_root() {
    assert!(skipped_dir_path(
        Path::new("C:/root/WindowsApps"),
        "WindowsApps",
        false
    ));
    assert!(skipped_dir_path(
        Path::new("C:/root/WindowsApps"),
        "WindowsApps",
        true
    ));
    assert!(skipped_dir_path(Path::new("C:/Windows"), "Windows", false));
    assert!(!skipped_dir_path(Path::new("C:/Windows"), "Windows", true));
    assert!(skipped_dir_path(
        Path::new("C:/Program Files"),
        "Program Files",
        false
    ));
    assert!(!skipped_dir_path(
        Path::new("C:/Users/me/Projects/windows"),
        "windows",
        false
    ));
    assert!(skipped_dir_path(
        Path::new("C:/Users/me/app/node_modules"),
        "node_modules",
        false
    ));
    assert!(!skipped_dir_path(
        Path::new("C:/Users/me/app/node_modules"),
        "node_modules",
        true
    ));
    #[cfg(not(windows))]
    {
        assert!(skipped_dir_path(Path::new("/proc"), "proc", false));
        assert!(skipped_dir_path(Path::new("/dev"), "dev", false));
        assert!(!skipped_dir_path(
            Path::new("/home/alice/dev"),
            "dev",
            false
        ));
        assert!(!skipped_dir_path(
            Path::new("/home/alice/Projects/run"),
            "run",
            false
        ));
        assert!(skipped_dir_path(Path::new("/usr"), "usr", false));
        assert!(!skipped_dir_path(Path::new("/usr"), "usr", true));

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        touch(&root.join("dev/project/main.rs"));
        touch(&root.join("Projects/run/app.py"));
        let scan = scan_file_roots(std::slice::from_ref(&root));
        let names: Vec<&str> = scan.files.iter().map(|file| file.name.as_str()).collect();
        assert!(names.contains(&"main.rs"), "{names:?}");
        assert!(names.contains(&"app.py"), "{names:?}");
    }
}

#[test]
fn scan_respects_include_system_and_excludes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    touch(&root.join("keep.txt"));
    touch(&root.join("node_modules/pkg/index.js"));
    touch(&root.join("Documents/family.png"));
    touch(&root.join("Documents/My Games/Tabletop Simulator/Mods/Images/card.png"));
    touch(&root.join("ignored/secret.txt"));

    let opts = FileScanOptions {
        include_system: false,
        excludes: vec![root.join("ignored")],
    };
    let scan = scan_file_roots_with_progress(std::slice::from_ref(&root), &opts, None, &mut |_| {});
    let names: Vec<&str> = scan.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.contains(&"keep.txt"), "{names:?}");
    assert!(names.contains(&"family.png"), "{names:?}");
    assert!(!names.contains(&"card.png"), "{names:?}");
    assert!(!names.contains(&"index.js"), "{names:?}");
    assert!(!names.contains(&"secret.txt"), "{names:?}");

    let opts_sys = FileScanOptions {
        include_system: true,
        excludes: vec![root.join("ignored")],
    };
    let scan_sys =
        scan_file_roots_with_progress(std::slice::from_ref(&root), &opts_sys, None, &mut |_| {});
    let names_sys: Vec<&str> = scan_sys.files.iter().map(|f| f.name.as_str()).collect();
    assert!(names_sys.contains(&"keep.txt"));
    assert!(names_sys.contains(&"family.png"));
    assert!(names_sys.contains(&"index.js"));
    assert!(names_sys.contains(&"card.png"));
    assert!(!names_sys.contains(&"secret.txt"));

    let roots = [root.clone()];
    let matches_opts = file_options_predicate(&roots, &opts);
    let matches_opts_sys = file_options_predicate(&roots, &opts_sys);
    assert!(!matches_opts(&root.join("ignored/secret.txt")));
    assert!(matches_opts(&root.join("keep.txt")));
    assert!(matches_opts(&root.join("Documents/family.png")));
    assert!(!matches_opts(&root.join(
        "Documents/My Games/Tabletop Simulator/Mods/Images/card.png"
    )));
    assert!(!matches_opts(&root.join("node_modules/pkg/index.js")));
    assert!(matches_opts_sys(&root.join("node_modules/pkg/index.js")));
    assert!(matches_opts_sys(&root.join(
        "Documents/My Games/Tabletop Simulator/Mods/Images/card.png"
    )));
}

#[test]
fn user_content_prefix_matches_indexed_path_separators() {
    let path = if cfg!(windows) {
        Path::new("C:/Users/Me/Documents")
    } else {
        Path::new("/home/Me/Documents")
    };
    let prefix = rank_dir_prefix(path);
    let indexed = crate::model::normalized_lower_path_text(&path.join("reports/quarterly.pdf"));
    assert!(
        indexed.starts_with(&prefix),
        "prefix {prefix:?} should match {indexed:?}"
    );
}

#[test]
fn privileged_route_filtering_and_file_merging_are_deduplicated() {
    let mut routes = Vec::new();
    push_privileged_route(&mut routes, Path::new("C:/root/a"));
    push_privileged_route(&mut routes, Path::new("C:/root/a/sub"));
    assert_eq!(routes, vec![PathBuf::from("C:/root/a")]);
    push_privileged_route(&mut routes, Path::new("C:/root"));
    assert_eq!(routes, vec![PathBuf::from("C:/root")]);

    assert!(dir_read_is_privileged(&std::io::Error::from(
        std::io::ErrorKind::PermissionDenied
    )));
    assert!(!dir_read_is_privileged(&std::io::Error::from(
        std::io::ErrorKind::NotFound
    )));

    let a = FileEntry::from_path(PathBuf::from("C:/root/a.txt"));
    let b = FileEntry::from_path(PathBuf::from("C:/root/b.txt"));
    let merged = merge_file_lists(vec![a.clone(), b.clone()], &[a.clone(), b.clone()]);
    assert_eq!(merged, vec![a.clone(), b.clone()]);
    let c = FileEntry::from_path(PathBuf::from("C:/root/c.txt"));
    let merged = merge_file_lists(vec![c.clone(), a.clone()], std::slice::from_ref(&b));
    assert_eq!(
        merged,
        vec![a.clone(), b.clone(), c.clone()],
        "unsorted inputs still sort and deduplicate"
    );
    let merged = merge_file_lists(vec![a.clone(), b.clone()], std::slice::from_ref(&c));
    assert_eq!(merged, vec![a.clone(), b.clone(), c]);
    assert_eq!(
        privileged_cache_path(Path::new("C:/data/file-index.json")),
        PathBuf::from("C:/data/file-index-privileged.json")
    );
}

#[test]
fn privileged_scan_result_rebases_on_latest_normal_cache() {
    let roots = vec![PathBuf::from("C:/root")];
    let route = PathBuf::from("C:/root/protected");
    let old_privileged = FileEntry::from_path(route.join("old.txt"));
    let new_privileged = FileEntry::from_path(route.join("new.txt"));
    let normal = FileEntry::from_path(PathBuf::from("C:/root/normal.txt"));
    let watcher_added = FileEntry::from_path(PathBuf::from("C:/root/watcher.txt"));
    let (_, merged_privileged, added) = merge_privileged_scan(
        &[],
        std::slice::from_ref(&old_privileged),
        std::slice::from_ref(&route),
        &roots,
        vec![new_privileged.clone()],
    );
    assert_eq!(added, 1);
    assert_eq!(merged_privileged, vec![new_privileged.clone()]);
    let (_, rescanned, readded) = merge_privileged_scan(
        &[],
        std::slice::from_ref(&old_privileged),
        std::slice::from_ref(&route),
        &roots,
        vec![old_privileged.clone()],
    );
    assert_eq!(readded, 0, "re-scanning the same paths adds nothing new");
    assert_eq!(rescanned, vec![old_privileged.clone()]);
    let merged = merge_file_lists(
        vec![watcher_added.clone(), normal.clone()],
        &merged_privileged,
    );
    assert!(
        merged.contains(&watcher_added),
        "watcher additions made during the elevated scan are preserved"
    );
    assert!(merged.contains(&normal));
    assert!(merged.contains(&new_privileged));
    assert!(!merged.contains(&old_privileged));
}

#[test]
fn cache_roundtrips_and_rejects_mismatched_roots_versions_and_corruption() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file-index.json");
    let roots = vec![dir.path().to_path_buf()];
    let file = dir.path().join("notes.txt");
    touch(&file);
    let files = vec![FileEntry::from_path_with_meta(
        file.clone(),
        None,
        1_700_000_123,
    )];
    let options = FileScanOptions::default();
    save_cache(&path, &roots, &options, &files).unwrap();

    let loaded = load_cache(&path, &roots, &options).expect("matching cache");
    assert_eq!(loaded, files);
    assert_eq!(loaded[0].modified, 1_700_000_123);
    assert!(load_cache(&path, &[dir.path().join("other")], &options).is_none());
    let with_sys = FileScanOptions {
        include_system: true,
        excludes: Vec::new(),
    };
    assert!(
        load_cache(&path, &roots, &with_sys).is_none(),
        "include_system mismatch invalidates cache"
    );
    let with_excl = FileScanOptions {
        include_system: false,
        excludes: vec![dir.path().join("skip")],
    };
    assert!(
        load_cache(&path, &roots, &with_excl).is_none(),
        "excludes mismatch invalidates cache"
    );
    let encrypted = fs::read(&path).unwrap();
    assert!(crate::secure_store::is_encrypted(&encrypted));

    let plain = crate::secure_store::read_bytes(&path).unwrap().unwrap();
    assert!(
        plain.starts_with(CACHE_MAGIC),
        "cache uses compact binary format"
    );
    let mut future = plain.clone();
    future[CACHE_MAGIC.len() - 1] = b'9';
    crate::secure_store::write_encrypted(&path, &future).unwrap();
    assert!(
        load_cache(&path, &roots, &options).is_none(),
        "future version"
    );

    crate::secure_store::write_encrypted(&path, b"not a cache").unwrap();
    assert!(
        load_cache(&path, &roots, &options).is_none(),
        "corrupt cache"
    );

    // Legacy JSON caches still load once and are upgraded on the next write.
    let legacy_path = dir.path().join("legacy-index.json");
    let legacy = LegacyFileIndexCache {
        version: LEGACY_CACHE_VERSION,
        roots: roots
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect(),
        files: vec![file.to_string_lossy().into_owned()],
    };
    let legacy_bytes = serde_json::to_vec(&legacy).unwrap();
    crate::secure_store::write_encrypted(&legacy_path, &legacy_bytes).unwrap();
    let (migrated, was_legacy) =
        load_cache_with_legacy(&legacy_path, &roots, &options).expect("legacy cache loads");
    assert!(was_legacy);
    assert_eq!(migrated, vec![FileEntry::from_path(file.clone())]);
    let future_legacy = serde_json::json!({"version": 9, "roots": [], "files": []});
    crate::secure_store::write_encrypted(
        &legacy_path,
        &serde_json::to_vec(&future_legacy).unwrap(),
    )
    .unwrap();
    assert!(load_cache(&legacy_path, &roots, &options).is_none());
}

fn binary_cache_with_paths(
    roots: &[PathBuf],
    options: &FileScanOptions,
    paths: &[PathBuf],
) -> Vec<u8> {
    binary_cache_with_magic(CACHE_MAGIC, roots, options, paths)
}

fn binary_cache_with_magic(
    magic: &[u8; 8],
    roots: &[PathBuf],
    options: &FileScanOptions,
    paths: &[PathBuf],
) -> Vec<u8> {
    let mut out = magic.to_vec();
    push_varint(&mut out, roots.len() as u32);
    for root in roots {
        let raw = cache_path_bytes(root);
        push_varint(&mut out, raw.len() as u32);
        out.extend_from_slice(&raw);
    }
    out.push(u8::from(options.include_system));
    let mut excludes: Vec<Vec<u8>> = options
        .excludes
        .iter()
        .map(|path| cache_path_bytes(path))
        .collect();
    excludes.sort();
    excludes.dedup();
    push_varint(&mut out, excludes.len() as u32);
    for raw in excludes {
        push_varint(&mut out, raw.len() as u32);
        out.extend_from_slice(&raw);
    }
    push_varint(&mut out, paths.len() as u32);
    for path in paths {
        let raw = cache_path_bytes(path);
        push_varint(&mut out, 0); // no prefix compression
        push_varint(&mut out, raw.len() as u32);
        out.extend_from_slice(&raw);
        out.push(0); // rank
        push_varint_u64(&mut out, 1); // modified
    }
    out
}

#[test]
fn regression_cache_rejects_entries_outside_declared_roots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let roots = vec![root.clone()];
    let options = FileScanOptions::default();
    let outside = dir.path().join("outside.txt");
    let binary = binary_cache_with_paths(&roots, &options, &[outside]);
    assert!(!valid_cache_bytes(&binary, &roots, &options));

    let legacy = LegacyFileIndexCache {
        version: LEGACY_CACHE_VERSION,
        roots: vec![root.to_string_lossy().into_owned()],
        files: vec![
            root.join("..")
                .join("outside.txt")
                .to_string_lossy()
                .into_owned(),
        ],
    };
    let legacy = serde_json::to_vec(&legacy).unwrap();
    assert!(!valid_cache_bytes(&legacy, &roots, &options));

    let inside = binary_cache_with_paths(&roots, &options, &[root.join("inside.txt")]);
    assert!(valid_cache_bytes(&inside, &roots, &options));
}

#[test]
fn regression_cache_migration_validates_real_format_and_preserves_damage() {
    let dir = tempfile::tempdir().unwrap();
    let roots = vec![dir.path().to_path_buf()];
    let options = FileScanOptions::default();
    let files = vec![FileEntry::from_path_with_meta(
        dir.path().join("notes.txt"),
        None,
        1_700_000_123,
    )];
    let plain = encode_binary_cache(&roots, &options, &files).unwrap();
    assert!(valid_cache_bytes(&plain, &roots, &options));

    let mut trailing = plain.clone();
    trailing.push(0);
    assert!(!valid_cache_bytes(&trailing, &roots, &options));
    assert!(!valid_cache_bytes(
        &plain[..CACHE_MAGIC.len()],
        &roots,
        &options
    ));
    assert!(!valid_cache_bytes(
        &plain,
        &[dir.path().join("other")],
        &options
    ));
    let with_system = FileScanOptions {
        include_system: true,
        excludes: Vec::new(),
    };
    assert!(!valid_cache_bytes(&plain, &roots, &with_system));

    let path = dir.path().join("cache.json");
    fs::write(&path, &trailing).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(migrate_cache_if_plaintext(&path, &roots, &options).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);

    fs::write(&path, &plain).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(migrate_cache_if_plaintext(&path, &[dir.path().join("other")], &options).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);

    assert!(migrate_cache_if_plaintext(&path, &roots, &options).unwrap());
    assert!(crate::secure_store::is_encrypted(&fs::read(&path).unwrap()));
    assert_eq!(load_cache(&path, &roots, &options).unwrap(), files);
}

#[test]
fn regression_save_cache_preserves_damaged_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let roots = vec![root.clone()];
    let options = FileScanOptions::default();
    let files = vec![FileEntry::from_path_with_meta(
        root.join("inside.txt"),
        None,
        1,
    )];
    let path = dir.path().join("file-index.json");
    save_cache(&path, &roots, &options, &files).unwrap();
    let valid = fs::read(&path).unwrap();
    let mut damaged = valid.clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 0x01;
    assert!(damaged.starts_with(crate::secure_store::MAGIC));
    fs::write(&path, &damaged).unwrap();
    let before = fs::read(&path).unwrap();

    assert!(save_cache(&path, &roots, &options, &files).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);

    // A valid cache with different roots/options is stale, not damaged,
    // and remains replaceable.
    fs::write(&path, &valid).unwrap();
    let other_roots = vec![dir.path().join("other")];
    save_cache(&path, &other_roots, &options, &[]).unwrap();
    assert!(load_cache(&path, &other_roots, &options).is_some());
}

#[test]
fn removal_prefix_lookup_handles_drive_roots_and_boundaries() {
    let mut prefixes = vec![
        r"c:\".to_owned(),
        r"c:\a".to_owned(),
        r"c:\a\b".to_owned(),
        r"d:\x".to_owned(),
    ];
    prefixes.sort();
    prefixes.dedup();
    assert!(removal_prefixes_match(r"c:\other.txt", &prefixes));
    assert!(removal_prefixes_match(r"c:\a\b\c.txt", &prefixes));
    assert!(removal_prefixes_match(r"c:\a", &prefixes));
    assert!(!removal_prefixes_match(r"e:\file.txt", &prefixes));
    assert!(!removal_prefixes_match(r"x:\file.txt", &prefixes));
    // Boundaries: `c:\ab` must not match prefix `c:\a`.
    let only_a = vec![r"c:\a".to_owned()];
    assert!(!removal_prefixes_match(r"c:\ab", &only_a));
    let only_d = vec![r"d:\x".to_owned()];
    assert!(!removal_prefixes_match(r"d:\xy\z.txt", &only_d));
}

#[test]
fn scan_respects_gitignore_and_cachedir_tag() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join(".gitignore"),
        "# comment\ntarget/\n*.log\n!important.log\n",
    )
    .unwrap();
    touch(&root.join("src/main.rs"));
    touch(&root.join("target/debug/app.exe"));
    touch(&root.join("debug.log"));
    touch(&root.join("important.log"));
    touch(&root.join("sdk-cache/CACHEDIR.TAG"));
    touch(&root.join("sdk-cache/blob.dat"));

    let opts = FileScanOptions::default();
    let scan = scan_file_roots_with_progress(std::slice::from_ref(&root), &opts, None, &mut |_| {});
    let names: Vec<&str> = scan.files.iter().map(|f| f.name.as_str()).collect();
    assert!(names.contains(&"main.rs"), "{names:?}");
    assert!(names.contains(&"important.log"), "{names:?}");
    assert!(!names.contains(&"app.exe"), "{names:?}");
    assert!(!names.contains(&"debug.log"), "{names:?}");
    assert!(!names.contains(&"blob.dat"), "{names:?}");
    assert!(scan.files.iter().all(|f| f.modified > 0));

    let opts_sys = FileScanOptions {
        include_system: true,
        excludes: Vec::new(),
    };
    let scan_sys =
        scan_file_roots_with_progress(std::slice::from_ref(&root), &opts_sys, None, &mut |_| {});
    let names_sys: Vec<&str> = scan_sys.files.iter().map(|f| f.name.as_str()).collect();
    assert!(names_sys.contains(&"app.exe"), "{names_sys:?}");
    assert!(names_sys.contains(&"debug.log"), "{names_sys:?}");
    assert!(names_sys.contains(&"blob.dat"), "{names_sys:?}");
}

#[test]
fn watcher_respects_gitignored_ancestors_and_gitignore_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    touch(&root.join("keep.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 1);

    // A created file below an already ignored directory is not added by the watcher.
    let ignored = root.join("target/debug/app.exe");
    touch(&ignored);
    assert!(!apply_path_changes(&mut files, roots, &options, &[ignored]));
    assert!(!files.iter().any(|f| f.name == "app.exe"));

    // Editing .gitignore to ignore an existing directory rescans it and drops its files.
    // (`output` avoids the built-in default exclusions such as `build/`.)
    touch(&root.join("output/out.txt"));
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        &[root.join("output")]
    ));
    assert!(files.iter().any(|f| f.name == "out.txt"));
    let gitignore = root.join(".gitignore");
    fs::write(&gitignore, "target/\noutput/\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&gitignore)
    ));
    assert!(!files.iter().any(|f| f.name == "out.txt"));
    assert!(files.iter().any(|f| f.name == "keep.txt"));

    // Removing the ignore rule brings the file back on the next .gitignore event.
    fs::write(&gitignore, "target/\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        &[gitignore]
    ));
    assert!(files.iter().any(|f| f.name == "out.txt"));
}

/// Populate every remaining non-dot built-in default family at the root and one nested
/// depth, plus user-content and data-format controls that must stay indexed.
fn builtin_default_tree(root: &Path) {
    for base in [root.to_path_buf(), root.join("sub/deep")] {
        touch(&base.join("data/blob.bin"));
        touch(&base.join("docs/guide.txt"));
        touch(&base.join("tests/spec.txt"));
        touch(&base.join("examples/demo.txt"));
        touch(&base.join("notebooks/analysis.txt"));
        touch(&base.join("venv/lib.txt"));
        touch(&base.join("__pycache__/mod.txt"));
        touch(&base.join("pkg.egg-info/meta.txt"));
        touch(&base.join("build/out.txt"));
        touch(&base.join("dist/bundle.txt"));
        for name in [
            "a.parquet",
            "a.csv",
            "a.zip",
            "a.tar.gz",
            "a.mp4",
            "a.png",
            "a.jpg",
            "a.toml",
            "a.yaml",
            "a.yml",
            "a.ini",
            "a.cfg",
            "a.conf",
            "a.config",
            "a.properties",
            "a.env",
            "a.ipynb",
            "a.pyc",
            "a.pyo",
            "a.pyd",
            "a.log",
        ] {
            touch(&base.join(name));
        }
        for name in [
            "keep.txt",
            "main.rs",
            "a.tar.xz",
            "a.py",
            "a.png.txt",
            "settings.json",
            "schema.xml",
            "report.pdf",
            "quarterly.docx",
        ] {
            touch(&base.join(name));
        }
    }
}

fn scan_names(root: &Path, options: &FileScanOptions) -> Vec<String> {
    let roots = [root.to_path_buf()];
    scan_file_roots_with_progress(&roots, options, None, &mut |_| {})
        .files
        .iter()
        .map(|file| file.name.clone())
        .collect()
}

#[test]
fn default_rules_cover_every_required_family() {
    let mut parsed: Vec<(String, bool)> = default_ignore_rules()
        .iter()
        .map(|rule| {
            assert!(
                !rule.negated && !rule.anchored,
                "unexpected default rule {rule:?}"
            );
            (rule.pattern.to_ascii_lowercase(), rule.dir_only)
        })
        .collect();
    parsed.sort();
    let mut expected: Vec<(String, bool)> = [
        ("*.toml", false),
        ("*.yaml", false),
        ("*.yml", false),
        ("*.ini", false),
        ("*.cfg", false),
        ("*.conf", false),
        ("*.config", false),
        ("*.properties", false),
        ("*.env", false),
        (".venv", true),
        ("venv", true),
        ("__pycache__", true),
        ("*.py[cod]", false),
        ("*.egg-info", true),
        ("build", true),
        ("dist", true),
        (".pytest_cache", true),
        (".mypy_cache", true),
        (".ruff_cache", true),
        (".git", true),
        (".github", true),
        (".vscode", true),
        (".idea", true),
        (".ds_store", false),
        ("*.log", false),
    ]
    .iter()
    .map(|(pattern, dir_only)| (pattern.to_string(), *dir_only))
    .collect();
    expected.sort();
    assert_eq!(parsed, expected);
}

#[test]
fn glob_matcher_handles_character_classes() {
    assert!(glob_match("*.py[cod]", "a.pyc"));
    assert!(glob_match("*.py[cod]", "a.pyo"));
    assert!(glob_match("*.py[cod]", "a.pyd"));
    assert!(!glob_match("*.py[cod]", "a.py"));
    assert!(!glob_match("*.py[cod]", "a.pyc.txt"));
    assert!(glob_match("file[0-9].txt", "file7.txt"));
    assert!(!glob_match("file[0-9].txt", "filex.txt"));
    assert!(glob_match("file[!0-9].txt", "filex.txt"));
    assert!(!glob_match("file[!0-9].txt", "file7.txt"));
    assert!(glob_match("file[^0-9].txt", "filex.txt"));
    assert!(glob_match("[]].txt", "].txt"));
    assert!(glob_match("*[ab]", "xab"));
    // Unterminated classes compare the `[` literally.
    assert!(glob_match("a[", "a["));
    assert!(!glob_match("a[", "ab"));
    // Classes never match path separators, mirroring `?`.
    assert!(!glob_match("a[/]b", "a/b"));
}

#[test]
fn glob_matcher_bounds_pathological_class_scans() {
    // Regression: class bytes now charge the step budget, so one pathological rule cannot
    // cost text_len × class_len per match call. Before the bound, the huge class below
    // matched "a" (scanning ~60k bytes per backtrack step); it must now give up promptly.
    let huge = format!("*[{}]", "a".repeat(60_000));
    assert!(!glob_match(&huge, "a"), "over-budget classes never match");
    assert!(!glob_match(&huge, "anything"));
    // Mid-size classes past any realistic size still match within budget.
    let mid = format!("*[{}]", "a".repeat(100));
    assert!(glob_match(&mid, "a"));
    // Realistic classes are unaffected, including under backtracking.
    assert!(glob_match("*[ab]", "xab"));
    assert!(glob_match("file[0-9].txt", "file7.txt"));
    assert!(glob_match("*.py[cod]", "module.pyc"));
    assert!(!glob_match("*.py[cod]", "module.py"));
}

#[test]
fn scan_applies_builtin_defaults_at_any_depth() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    builtin_default_tree(&root);
    let names = scan_names(&root, &FileScanOptions::default());
    for excluded in [
        "lib.txt",
        "mod.txt",
        "meta.txt",
        "out.txt",
        "bundle.txt",
        "a.toml",
        "a.yaml",
        "a.yml",
        "a.ini",
        "a.cfg",
        "a.conf",
        "a.config",
        "a.properties",
        "a.env",
        "a.pyc",
        "a.pyo",
        "a.pyd",
        "a.log",
    ] {
        assert!(
            !names.iter().any(|name| name == excluded),
            "{excluded} was indexed: {names:?}"
        );
    }
    for kept in [
        "blob.bin",
        "guide.txt",
        "spec.txt",
        "demo.txt",
        "analysis.txt",
        "a.parquet",
        "a.csv",
        "a.zip",
        "a.tar.gz",
        "a.mp4",
        "a.png",
        "a.jpg",
        "a.ipynb",
        "keep.txt",
        "main.rs",
        "a.tar.xz",
        "a.py",
        "a.png.txt",
        "settings.json",
        "schema.xml",
        "report.pdf",
        "quarterly.docx",
    ] {
        assert_eq!(
            names.iter().filter(|name| name.as_str() == kept).count(),
            2,
            "{kept} should be indexed at both depths: {names:?}"
        );
    }
}

#[test]
fn builtin_defaults_cover_dot_names_as_rules() {
    // Dot entries are also skipped unconditionally by the scanner, so these defaults are
    // verified directly against the engine rather than end-to-end.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    let stack = default_ignore_stack(&root).expect("default layer");
    for dot_dir in [
        ".git",
        ".github",
        ".vscode",
        ".idea",
        ".venv",
        ".pytest_cache",
        ".mypy_cache",
        ".ruff_cache",
    ] {
        assert!(
            stack.is_ignored(&root.join(dot_dir), true),
            "{dot_dir} directory"
        );
    }
    assert!(stack.is_ignored(&root.join(".DS_Store"), false));
    assert!(!stack.is_ignored(&root.join(".gitignore"), false));
    assert!(!stack.is_ignored(&root.join("keep.txt"), false));
}

#[test]
fn gitignore_negations_override_builtin_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join(".gitignore"), "!keep.toml\n!build/\n").unwrap();
    touch(&root.join("keep.toml"));
    touch(&root.join("other.toml"));
    touch(&root.join("build/notes.txt"));
    touch(&root.join("plain.txt"));
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(has("keep.toml"), "{names:?}");
    assert!(!has("other.toml"), "{names:?}");
    assert!(has("notes.txt"), "{names:?}");
    assert!(has("plain.txt"), "{names:?}");
}

#[test]
fn builtin_default_pruning_limits_file_negations() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("build/keep.txt"));
    // Negating a file inside a default-excluded directory cannot work: the scanner
    // never descends into the pruned directory (the same limitation as git).
    fs::write(root.join(".gitignore"), "!build/keep.txt\n").unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    assert!(!names.iter().any(|name| name == "keep.txt"), "{names:?}");
    // Negating the directory itself re-includes its contents.
    fs::write(root.join(".gitignore"), "!build/\n").unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    assert!(names.iter().any(|name| name == "keep.txt"), "{names:?}");
}

#[test]
fn builtin_default_compound_globs_match_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    for name in ["archive.tar.gz", "module.pyc", "module.pyo", "module.pyd"] {
        touch(&root.join(name));
    }
    for name in [
        "archive.tar.xz",
        "archive.gz",
        "module.py",
        "module.pyc.txt",
    ] {
        touch(&root.join(name));
    }
    let names = scan_names(&root, &FileScanOptions::default());
    for excluded in ["module.pyc", "module.pyo", "module.pyd"] {
        assert!(
            !names.iter().any(|name| name == excluded),
            "{excluded} was indexed: {names:?}"
        );
    }
    for kept in [
        "archive.tar.gz",
        "archive.tar.xz",
        "archive.gz",
        "module.py",
        "module.pyc.txt",
    ] {
        assert!(names.iter().any(|name| name == kept), "{kept}: {names:?}");
    }
}

#[cfg(windows)]
#[test]
fn builtin_defaults_match_case_insensitively_on_windows() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("SETTINGS.TOML"));
    touch(&root.join("PHOTO.PNG"));
    touch(&root.join("DATA/notes.txt"));
    touch(&root.join("Keep.TXT"));
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(!has("SETTINGS.TOML"), "{names:?}");
    assert!(has("PHOTO.PNG"), "{names:?}");
    assert!(has("notes.txt"), "{names:?}");
    assert!(has("Keep.TXT"), "{names:?}");
}

#[cfg(not(windows))]
#[test]
fn builtin_defaults_match_case_sensitively_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("SETTINGS.TOML"));
    touch(&root.join("settings.toml"));
    touch(&root.join("PHOTO.PNG"));
    touch(&root.join("photo.png"));
    touch(&root.join("DATA/notes.txt"));
    touch(&root.join("data/notes.txt"));
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(has("SETTINGS.TOML"), "{names:?}");
    assert!(!has("settings.toml"), "{names:?}");
    assert!(has("PHOTO.PNG"), "{names:?}");
    assert!(has("photo.png"), "{names:?}");
    assert_eq!(
        names
            .iter()
            .filter(|entry| entry.as_str() == "notes.txt")
            .count(),
        2,
        "{names:?}"
    );
}

#[test]
fn include_system_and_privileged_scans_bypass_builtin_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("data/blob.bin"));
    touch(&root.join("build/out.txt"));
    touch(&root.join("venv/lib.txt"));
    touch(&root.join("photo.png"));
    touch(&root.join("debug.log"));
    touch(&root.join("settings.toml"));
    touch(&root.join("keep.txt"));
    for options in [
        FileScanOptions {
            include_system: true,
            excludes: Vec::new(),
        },
        FileScanOptions::privileged(),
    ] {
        let names = scan_names(&root, &options);
        for present in [
            "blob.bin",
            "out.txt",
            "lib.txt",
            "photo.png",
            "debug.log",
            "settings.toml",
            "keep.txt",
        ] {
            assert!(
                names.iter().any(|name| name == present),
                "{present} missing with {options:?}: {names:?}"
            );
        }
    }
    let names = scan_names(&root, &FileScanOptions::default());
    for present in ["blob.bin", "photo.png", "keep.txt"] {
        assert!(names.iter().any(|name| name == present), "{names:?}");
    }
    for excluded in ["out.txt", "lib.txt", "debug.log", "settings.toml"] {
        assert!(!names.iter().any(|name| name == excluded), "{names:?}");
    }
}

#[test]
fn watcher_skips_builtin_default_excluded_creates() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("keep.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 1);

    // Default-excluded file creates are not indexed.
    let config = root.join("settings.toml");
    touch(&config);
    assert!(!apply_path_changes(&mut files, roots, &options, &[config]));
    assert!(!files.iter().any(|file| file.name == "settings.toml"));

    // User images still flow through the same watcher path.
    let photo = root.join("photo.png");
    touch(&photo);
    assert!(apply_path_changes(&mut files, roots, &options, &[photo]));
    assert!(files.iter().any(|file| file.name == "photo.png"));

    // Default-excluded directory creates are not scanned.
    let build = root.join("build");
    touch(&build.join("out.txt"));
    assert!(!apply_path_changes(&mut files, roots, &options, &[build]));
    assert!(!files.iter().any(|file| file.name == "out.txt"));

    // Ordinary creates still flow through.
    touch(&root.join("sub/notes.txt"));
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        &[root.join("sub")]
    ));
    assert!(files.iter().any(|file| file.name == "notes.txt"));
}

#[test]
fn options_predicate_drops_builtin_default_excluded_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let roots = [root.clone()];
    let matches = file_options_predicate(&roots, &FileScanOptions::default());
    assert!(!matches(&root.join("settings.toml")));
    assert!(!matches(&root.join("build/out.txt")));
    assert!(matches(&root.join("photo.png")));
    assert!(matches(&root.join("sub/deep/data/blob.bin")));
    assert!(matches(&root.join("keep.txt")));
    assert!(matches(&root.join("sub/deep/keep.txt")));
    let matches_sys = file_options_predicate(
        &roots,
        &FileScanOptions {
            include_system: true,
            excludes: Vec::new(),
        },
    );
    assert!(matches_sys(&root.join("settings.toml")));
    assert!(matches_sys(&root.join("photo.png")));
    assert!(matches_sys(&root.join("build/out.txt")));
}

#[test]
fn legacy_cache_load_filters_builtin_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    let cache = LegacyFileIndexCache {
        version: LEGACY_CACHE_VERSION,
        roots: vec![root.to_string_lossy().into_owned()],
        files: vec![
            root.join("keep.txt").to_string_lossy().into_owned(),
            root.join("photo.png").to_string_lossy().into_owned(),
            root.join("build/out.txt").to_string_lossy().into_owned(),
            root.join("settings.toml").to_string_lossy().into_owned(),
            root.join("settings.json").to_string_lossy().into_owned(),
        ],
    };
    let cache_path = dir.path().join("legacy.json");
    fs::write(&cache_path, serde_json::to_vec(&cache).unwrap()).unwrap();
    let roots = std::slice::from_ref(&root);
    let loaded = load_cache(&cache_path, roots, &FileScanOptions::default()).expect("legacy loads");
    let names: Vec<&str> = loaded.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["keep.txt", "photo.png", "settings.json"],
        "{names:?}"
    );
    // include_system bypasses the defaults for legacy loads too.
    let loaded_sys =
        load_cache(&cache_path, roots, &FileScanOptions::privileged()).expect("legacy loads");
    assert_eq!(loaded_sys.len(), 5);
}

#[test]
fn stale_cache_magic_never_loads_but_remains_replaceable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    let roots = vec![root.clone()];
    let options = FileScanOptions::default();
    let files = vec![FileEntry::from_path_with_meta(
        root.join("fresh.txt"),
        None,
        1,
    )];

    // Every known previous format is intact but stale. None may load, and both encrypted
    // and plaintext copies must be replaceable.
    for (index, magic) in [b"RNCIDX8\0", b"RNCIDX7\0", b"RNCIDX6\0"]
        .into_iter()
        .enumerate()
    {
        let stale = binary_cache_with_magic(magic, &roots, &options, &[root.join("notes.txt")]);
        assert!(
            valid_cache_format_bytes(&stale),
            "stale cache {index} stays replaceable"
        );
        assert!(
            !valid_cache_bytes(&stale, &roots, &options),
            "stale cache {index} never loads"
        );

        let path = dir.path().join(format!("file-index-{index}.json"));
        crate::secure_store::write_encrypted(&path, &stale).unwrap();
        assert!(load_cache(&path, &roots, &options).is_none());
        save_cache(&path, &roots, &options, &files).unwrap();
        assert_eq!(load_cache(&path, &roots, &options).unwrap(), files);

        let plain_path = dir.path().join(format!("plain-index-{index}.json"));
        fs::write(&plain_path, &stale).unwrap();
        assert!(load_cache(&plain_path, &roots, &options).is_none());
        save_cache(&plain_path, &roots, &options, &files).unwrap();
        assert_eq!(load_cache(&plain_path, &roots, &options).unwrap(), files);
    }
}

#[cfg(unix)]
#[test]
fn builtin_defaults_handle_non_utf8_names() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    // Lossy conversion still exposes the .toml suffix, so the default excludes it.
    let toml = root.join(OsString::from_vec(b"settings\xff.toml".to_vec()));
    let png = root.join(OsString::from_vec(b"photo\xff.png".to_vec()));
    let txt = root.join(OsString::from_vec(b"notes\xff.txt".to_vec()));
    touch(&toml);
    touch(&png);
    touch(&txt);
    let roots = [root.clone()];
    let scan =
        scan_file_roots_with_progress(&roots, &FileScanOptions::default(), None, &mut |_| {});
    // Assert by path: non-UTF8 names yield an empty display name by design.
    assert_eq!(scan.files.len(), 2, "PNG and TXT user content is indexed");
    assert!(scan.files.iter().any(|file| file.path == png));
    assert!(scan.files.iter().any(|file| file.path == txt));
    assert!(!scan.files.iter().any(|file| file.path == toml));
}

#[test]
fn runeignore_applies_at_search_roots_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("root.tmp"));
    touch(&root.join("root.txt"));
    touch(&root.join("sub/nested.bak"));
    touch(&root.join("sub/nested.tmp"));
    touch(&root.join("sub/nested.txt"));
    touch(&root.join("other/outer.bak"));
    touch(&root.join("other/outer.tmp"));
    touch(&root.join("other/outer.txt"));
    fs::write(root.join(RUNEIGNORE_FILE), "*.tmp\n").unwrap();
    // A nested .runeignore must have no effect (approved scope: roots only).
    fs::write(root.join("sub").join(RUNEIGNORE_FILE), "*.bak\n").unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(!has("root.tmp"), "{names:?}");
    assert!(has("root.txt"), "{names:?}");
    // The root .runeignore governs the whole subtree...
    assert!(!has("nested.tmp"), "{names:?}");
    assert!(!has("outer.tmp"), "{names:?}");
    // ...but the nested sub/.runeignore changes nothing.
    assert!(has("nested.bak"), "{names:?}");
    assert!(has("outer.bak"), "{names:?}");
    assert!(has("nested.txt"), "{names:?}");
    assert!(has("outer.txt"), "{names:?}");
}

#[test]
fn root_ignore_edit_rescan_keeps_builtin_defaults() {
    // Regression: rescanning a root (triggered by a root ignore-file edit) used to drop
    // the built-in default layer and re-add default-excluded files.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("keep.txt"));
    touch(&root.join("settings.toml"));
    touch(&root.join("build/out.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 1);

    // Creating a root .runeignore rescans the root; defaults must still apply.
    let runeignore = root.join(RUNEIGNORE_FILE);
    fs::write(&runeignore, "# nothing\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&runeignore)
    ));
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, vec!["keep.txt"], "defaults dropped: {names:?}");

    // Same for a root .gitignore edit.
    let gitignore = root.join(GITIGNORE_FILE);
    fs::write(&gitignore, "# nothing\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&gitignore)
    ));
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, vec!["keep.txt"], "defaults dropped: {names:?}");

    // The corrected index persists: a cache roundtrip keeps defaults excluded.
    let cache_path = dir.path().join("index.json");
    save_cache(&cache_path, roots, &options, &files).unwrap();
    let loaded = load_cache(&cache_path, roots, &options).expect("cache loads");
    let names: Vec<&str> = loaded.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, vec!["keep.txt"], "{names:?}");
}

#[test]
fn watcher_dir_create_on_root_keeps_builtin_defaults() {
    // A dir-create event whose path is a root rescans that root; defaults must hold.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("keep.txt"));
    touch(&root.join("settings.toml"));
    touch(&root.join("build/out.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 1);
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&root)
    ));
    let names: Vec<&str> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, vec!["keep.txt"], "defaults dropped: {names:?}");
}

#[test]
fn watcher_ignores_nested_runeignore_events() {
    // Nested .runeignore files are out of scope, so their events must not change the index.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("keep.txt"));
    touch(&root.join("sub/notes.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 2);

    let nested = root.join("sub").join(RUNEIGNORE_FILE);
    fs::write(&nested, "*.txt\n").unwrap();
    assert!(
        !apply_path_changes(&mut files, roots, &options, std::slice::from_ref(&nested)),
        "nested .runeignore create must not change the index"
    );
    assert_eq!(files.len(), 2);
    fs::remove_file(&nested).unwrap();
    assert!(!apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&nested)
    ));
    assert_eq!(files.len(), 2);

    // The root .runeignore still drives rescans (contrast case).
    let root_runeignore = root.join(RUNEIGNORE_FILE);
    fs::write(&root_runeignore, "*.txt\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&root_runeignore)
    ));
    assert!(files.iter().all(|file| file.name != "notes.txt"));
}

#[test]
fn runeignore_overrides_gitignore_in_the_same_directory() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("keep.txt"));
    touch(&root.join("other.txt"));
    // .runeignore chains above .gitignore, so its negation wins.
    fs::write(root.join(".gitignore"), "*.txt\n").unwrap();
    fs::write(root.join(".runeignore"), "!keep.txt\n").unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(has("keep.txt"), "{names:?}");
    assert!(!has("other.txt"), "{names:?}");
    // Reversing the roles lets .runeignore exclude what .gitignore re-included.
    fs::write(root.join(".gitignore"), "!keep.txt\n").unwrap();
    fs::write(root.join(".runeignore"), "*.txt\n").unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(!has("keep.txt"), "{names:?}");
    assert!(!has("other.txt"), "{names:?}");
}

#[test]
fn runeignore_negates_builtin_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("keep.png"));
    touch(&root.join("other.png"));
    touch(&root.join("keep.toml"));
    touch(&root.join("other.toml"));
    touch(&root.join("settings.json"));
    touch(&root.join("data/notes.txt"));
    touch(&root.join("build/out.txt"));
    fs::write(root.join(".runeignore"), "!keep.toml\n!build/\n").unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(has("keep.png"), "{names:?}");
    assert!(has("other.png"), "{names:?}");
    assert!(has("keep.toml"), "{names:?}");
    assert!(!has("other.toml"), "{names:?}");
    assert!(has("settings.json"), "{names:?}");
    assert!(has("notes.txt"), "{names:?}");
    assert!(has("out.txt"), "{names:?}");
}

#[test]
fn runeignore_supports_full_pattern_syntax() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("notes.txt"));
    touch(&root.join("drop.tmp"));
    touch(&root.join("keep.tmp"));
    touch(&root.join("build.out"));
    touch(&root.join("src/generated.rs"));
    touch(&root.join("src/main.rs"));
    touch(&root.join("cache/a.pyx"));
    touch(&root.join("cache/a.py"));
    fs::write(
        root.join(".runeignore"),
        "# comment\n*.tmp\n!keep.tmp\nbuild.*\n/src/generated.rs\ncache/*.py[xz]\n",
    )
    .unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    let has = |name: &str| names.iter().any(|entry| entry == name);
    assert!(has("notes.txt"), "{names:?}");
    assert!(!has("drop.tmp"), "{names:?}");
    assert!(has("keep.tmp"), "{names:?}");
    assert!(!has("build.out"), "{names:?}");
    assert!(!has("generated.rs"), "{names:?}");
    assert!(has("main.rs"), "{names:?}");
    assert!(!has("a.pyx"), "{names:?}");
    assert!(has("a.py"), "{names:?}");
}

#[test]
fn runeignore_size_cap_is_enforced() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("notes.txt"));
    // Over the 64 KiB cap the file is skipped entirely, like oversized .gitignore files.
    let mut contents = String::from("# padding\n");
    while contents.len() <= MAX_IGNORE_FILE_BYTES as usize {
        contents.push_str("# padding padding padding\n");
    }
    contents.push_str("*.txt\n");
    fs::write(root.join(".runeignore"), contents).unwrap();
    let names = scan_names(&root, &FileScanOptions::default());
    assert!(names.iter().any(|entry| entry == "notes.txt"), "{names:?}");
}

#[test]
fn watcher_rescans_on_runeignore_create_edit_and_delete() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(&root).unwrap();
    touch(&root.join("notes.txt"));
    touch(&root.join("keep.rs"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 2);

    // Creating a .runeignore that excludes *.txt drops the file on the next event.
    let runeignore = root.join(".runeignore");
    fs::write(&runeignore, "*.txt\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&runeignore)
    ));
    assert!(!files.iter().any(|file| file.name == "notes.txt"));
    assert!(files.iter().any(|file| file.name == "keep.rs"));

    // Editing the file to drop the rule brings the file back.
    fs::write(&runeignore, "# no rules\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&runeignore)
    ));
    assert!(files.iter().any(|file| file.name == "notes.txt"));

    // Deleting the file also restores the default view.
    fs::write(&runeignore, "*.txt\n").unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&runeignore)
    ));
    assert!(!files.iter().any(|file| file.name == "notes.txt"));
    fs::remove_file(&runeignore).unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&runeignore)
    ));
    assert!(files.iter().any(|file| file.name == "notes.txt"));
}

#[test]
fn apply_path_changes_refreshes_existing_file_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let file = root.join("notes.txt");
    touch(&file);
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = vec![FileEntry::from_path_with_meta(file.clone(), None, 123)];
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&file)
    ));
    assert_eq!(files.len(), 1);
    assert!(
        files[0].modified > 123,
        "modified was {}",
        files[0].modified
    );
}

#[test]
fn glob_matcher_handles_wildcards() {
    assert!(glob_match("*.log", "app.log"));
    assert!(!glob_match("*.log", "dir/app.log"));
    assert!(glob_match("src/**/*.rs", "src/main.rs"));
    assert!(glob_match("src/**/*.rs", "src/a/b/mod.rs"));
    assert!(glob_match("build?", "build1"));
    assert!(!glob_match("build?", "build/"));
}

#[test]
fn ignore_rule_parsing_covers_comments_negation_dirs_and_anchors() {
    let rules = parse_ignore_rules(
        "# comment\n\ntarget/\n*.log\n!important.log\n/src/generated.rs\n\\#literal\n\\!literal\n",
    );
    assert_eq!(rules.len(), 6);
    assert_eq!(rules[0].pattern, "target");
    assert!(rules[0].dir_only && !rules[0].negated && !rules[0].anchored);
    assert_eq!(rules[1].pattern, "*.log");
    assert!(!rules[1].dir_only && !rules[1].negated && !rules[1].anchored);
    assert_eq!(rules[2].pattern, "important.log");
    assert!(rules[2].negated && !rules[2].dir_only);
    assert_eq!(rules[3].pattern, "src/generated.rs");
    assert!(rules[3].anchored && !rules[3].dir_only);
    // Escaped leading markers keep the engine's existing behavior: the backslash and the
    // marker are both stripped (git would keep the marker). Preserved intentionally here;
    // changing it would alter existing .gitignore behavior.
    assert_eq!(rules[4].pattern, "literal");
    assert!(!rules[4].negated);
    assert_eq!(rules[5].pattern, "literal");
    assert!(!rules[5].negated);
}

#[test]
fn ignore_file_names_are_matched_case_insensitively() {
    assert!(is_ignore_file_name(std::ffi::OsStr::new(".gitignore")));
    assert!(is_ignore_file_name(std::ffi::OsStr::new(".GITIGNORE")));
    assert!(is_ignore_file_name(std::ffi::OsStr::new(".runeignore")));
    assert!(is_ignore_file_name(std::ffi::OsStr::new(".RUNEIGNORE")));
    assert!(!is_ignore_file_name(std::ffi::OsStr::new("gitignore")));
    assert!(!is_ignore_file_name(std::ffi::OsStr::new(".gitignore.txt")));
}

#[test]
fn ignore_stack_reads_gitignore_everywhere_and_runeignore_only_at_roots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    let sub = root.join("sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(root.join(GITIGNORE_FILE), "*.gi\n").unwrap();
    fs::write(root.join(RUNEIGNORE_FILE), "*.ri\n").unwrap();
    fs::write(sub.join(GITIGNORE_FILE), "*.gis\n").unwrap();
    fs::write(sub.join(RUNEIGNORE_FILE), "*.ris\n").unwrap();
    touch(&root.join("a.gi"));
    touch(&root.join("a.ri"));
    touch(&sub.join("b.gis"));
    touch(&sub.join("b.ris"));
    // Unlisted names are never consulted, even when they look similar.
    fs::write(root.join(".gitignore.txt"), "*.txt\n").unwrap();
    touch(&root.join("plain.txt"));

    // Root discovery reads both files, .runeignore chaining above .gitignore.
    let root_stack = IgnoreStack::from_dir(&root, None, true).expect("root layers");
    assert!(root_stack.is_ignored(&root.join("a.gi"), false));
    assert!(root_stack.is_ignored(&root.join("a.ri"), false));
    assert!(!root_stack.is_ignored(&root.join("plain.txt"), false));

    // Non-root discovery reads only .gitignore; a nested .runeignore has no effect.
    let sub_stack = IgnoreStack::from_dir(&sub, Some(root_stack), false).expect("sub layer");
    assert!(sub_stack.is_ignored(&sub.join("b.gis"), false));
    assert!(!sub_stack.is_ignored(&sub.join("b.ris"), false));
    // Rules from the root still apply inside the subtree.
    assert!(sub_stack.is_ignored(&sub.join("a.ri"), false));
}

#[test]
fn apply_path_changes_handles_create_delete_and_rename_incrementally() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    touch(&root.join("keep.txt"));
    touch(&root.join("old.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;
    assert_eq!(files.len(), 2);

    // Create a new file.
    let created = root.join("new.txt");
    touch(&created);
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&created)
    ));
    assert!(files.iter().any(|f| f.name == "new.txt"));

    // Rename old.txt -> renamed.txt (From path gone, To path exists).
    let old = root.join("old.txt");
    let renamed = root.join("renamed.txt");
    fs::rename(&old, &renamed).unwrap();
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        &[old, renamed.clone()]
    ));
    assert!(!files.iter().any(|f| f.name == "old.txt"));
    assert!(files.iter().any(|f| f.name == "renamed.txt"));

    // Delete the renamed file.
    fs::remove_file(&renamed).unwrap();
    assert!(apply_path_changes(&mut files, roots, &options, &[renamed]));
    assert!(!files.iter().any(|f| f.name == "renamed.txt"));
    assert!(files.iter().any(|f| f.name == "keep.txt"));
}

#[test]
fn apply_path_changes_scans_new_folders_and_removes_deleted_folders() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    touch(&root.join("keep.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions::default();
    let mut files = scan_file_roots(roots).files;

    let folder = root.join("project");
    let nested = folder.join("src");
    touch(&nested.join("main.rs"));
    touch(&folder.join(".hidden.txt"));
    // Creating a directory event scans only that subtree.
    assert!(apply_path_changes(
        &mut files,
        roots,
        &options,
        std::slice::from_ref(&folder)
    ));
    assert!(files.iter().any(|f| f.name == "main.rs"));
    assert!(!files.iter().any(|f| f.name == ".hidden.txt"));

    fs::remove_dir_all(&folder).unwrap();
    assert!(apply_path_changes(&mut files, roots, &options, &[folder]));
    assert!(!files.iter().any(|f| f.name == "main.rs"));
    assert!(files.iter().any(|f| f.name == "keep.txt"));
}

#[test]
fn apply_path_changes_ignores_skipped_deep_and_outside_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    touch(&root.join("keep.txt"));
    let roots = std::slice::from_ref(&root);
    let options = FileScanOptions {
        include_system: false,
        excludes: vec![root.join("excluded")],
    };
    let mut files = scan_file_roots(roots).files;

    // Hidden directories and skipped system folder names stay excluded.
    let dot_dir = root.join(".secret");
    touch(&dot_dir.join("hidden.txt"));
    assert!(!apply_path_changes(&mut files, roots, &options, &[dot_dir]));
    assert!(!files.iter().any(|f| f.name == "hidden.txt"));

    let system_dir = root.join("WindowsApps");
    touch(&system_dir.join("app.exe"));
    assert!(!apply_path_changes(
        &mut files,
        roots,
        &options,
        &[system_dir]
    ));
    assert!(!files.iter().any(|f| f.name == "app.exe"));

    let excluded_dir = root.join("excluded");
    touch(&excluded_dir.join("skip.txt"));
    assert!(!apply_path_changes(
        &mut files,
        roots,
        &options,
        &[excluded_dir]
    ));
    assert!(!files.iter().any(|f| f.name == "skip.txt"));

    // Older entries under a now-excluded folder are dropped.
    assert!(files.iter().any(|f| f.name == "keep.txt"));

    // Outside the roots is ignored.
    let outside = dir.path().join("outside.txt");
    touch(&outside);
    assert!(!apply_path_changes(&mut files, roots, &options, &[outside]));

    // Deeply nested folders are still indexed; there is no depth limit.
    let deep_dir = root.join("a/b/c/d/e/f/g/h/i");
    touch(&deep_dir.join("too-deep.txt"));
    assert!(apply_path_changes(&mut files, roots, &options, &[deep_dir]));
    assert!(files.iter().any(|f| f.name == "too-deep.txt"));

    // Dropping a root removes entries that lived under it.
    assert!(retain_files_under_roots(
        &mut files,
        &[dir.path().join("other")]
    ));
    assert!(files.is_empty());
}

#[test]
fn regression_legacy_cache_excludes_and_dotdot_containment() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let excluded = root.join("skip");
    let skip_file = excluded.join("skip.txt");
    let keep_file = root.join("keep.txt");
    let cache = LegacyFileIndexCache {
        version: LEGACY_CACHE_VERSION,
        roots: vec![root.to_string_lossy().into_owned()],
        files: vec![
            skip_file.to_string_lossy().into_owned(),
            keep_file.to_string_lossy().into_owned(),
        ],
    };
    let cache_path = dir.path().join("legacy.json");
    fs::write(&cache_path, serde_json::to_vec(&cache).unwrap()).unwrap();
    let options = FileScanOptions {
        include_system: false,
        excludes: vec![excluded],
    };
    let loaded = load_cache(&cache_path, std::slice::from_ref(&root), &options).unwrap();
    assert!(loaded.iter().all(|entry| entry.name != "skip.txt"));
    assert!(loaded.iter().any(|entry| entry.name == "keep.txt"));
    assert!(!path_within_roots(
        &root.join("..").join("outside.txt"),
        std::slice::from_ref(&root)
    ));
}
