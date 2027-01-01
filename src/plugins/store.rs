use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, Weak};

use runecall_plugin_proto::manifest::{PluginManifest, PreferenceSpec};
use runecall_plugin_proto::rpc::IndexEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::PluginPaths;

pub const MAX_CACHE_ENTRIES: usize = 512;
pub const MAX_CACHE_BYTES: usize = 4 * 1024 * 1024;

pub type StoredPluginPreferences = (BTreeMap<String, Value>, BTreeMap<String, String>);

/// Proof that the user explicitly selected a directory preference value in Settings.
/// Filesystem permission variables are only injected when a grant exists whose `kind`
/// is `directory` and whose `value` exactly matches the currently stored value, so
/// manifest defaults, untouched Settings saves, and preference-kind changes can never
/// silently turn a stored value into a read root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredDirGrant {
    pub kind: String,
    pub value: String,
    /// SHA-256 of the preference's security-relevant schema (key, kind, effective
    /// secret flag, default) at grant time. Grants whose hash no longer matches the
    /// current manifest schema are revoked, so kind/secret/default changes - including
    /// directory -> text -> directory round trips - require fresh explicit selection.
    /// Grants recorded before this field existed deserialize with an empty hash and
    /// fail closed.
    #[serde(default)]
    pub schema_hash: String,
}

/// Input for recording a new user-selection grant: the selected value plus the
/// schema hash of the preference at consent time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryGrantInput {
    pub value: String,
    pub schema_hash: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredOAuthToken {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_unix: i64,
    pub scope: String,
    pub token_type: String,
    pub token_url: String,
    pub client_id: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct EncryptedStoreData {
    secrets: BTreeMap<String, String>,
    oauth: BTreeMap<String, StoredOAuthToken>,
    secret_prefs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct CacheFile {
    entries: BTreeMap<String, CacheEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct CacheEntry {
    value: String,
    expires_at_unix: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct PluginStore {
    paths: PluginPaths,
}

fn validate_plugin_id(plugin_id: &str) -> Result<(), String> {
    let bytes = plugin_id.as_bytes();
    if !(2..=64).contains(&bytes.len()) {
        return Err("invalid plugin id".to_owned());
    }
    if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
        return Err("invalid plugin id".to_owned());
    }
    if bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
    {
        Ok(())
    } else {
        Err("invalid plugin id".to_owned())
    }
}

fn cache_entry_bytes(key: &str, entry: &CacheEntry) -> usize {
    key.len().saturating_add(entry.value.len())
}

static ENCRYPTED_STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static PREFS_STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

const MAX_KV_CACHE_FILES: usize = 16;
const MAX_KV_CACHE_TOTAL_BYTES: usize = 8 * 1024 * 1024;

type KvDigest = [u8; 32];

struct CachedKvFile {
    digest: KvDigest,
    cache: CacheFile,
    approx_bytes: usize,
    last_used: u64,
}

#[derive(Default)]
struct KvMemoryCache {
    entries: HashMap<PathBuf, CachedKvFile>,
    total_bytes: usize,
    tick: u64,
}

impl KvMemoryCache {
    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn remove(&mut self, path: &Path) -> Option<CachedKvFile> {
        let removed = self.entries.remove(path)?;
        self.total_bytes = self.total_bytes.saturating_sub(removed.approx_bytes);
        Some(removed)
    }

    fn insert(&mut self, path: PathBuf, digest: KvDigest, cache: CacheFile) {
        self.remove(&path);
        let approx_bytes = cache_total_bytes(&cache.entries);
        if approx_bytes > MAX_KV_CACHE_TOTAL_BYTES {
            return;
        }
        while self.entries.len() >= MAX_KV_CACHE_FILES
            || self.total_bytes.saturating_add(approx_bytes) > MAX_KV_CACHE_TOTAL_BYTES
        {
            let Some(victim) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.remove(&victim);
        }
        let last_used = self.next_tick();
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.entries.insert(
            path,
            CachedKvFile {
                digest,
                cache,
                approx_bytes,
                last_used,
            },
        );
    }
}

static KV_FILE_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static KV_CACHE: LazyLock<Mutex<KvMemoryCache>> =
    LazyLock::new(|| Mutex::new(KvMemoryCache::default()));

fn kv_file_lock(path: &Path) -> Arc<Mutex<()>> {
    let mut locks = KV_FILE_LOCKS.lock().unwrap_or_else(|err| err.into_inner());
    if locks.len() > 64 {
        locks.retain(|_, weak| weak.strong_count() > 0);
    }
    if let Some(existing) = locks.get(path).and_then(Weak::upgrade) {
        return existing;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(path.to_path_buf(), Arc::downgrade(&lock));
    lock
}

fn hash_kv_bytes(bytes: &[u8]) -> KvDigest {
    Sha256::digest(bytes).into()
}

fn kv_read_and_hash(path: &Path) -> Result<Option<(Vec<u8>, KvDigest)>, String> {
    match fs::read(path) {
        Ok(bytes) => {
            let digest = hash_kv_bytes(&bytes);
            Ok(Some((bytes, digest)))
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("could not read {}: {err}", path.display())),
    }
}

fn kv_cache_remove(path: &Path) {
    KV_CACHE
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .remove(path);
}

fn kv_cache_store(path: &Path, digest: KvDigest, cache: CacheFile) {
    KV_CACHE
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert(path.to_path_buf(), digest, cache);
}

fn kv_cache_take_matching(path: &Path, digest: KvDigest) -> Option<CacheFile> {
    let mut guard = KV_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    if guard.entries.get(path).map(|entry| entry.digest) == Some(digest) {
        return guard.remove(path).map(|entry| entry.cache);
    }
    guard.remove(path);
    None
}

fn kv_cache_get_entry(
    path: &Path,
    digest: KvDigest,
    key: &str,
    now_unix: u64,
) -> Option<Option<String>> {
    let mut guard = KV_CACHE.lock().unwrap_or_else(|err| err.into_inner());
    let tick = guard.next_tick();
    let entry = guard.entries.get_mut(path)?;
    if entry.digest != digest {
        guard.remove(path);
        return None;
    }
    entry.last_used = tick;
    let value = entry.cache.entries.get(key).and_then(|item| {
        if item
            .expires_at_unix
            .is_some_and(|expires| expires <= now_unix)
        {
            None
        } else {
            Some(item.value.clone())
        }
    });
    Some(value)
}

fn cache_total_bytes(entries: &BTreeMap<String, CacheEntry>) -> usize {
    entries
        .iter()
        .map(|(key, entry)| cache_entry_bytes(key, entry))
        .sum()
}

fn prune_cache(entries: &mut BTreeMap<String, CacheEntry>) {
    let mut total_bytes = cache_total_bytes(entries);
    if entries.len() <= MAX_CACHE_ENTRIES && total_bytes <= MAX_CACHE_BYTES {
        return;
    }
    let mut victims: Vec<(u64, String, usize)> = entries
        .iter()
        .map(|(key, entry)| {
            (
                entry.expires_at_unix.unwrap_or(u64::MAX),
                key.clone(),
                cache_entry_bytes(key, entry),
            )
        })
        .collect();
    victims.sort_unstable_by(|a, b| (a.0, a.1.as_str()).cmp(&(b.0, b.1.as_str())));
    for (_, key, size) in victims {
        if entries.len() <= MAX_CACHE_ENTRIES && total_bytes <= MAX_CACHE_BYTES {
            break;
        }
        if entries.remove(&key).is_some() {
            total_bytes = total_bytes.saturating_sub(size);
        }
    }
}

impl PluginStore {
    pub fn new(paths: PluginPaths) -> Self {
        Self { paths }
    }

    fn secrets_path(&self, plugin_id: &str) -> Result<PathBuf, String> {
        validate_plugin_id(plugin_id)?;
        Ok(self.paths.secrets_dir.join(format!("{plugin_id}.json")))
    }

    fn cache_path(&self, plugin_id: &str) -> Result<PathBuf, String> {
        validate_plugin_id(plugin_id)?;
        Ok(self.paths.cache_dir.join(plugin_id).join("kv.json"))
    }

    fn index_path(&self, plugin_id: &str) -> Result<PathBuf, String> {
        validate_plugin_id(plugin_id)?;
        Ok(self.paths.index_dir.join(format!("{plugin_id}.json")))
    }

    fn prefs_path(&self, plugin_id: &str) -> Result<PathBuf, String> {
        validate_plugin_id(plugin_id)?;
        Ok(self.paths.prefs_dir.join(format!("{plugin_id}.json")))
    }

    fn dir_grants_path(&self, plugin_id: &str) -> Result<PathBuf, String> {
        validate_plugin_id(plugin_id)?;
        Ok(self
            .paths
            .prefs_dir
            .join(format!("{plugin_id}.dir-grants.json")))
    }

    fn load_encrypted(&self, plugin_id: &str) -> Result<EncryptedStoreData, String> {
        let path = self.secrets_path(plugin_id)?;
        let Some(raw) =
            crate::secure_store::read_json_to_string_with_prefix(&path, "could not parse")?
        else {
            return Ok(EncryptedStoreData::default());
        };
        serde_json::from_str(&raw)
            .map_err(|err| format!("could not parse {}: {err}", path.display()))
    }

    fn save_encrypted(&self, plugin_id: &str, data: &EncryptedStoreData) -> Result<(), String> {
        let path = self.secrets_path(plugin_id)?;
        let raw = serde_json::to_vec(data)
            .map_err(|err| format!("could not serialize {}: {err}", path.display()))?;
        crate::secure_store::write_encrypted(&path, &raw)
    }

    pub fn secrets_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>, String> {
        let data = self.load_encrypted(plugin_id)?;
        Ok(data.secrets.get(key).cloned())
    }

    pub fn secrets_set(&self, plugin_id: &str, key: &str, value: &str) -> Result<(), String> {
        let _guard = ENCRYPTED_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut data = self.load_encrypted(plugin_id)?;
        data.secrets.insert(key.to_owned(), value.to_owned());
        self.save_encrypted(plugin_id, &data)
    }

    pub fn secrets_delete(&self, plugin_id: &str, key: &str) -> Result<(), String> {
        let _guard = ENCRYPTED_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut data = self.load_encrypted(plugin_id)?;
        if data.secrets.remove(key).is_some() {
            self.save_encrypted(plugin_id, &data)?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub fn secret_pref_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>, String> {
        let data = self.load_encrypted(plugin_id)?;
        Ok(data.secret_prefs.get(key).cloned())
    }

    pub fn secret_pref_set(&self, plugin_id: &str, key: &str, value: &str) -> Result<(), String> {
        let _guard = ENCRYPTED_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut data = self.load_encrypted(plugin_id)?;
        data.secret_prefs.insert(key.to_owned(), value.to_owned());
        self.save_encrypted(plugin_id, &data)
    }

    pub fn secret_pref_delete(&self, plugin_id: &str, key: &str) -> Result<(), String> {
        let _guard = ENCRYPTED_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut data = self.load_encrypted(plugin_id)?;
        if data.secret_prefs.remove(key).is_some() {
            self.save_encrypted(plugin_id, &data)?;
        }
        Ok(())
    }

    pub fn oauth_get_token(
        &self,
        plugin_id: &str,
        provider: &str,
    ) -> Result<Option<StoredOAuthToken>, String> {
        let data = self.load_encrypted(plugin_id)?;
        Ok(data.oauth.get(provider).cloned())
    }

    pub fn oauth_store_token(
        &self,
        plugin_id: &str,
        provider: &str,
        token: &StoredOAuthToken,
    ) -> Result<(), String> {
        let _guard = ENCRYPTED_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut data = self.load_encrypted(plugin_id)?;
        data.oauth.insert(provider.to_owned(), token.clone());
        self.save_encrypted(plugin_id, &data)
    }

    pub fn oauth_delete_token(&self, plugin_id: &str, provider: &str) -> Result<(), String> {
        let _guard = ENCRYPTED_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut data = self.load_encrypted(plugin_id)?;
        if data.oauth.remove(provider).is_some() {
            self.save_encrypted(plugin_id, &data)?;
        }
        Ok(())
    }

    #[cfg(test)]
    fn load_cache(&self, plugin_id: &str) -> Result<CacheFile, String> {
        let path = self.cache_path(plugin_id)?;
        let file_lock = kv_file_lock(&path);
        let _guard = file_lock.lock().unwrap_or_else(|err| err.into_inner());
        let Some((raw, digest)) = kv_read_and_hash(&path)? else {
            kv_cache_remove(&path);
            return Ok(CacheFile::default());
        };
        if let Some(cache) = kv_cache_take_matching(&path, digest) {
            let cloned = cache.clone();
            kv_cache_store(&path, digest, cache);
            return Ok(cloned);
        }
        let cache: CacheFile = serde_json::from_slice(&raw)
            .map_err(|err| format!("could not parse {}: {err}", path.display()))?;
        kv_cache_store(&path, digest, cache.clone());
        Ok(cache)
    }

    fn save_cache_and_refresh(path: &Path, cache: CacheFile) -> Result<(), String> {
        let raw = serde_json::to_vec(&cache)
            .map_err(|err| format!("could not serialize {}: {err}", path.display()))?;
        crate::config::write_atomic_bytes(path, &raw)?;
        let digest = hash_kv_bytes(&raw);
        kv_cache_store(path, digest, cache);
        Ok(())
    }

    pub fn cache_get(
        &self,
        plugin_id: &str,
        key: &str,
        now_unix: u64,
    ) -> Result<Option<String>, String> {
        let path = self.cache_path(plugin_id)?;
        let file_lock = kv_file_lock(&path);
        let _guard = file_lock.lock().unwrap_or_else(|err| err.into_inner());
        let Some((raw, digest)) = kv_read_and_hash(&path)? else {
            kv_cache_remove(&path);
            return Ok(None);
        };
        if let Some(hit) = kv_cache_get_entry(&path, digest, key, now_unix) {
            return Ok(hit);
        }
        let cache: CacheFile = serde_json::from_slice(&raw)
            .map_err(|err| format!("could not parse {}: {err}", path.display()))?;
        let value = cache.entries.get(key).and_then(|entry| {
            if entry
                .expires_at_unix
                .is_some_and(|expires| expires <= now_unix)
            {
                None
            } else {
                Some(entry.value.clone())
            }
        });
        kv_cache_store(&path, digest, cache);
        Ok(value)
    }

    pub fn cache_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &str,
        ttl_secs: u64,
        now_unix: u64,
    ) -> Result<(), String> {
        if key.len().saturating_add(value.len()) > MAX_CACHE_BYTES {
            return Err("cache entry exceeds the 4 MiB limit".to_owned());
        }
        let path = self.cache_path(plugin_id)?;
        let file_lock = kv_file_lock(&path);
        let _guard = file_lock.lock().unwrap_or_else(|err| err.into_inner());
        let mut cache = match kv_read_and_hash(&path)? {
            Some((raw, digest)) => match kv_cache_take_matching(&path, digest) {
                Some(cache) => cache,
                None => serde_json::from_slice(&raw)
                    .map_err(|err| format!("could not parse {}: {err}", path.display()))?,
            },
            None => {
                kv_cache_remove(&path);
                CacheFile::default()
            }
        };
        cache.entries.retain(|_, entry| {
            !entry
                .expires_at_unix
                .is_some_and(|expires| expires <= now_unix)
        });
        let expires_at_unix = (ttl_secs != 0).then(|| now_unix.saturating_add(ttl_secs));
        cache.entries.insert(
            key.to_owned(),
            CacheEntry {
                value: value.to_owned(),
                expires_at_unix,
            },
        );
        prune_cache(&mut cache.entries);
        Self::save_cache_and_refresh(&path, cache)
    }

    pub fn cache_delete(&self, plugin_id: &str, key: &str) -> Result<(), String> {
        let path = self.cache_path(plugin_id)?;
        let file_lock = kv_file_lock(&path);
        let _guard = file_lock.lock().unwrap_or_else(|err| err.into_inner());
        let Some((raw, digest)) = kv_read_and_hash(&path)? else {
            kv_cache_remove(&path);
            return Ok(());
        };
        let mut cache = match kv_cache_take_matching(&path, digest) {
            Some(cache) => cache,
            None => serde_json::from_slice(&raw)
                .map_err(|err| format!("could not parse {}: {err}", path.display()))?,
        };
        if cache.entries.remove(key).is_some() {
            Self::save_cache_and_refresh(&path, cache)?;
        } else {
            kv_cache_store(&path, digest, cache);
        }
        Ok(())
    }

    pub fn replace_index(&self, plugin_id: &str, entries: &[IndexEntry]) -> Result<usize, String> {
        let path = self.index_path(plugin_id)?;
        let count = entries.len();
        let raw = serde_json::to_vec(entries)
            .map_err(|err| format!("could not serialize {}: {err}", path.display()))?;
        crate::config::write_atomic_bytes(&path, &raw)?;
        Ok(count)
    }

    #[allow(dead_code)]
    pub fn load_index(&self, plugin_id: &str) -> Result<Vec<IndexEntry>, String> {
        let path = self.index_path(plugin_id)?;
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(format!("could not read {}: {err}", path.display())),
        };
        serde_json::from_str(&raw)
            .map_err(|err| format!("could not parse {}: {err}", path.display()))
    }

    #[allow(dead_code)]
    pub fn load_all_indices(&self, plugin_ids: &[String]) -> Vec<(String, Vec<IndexEntry>)> {
        plugin_ids
            .iter()
            .filter_map(|plugin_id| {
                self.load_index(plugin_id)
                    .ok()
                    .map(|entries| (plugin_id.clone(), entries))
            })
            .collect()
    }

    #[allow(dead_code)]
    pub fn save_preferences(
        &self,
        plugin_id: &str,
        values: &BTreeMap<String, Value>,
    ) -> Result<(), String> {
        let path = self.prefs_path(plugin_id)?;
        let raw = serde_json::to_vec(values)
            .map_err(|err| format!("could not serialize {}: {err}", path.display()))?;
        crate::config::write_atomic_bytes(&path, &raw)
    }

    /// Stored non-secret preference values plus encrypted secret preferences for Settings.
    pub fn prefs_snapshot(&self, plugin_id: &str) -> Result<StoredPluginPreferences, String> {
        let prefs = self.load_preferences(plugin_id)?;
        let encrypted = self.load_encrypted(plugin_id)?;
        Ok((prefs, encrypted.secret_prefs))
    }

    /// Persist one non-secret preference without dropping unrelated stored keys.
    pub fn prefs_set(&self, plugin_id: &str, key: &str, value: Value) -> Result<(), String> {
        let _guard = PREFS_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut prefs = self.load_preferences(plugin_id)?;
        prefs.insert(key.to_owned(), value);
        self.save_preferences(plugin_id, &prefs)
    }

    /// Remove cache, index, preference, and secret data for a plugin.
    pub fn clear_plugin_data(&self, plugin_id: &str) -> Result<(), String> {
        validate_plugin_id(plugin_id)?;
        let cache_path = self.cache_path(plugin_id)?;
        let cache_lock = kv_file_lock(&cache_path);
        let _guard = cache_lock.lock().unwrap_or_else(|err| err.into_inner());
        let cache_root = self.paths.cache_dir.join(plugin_id);
        let files = [
            self.index_path(plugin_id)?,
            self.prefs_path(plugin_id)?,
            self.dir_grants_path(plugin_id)?,
            self.secrets_path(plugin_id)?,
        ];
        for path in files {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => return Err(format!("could not remove {}: {err}", path.display())),
            }
        }
        match fs::remove_dir_all(&cache_root) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(format!("could not remove {}: {err}", cache_root.display()));
            }
        }
        kv_cache_remove(&cache_path);
        Ok(())
    }

    fn load_preferences(&self, plugin_id: &str) -> Result<BTreeMap<String, Value>, String> {
        let path = self.prefs_path(plugin_id)?;
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(err) => return Err(format!("could not read {}: {err}", path.display())),
        };
        serde_json::from_str(&raw)
            .map_err(|err| format!("could not parse {}: {err}", path.display()))
    }

    /// Stored non-secret preference values only (no manifest defaults), restricted to
    /// manifest keys that are not effectively secret. Secret preferences are never read
    /// from the encrypted store here and their keys are excluded even when a plaintext
    /// value was written to the non-secret prefs file. Used to build filesystem
    /// permission variables and Settings status displays without touching secret
    /// material. Manifest defaults are deliberately NOT included: a default alone must
    /// never become a read root.
    pub fn load_stored_non_secret_preferences(
        &self,
        plugin_id: &str,
        preferences: &[PreferenceSpec],
    ) -> Result<BTreeMap<String, Value>, String> {
        let non_secret_keys: std::collections::HashSet<&str> = preferences
            .iter()
            .filter(|preference| !preference.is_effective_secret())
            .map(|preference| preference.key.as_str())
            .collect();
        let mut stored = BTreeMap::new();
        for (key, value) in self.load_preferences(plugin_id)? {
            if non_secret_keys.contains(key.as_str()) {
                stored.insert(key, value);
            }
        }
        Ok(stored)
    }

    /// Load the explicit user-selection grants for directory preferences. A missing
    /// file means no grants (fail closed), which is the state of every install that
    /// predates grant tracking.
    pub fn load_dir_grants(
        &self,
        plugin_id: &str,
    ) -> Result<BTreeMap<String, StoredDirGrant>, String> {
        let path = self.dir_grants_path(plugin_id)?;
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(err) => return Err(format!("could not read {}: {err}", path.display())),
        };
        serde_json::from_str(&raw)
            .map_err(|err| format!("could not parse {}: {err}", path.display()))
    }

    fn save_dir_grants(
        &self,
        plugin_id: &str,
        grants: &BTreeMap<String, StoredDirGrant>,
    ) -> Result<(), String> {
        let path = self.dir_grants_path(plugin_id)?;
        let raw = serde_json::to_vec(grants)
            .map_err(|err| format!("could not serialize {}: {err}", path.display()))?;
        crate::config::write_atomic_bytes(&path, &raw)
    }

    /// Record that the user explicitly selected `value` for the directory preference
    /// `key` in Settings. Called only for fields the user actually edited.
    pub fn dir_grant_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &str,
        schema_hash: &str,
    ) -> Result<(), String> {
        let _guard = PREFS_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut grants = self.load_dir_grants(plugin_id)?;
        grants.insert(
            key.to_owned(),
            StoredDirGrant {
                kind: "directory".to_owned(),
                value: value.to_owned(),
                schema_hash: schema_hash.to_owned(),
            },
        );
        self.save_dir_grants(plugin_id, &grants)
    }

    /// Revoke grants that no longer match the plugin's current manifest schema
    /// (preference removed, kind changed, secret flag or default changed). Called when
    /// plugins are (re)discovered - at startup and after every install/update - so a
    /// directory -> text -> directory round trip cannot reactivate a prior grant even
    /// when no permission check ran while the intermediate schema was installed.
    /// Returns true when any grant was revoked.
    pub fn revoke_stale_dir_grants(
        &self,
        plugin_id: &str,
        preferences: &[PreferenceSpec],
    ) -> Result<bool, String> {
        let _guard = PREFS_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut grants = self.load_dir_grants(plugin_id)?;
        let stale: Vec<String> = grants
            .iter()
            .filter_map(|(key, grant)| {
                let preference = preferences.iter().find(|preference| preference.key == *key);
                super::dir_grant_is_stale(grant, preference).then(|| key.clone())
            })
            .collect();
        if stale.is_empty() {
            return Ok(false);
        }
        for key in stale {
            grants.remove(&key);
        }
        self.save_dir_grants(plugin_id, &grants)?;
        Ok(true)
    }

    /// Revoke the grant for `key` (for example when the user clears the field).
    pub fn dir_grant_delete(&self, plugin_id: &str, key: &str) -> Result<(), String> {
        let _guard = PREFS_STORE_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let mut grants = self.load_dir_grants(plugin_id)?;
        if grants.remove(key).is_some() {
            self.save_dir_grants(plugin_id, &grants)?;
        }
        Ok(())
    }

    pub fn load_effective_preferences(
        &self,
        plugin_id: &str,
        manifest: &PluginManifest,
    ) -> Result<BTreeMap<String, Value>, String> {
        let mut effective = BTreeMap::new();
        let manifest_keys: Vec<&str> = manifest
            .preferences
            .iter()
            .map(|preference| preference.key.as_str())
            .collect();
        for preference in &manifest.preferences {
            if let Some(default) = &preference.default {
                effective.insert(preference.key.clone(), default.clone());
            }
        }
        let non_secret = self.load_preferences(plugin_id)?;
        for (key, value) in non_secret {
            if manifest_keys.contains(&key.as_str()) {
                effective.insert(key, value);
            }
        }
        let encrypted = self.load_encrypted(plugin_id)?;
        for preference in &manifest.preferences {
            if preference.is_effective_secret()
                && let Some(value) = encrypted.secret_prefs.get(&preference.key)
            {
                effective.insert(preference.key.clone(), Value::String(value.clone()));
            }
        }
        Ok(effective)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use runecall_plugin_proto::manifest::{
        CommandMode, CommandSpec, ExecutableSpec, PermissionsSpec, PluginManifest, PreferenceKind,
        PreferenceOption, PreferenceSpec,
    };
    use runecall_plugin_proto::ui::ActionKind;
    use serde_json::json;

    use super::*;
    use crate::plugins::PluginPaths;

    fn test_paths(dir: &tempfile::TempDir) -> PluginPaths {
        PluginPaths {
            plugins_dir: dir.path().join("plugins"),
            cache_dir: dir.path().join("plugin-cache"),
            secrets_dir: dir.path().join("plugin-secrets"),
            index_dir: dir.path().join("plugin-index"),
            prefs_dir: dir.path().join("plugin-prefs"),
        }
    }

    fn manifest() -> PluginManifest {
        PluginManifest {
            id: "sample-plugin".into(),
            name: "Sample".into(),
            version: "0.1.0".into(),
            protocol: 1,
            description: "Sample plugin".into(),
            author: "Tester".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("plugin.exe".into()),
            commands: vec![CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            preferences: vec![
                PreferenceSpec {
                    key: "theme".into(),
                    title: "Theme".into(),
                    description: None,
                    kind: PreferenceKind::Text,
                    required: false,
                    secret: false,
                    default: Some(json!("dark")),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "token".into(),
                    title: "Token".into(),
                    description: None,
                    kind: PreferenceKind::Password,
                    required: false,
                    secret: false,
                    default: Some(json!("")),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "market".into(),
                    title: "Market".into(),
                    description: None,
                    kind: PreferenceKind::Dropdown,
                    required: false,
                    secret: false,
                    default: Some(json!("US")),
                    options: vec![PreferenceOption {
                        value: "US".into(),
                        label: "United States".into(),
                    }],
                },
            ],
            permissions: PermissionsSpec::default(),
            keep_loaded: false,
            launch_on_startup: false,
        }
    }

    #[test]
    fn encrypted_secrets_roundtrip_and_disk_has_no_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(&dir);
        let store = PluginStore::new(paths.clone());
        assert_eq!(store.secrets_get("sample-plugin", "api_key").unwrap(), None);
        store
            .secrets_set("sample-plugin", "api_key", "super-secret-value")
            .unwrap();
        assert_eq!(
            store
                .secrets_get("sample-plugin", "api_key")
                .unwrap()
                .as_deref(),
            Some("super-secret-value")
        );
        let raw = fs::read(paths.secrets_dir.join("sample-plugin.json")).unwrap();
        assert!(crate::secure_store::is_encrypted(&raw));
        assert!(
            !String::from_utf8_lossy(&raw).contains("super-secret-value"),
            "ciphertext contains plaintext"
        );
        store.secrets_delete("sample-plugin", "api_key").unwrap();
        assert_eq!(store.secrets_get("sample-plugin", "api_key").unwrap(), None);
    }

    #[test]
    fn secrets_oauth_and_secret_prefs_are_isolated_namespaces() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(&dir);
        let store = PluginStore::new(paths);
        let plugin = "sample-plugin";
        let token = StoredOAuthToken {
            access_token: "oauth-access".into(),
            refresh_token: Some("oauth-refresh".into()),
            expires_at_unix: 9999,
            scope: "read".into(),
            token_type: "Bearer".into(),
            token_url: "https://example.invalid/token".into(),
            client_id: "client".into(),
        };
        store.secrets_set(plugin, "oauth", "plain-secret").unwrap();
        store
            .secret_pref_set(plugin, "token", "secret-preference")
            .unwrap();
        store.oauth_store_token(plugin, "oauth", &token).unwrap();
        store
            .secrets_set(plugin, "oauth", "updated-secret")
            .unwrap();

        assert_eq!(
            store.secrets_get(plugin, "oauth").unwrap().as_deref(),
            Some("updated-secret")
        );
        assert_eq!(
            store.secret_pref_get(plugin, "token").unwrap().as_deref(),
            Some("secret-preference")
        );
        assert_eq!(store.oauth_get_token(plugin, "oauth").unwrap(), Some(token));

        let mut prefs = BTreeMap::new();
        prefs.insert("theme".into(), json!("light"));
        store.save_preferences(plugin, &prefs).unwrap();
        let effective = store
            .load_effective_preferences(plugin, &manifest())
            .unwrap();
        assert_eq!(effective.get("theme"), Some(&json!("light")));
        assert_eq!(effective.get("market"), Some(&json!("US")));
        assert_eq!(effective.get("token"), Some(&json!("secret-preference")));

        let (stored, secrets) = store.prefs_snapshot(plugin).unwrap();
        assert_eq!(stored.get("theme"), Some(&json!("light")));
        assert_eq!(
            secrets.get("token").map(String::as_str),
            Some("secret-preference")
        );
        store.secret_pref_delete(plugin, "token").unwrap();
        assert_eq!(store.secret_pref_get(plugin, "token").unwrap(), None);
    }

    #[test]
    fn cache_supports_expiry_unlimited_ttl_and_size_pruning() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        let plugin = "sample-plugin";
        store.cache_set(plugin, "short", "value", 60, 100).unwrap();
        assert_eq!(
            store.cache_get(plugin, "short", 159).unwrap().as_deref(),
            Some("value")
        );
        assert_eq!(store.cache_get(plugin, "short", 160).unwrap(), None);
        store.cache_set(plugin, "forever", "stays", 0, 100).unwrap();
        assert_eq!(
            store
                .cache_get(plugin, "forever", 1_000_000)
                .unwrap()
                .as_deref(),
            Some("stays")
        );
        store.cache_delete(plugin, "forever").unwrap();
        assert_eq!(store.cache_get(plugin, "forever", 100).unwrap(), None);

        for index in 0..520 {
            store
                .cache_set(plugin, &format!("key-{index:03}"), "v", 60, 100)
                .unwrap();
        }
        let cache = store.load_cache(plugin).unwrap();
        assert!(cache.entries.len() <= MAX_CACHE_ENTRIES);
        assert!(cache_total_bytes(&cache.entries) <= MAX_CACHE_BYTES);

        let big = "x".repeat(MAX_CACHE_BYTES / 2 + 1024);
        store.cache_set(plugin, "big-a", &big, 60, 100).unwrap();
        store.cache_set(plugin, "big-b", &big, 60, 100).unwrap();
        store.cache_set(plugin, "big-c", &big, 60, 100).unwrap();
        let cache = store.load_cache(plugin).unwrap();
        assert!(store_entries_within_limits(&cache.entries));

        let too_big = "x".repeat(MAX_CACHE_BYTES + 1);
        assert!(
            store
                .cache_set(plugin, "too-big", &too_big, 60, 100)
                .is_err()
        );
    }

    #[test]
    fn cache_concurrent_writes_clear_and_external_edits() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        let plugin = "concurrent-plugin";
        let handles: Vec<_> = (0..4)
            .map(|worker| {
                let store = store.clone();
                std::thread::spawn(move || {
                    for i in 0..20 {
                        let key = format!("w{worker}-k{i}");
                        store.cache_set(plugin, &key, "ok", 60, 100).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        for worker in 0..4 {
            for i in 0..20 {
                let key = format!("w{worker}-k{i}");
                assert_eq!(
                    store.cache_get(plugin, &key, 100).unwrap().as_deref(),
                    Some("ok")
                );
            }
        }

        // External disk edit with a different size invalidates the in-memory cache.
        let path = store.cache_path(plugin).unwrap();
        let external = r#"{"entries":{"ext":{"value":"from-disk-longer","expires_at_unix":null}}}"#;
        std::fs::write(&path, external).unwrap();
        assert_eq!(
            store.cache_get(plugin, "ext", 100).unwrap().as_deref(),
            Some("from-disk-longer")
        );
        assert_eq!(store.cache_get(plugin, "w0-k0", 100).unwrap(), None);

        // Clearing plugin data drops both disk storage and cached entries.
        store.clear_plugin_data(plugin).unwrap();
        assert_eq!(store.cache_get(plugin, "ext", 100).unwrap(), None);

        // Same-size, same-mtime external edits invalidate the in-memory cache via digest.
        store.cache_set(plugin, "k", "old", 0, 100).unwrap();
        let original_raw = std::fs::read_to_string(&path).unwrap();
        let original_mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
        let replaced_raw = original_raw.replace("\"old\"", "\"new\"");
        assert_eq!(original_raw.len(), replaced_raw.len());
        let mut file = std::fs::File::create(&path).unwrap();
        std::io::Write::write_all(&mut file, replaced_raw.as_bytes()).unwrap();
        file.set_modified(original_mtime).unwrap();
        drop(file);
        assert_eq!(
            store.cache_get(plugin, "k", 100).unwrap().as_deref(),
            Some("new")
        );
    }

    fn store_entries_within_limits(entries: &BTreeMap<String, CacheEntry>) -> bool {
        entries.len() <= MAX_CACHE_ENTRIES && cache_total_bytes(entries) <= MAX_CACHE_BYTES
    }

    #[test]
    fn index_replace_reload_and_load_all() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        let entries = vec![
            IndexEntry {
                id: "first".into(),
                title: "First".into(),
                subtitle: Some("Sub".into()),
                keywords: vec!["one".into()],
                icon: None,
                action: ActionKind::Pop,
            },
            IndexEntry {
                id: "second".into(),
                title: "Second".into(),
                subtitle: None,
                keywords: Vec::new(),
                icon: None,
                action: ActionKind::Callback {
                    payload: json!({"id": 2}),
                },
            },
        ];
        assert_eq!(store.replace_index("sample-plugin", &entries).unwrap(), 2);
        assert_eq!(store.load_index("sample-plugin").unwrap(), entries);
        let all = store.load_all_indices(&[
            "sample-plugin".into(),
            "missing-plugin".into(),
            "bad/id".into(),
        ]);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].0, "sample-plugin");
        assert_eq!(all[0].1, entries);
        assert_eq!(all[1], ("missing-plugin".to_string(), Vec::new()));
    }

    #[test]
    fn rejects_invalid_plugin_ids_before_touching_paths() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        for bad in [
            "",
            "A",
            "../evil",
            "bad_id",
            "-bad",
            "bad-",
            "plugins/../../x",
        ] {
            assert!(store.secrets_get(bad, "k").is_err(), "{bad}");
            assert!(store.cache_get(bad, "k", 0).is_err(), "{bad}");
            assert!(store.replace_index(bad, &[]).is_err(), "{bad}");
            assert!(
                store.save_preferences(bad, &BTreeMap::new()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn oauth_delete_token_removes_only_oauth_entry() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        store.secrets_set("spotify", "api_key", "keep-me").unwrap();
        store
            .oauth_store_token(
                "spotify",
                "spotify",
                &StoredOAuthToken {
                    access_token: "tok".into(),
                    refresh_token: Some("ref".into()),
                    expires_at_unix: 9999,
                    scope: "user-read".into(),
                    token_type: "Bearer".into(),
                    token_url: "https://accounts.spotify.com/api/token".into(),
                    client_id: "cid".into(),
                },
            )
            .unwrap();
        store.oauth_delete_token("spotify", "spotify").unwrap();
        assert!(
            store
                .oauth_get_token("spotify", "spotify")
                .unwrap()
                .is_none()
        );
        assert_eq!(
            store.secrets_get("spotify", "api_key").unwrap().as_deref(),
            Some("keep-me")
        );
    }

    #[test]
    fn stored_non_secret_preferences_exclude_defaults_and_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        let plugin = "sample-plugin";
        let mut manifest = manifest();
        manifest.preferences.push(PreferenceSpec {
            key: "vault_path".into(),
            title: "Vault".into(),
            description: None,
            kind: PreferenceKind::Directory,
            required: false,
            secret: false,
            default: Some(json!("/default/vault")),
            options: Vec::new(),
        });

        store.prefs_set(plugin, "theme", json!("light")).unwrap();
        store
            .prefs_set(plugin, "vault_path", json!("/stored/vault"))
            .unwrap();
        // Secret material lives in the encrypted store...
        store
            .secret_pref_set(plugin, "token", "secret-value")
            .unwrap();
        // ...and a plaintext value under a secret key must still be excluded.
        store
            .prefs_set(plugin, "token", json!("plaintext-attempt"))
            .unwrap();
        // Keys outside the manifest are ignored.
        store
            .prefs_set(plugin, "unknown_key", json!("ignored"))
            .unwrap();

        let stored = store
            .load_stored_non_secret_preferences(plugin, &manifest.preferences)
            .unwrap();
        assert_eq!(stored.get("theme"), Some(&json!("light")));
        assert_eq!(stored.get("vault_path"), Some(&json!("/stored/vault")));
        assert!(
            !stored.contains_key("market"),
            "manifest defaults must never be seeded into stored values"
        );
        assert!(
            !stored.contains_key("token"),
            "secret preference keys are excluded even when present in the plain prefs file"
        );
        assert!(!stored.contains_key("unknown_key"));

        // With nothing stored, even a manifest default yields no value.
        let empty = store
            .load_stored_non_secret_preferences("other-plugin", &manifest.preferences)
            .unwrap();
        assert!(empty.is_empty(), "defaults alone must produce no values");
    }

    #[test]
    fn dir_grants_roundtrip_and_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(&dir));
        let plugin = "sample-plugin";

        assert!(store.load_dir_grants(plugin).unwrap().is_empty());
        store
            .dir_grant_set(plugin, "vault_path", "C:/vault", "hash-1")
            .unwrap();
        let grants = store.load_dir_grants(plugin).unwrap();
        assert_eq!(
            grants.get("vault_path"),
            Some(&StoredDirGrant {
                kind: "directory".to_owned(),
                value: "C:/vault".to_owned(),
                schema_hash: "hash-1".to_owned(),
            })
        );
        // Legacy grant records predating schema binding deserialize with an empty
        // hash and therefore fail closed at injection time.
        let legacy: StoredDirGrant =
            serde_json::from_str(r#"{"kind":"directory","value":"C:/vault"}"#).unwrap();
        assert_eq!(legacy.schema_hash, "");
        // Updating the selection replaces the grant for that key only.
        store
            .dir_grant_set(plugin, "vault_path", "D:/vault2", "hash-2")
            .unwrap();
        store
            .dir_grant_set(plugin, "other_dir", "E:/other", "hash-3")
            .unwrap();
        let grants = store.load_dir_grants(plugin).unwrap();
        assert_eq!(grants.len(), 2);
        assert_eq!(grants["vault_path"].value, "D:/vault2");
        assert_eq!(grants["vault_path"].schema_hash, "hash-2");
        store.dir_grant_delete(plugin, "vault_path").unwrap();
        let grants = store.load_dir_grants(plugin).unwrap();
        assert!(!grants.contains_key("vault_path"));
        assert!(grants.contains_key("other_dir"));
        // Deleting a missing grant is a no-op.
        store.dir_grant_delete(plugin, "vault_path").unwrap();

        // Invalid plugin ids are rejected before touching paths.
        assert!(store.dir_grant_set("../evil", "k", "v", "h").is_err());
        assert!(store.load_dir_grants("../evil").is_err());

        // Uninstalling clears grants along with the other plugin data.
        store
            .dir_grant_set(plugin, "vault_path", "C:/vault", "hash-1")
            .unwrap();
        store.clear_plugin_data(plugin).unwrap();
        assert!(store.load_dir_grants(plugin).unwrap().is_empty());
    }
}
