//! Background file index for the `f ` search keyword.
//!
//! Every enabled local drive (plus configured specific folders) is indexed by default. Scanning
//! is uncapped (every reachable file is kept), skips hidden entries, symlinks, reparse points, and
//! well-known system folders, and never blocks keystrokes (it runs on a worker thread). The index
//! is cached to disk for instant startup and updated incrementally from the filesystem watcher.

mod cache;
mod changes;
mod ignore;
mod paths;
mod ranking;
mod roots;
mod scan;

#[cfg(test)]
pub(crate) use cache::valid_cache_bytes;
pub use cache::{
    encode_cache, load_cache, load_cache_with_legacy, privileged_cache_path, save_cache,
};
pub(crate) use cache::{ensure_cache_replaceable, migrate_cache_if_plaintext};
pub use changes::{
    apply_path_changes, apply_path_changes_to_arc, file_index_keys, file_options_predicate,
    remove_files_under_roots, retain_files_under_roots,
};
pub(crate) use ignore::is_ignore_file_name;
#[cfg(test)]
pub(crate) use ignore::{GITIGNORE_FILE, RUNEIGNORE_FILE};
#[cfg(test)]
pub use paths::dir_read_is_privileged;
pub use paths::{FileScanOptions, merge_file_lists, merge_privileged_scan};
#[cfg(test)]
pub use ranking::file_prefix_len;
pub use ranking::{
    file_query_needle, file_search_rank_for_path, file_search_weight_for_rank,
    has_explicit_file_prefix, has_file_prefix,
};
#[cfg(test)]
pub use ranking::{file_search_rank, file_search_weight};
#[cfg(test)]
pub use roots::configured_roots;
pub use roots::{
    configured_roots_with_drives, default_root_entries, drive_enabled, path_within_roots, same_root,
};
pub use scan::scan_file_roots_with_progress;

#[cfg(test)]
mod tests;
