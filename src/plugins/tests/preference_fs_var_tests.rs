
use crate::plugins::*;
use serde_json::json;

fn pref(key: &str, kind: PreferenceKind, secret: bool) -> PreferenceSpec {
    PreferenceSpec {
        key: key.into(),
        title: format!("Title {key}"),
        description: None,
        kind,
        required: false,
        secret,
        default: None,
        options: Vec::new(),
    }
}

/// Grant bound to the preference's current schema: the state left behind by an
/// explicit user selection in Settings.
fn grant_for(preference: &PreferenceSpec, value: &str) -> StoredDirGrant {
    StoredDirGrant {
        kind: "directory".to_owned(),
        value: value.to_owned(),
        schema_hash: directory_preference_schema_hash(preference),
    }
}

/// Grant with an arbitrary schema hash: stale or legacy records.
fn grant_with_hash(value: &str, schema_hash: &str) -> StoredDirGrant {
    StoredDirGrant {
        kind: "directory".to_owned(),
        value: value.to_owned(),
        schema_hash: schema_hash.to_owned(),
    }
}

fn test_paths(dir: &Path) -> PluginPaths {
    PluginPaths {
        plugins_dir: dir.join("plugins"),
        cache_dir: dir.join("plugin-cache"),
        secrets_dir: dir.join("plugin-secrets"),
        index_dir: dir.join("plugin-index"),
        prefs_dir: dir.join("plugin-prefs"),
    }
}

#[test]
fn preference_fs_var_name_normalizes_deterministically() {
    assert_eq!(
        preference_fs_var_name("vault_path").as_deref(),
        Some("PREF_VAULT_PATH")
    );
    assert_eq!(
        preference_fs_var_name("vault-path").as_deref(),
        Some("PREF_VAULT_PATH")
    );
    assert_eq!(
        preference_fs_var_name("vault2").as_deref(),
        Some("PREF_VAULT2")
    );
    assert_eq!(
        preference_fs_var_name("Vault_Path").as_deref(),
        Some("PREF_VAULT_PATH")
    );
    assert_eq!(preference_fs_var_name(""), None);
    assert_eq!(preference_fs_var_name("   "), None);
    assert_eq!(preference_fs_var_name("___"), None);
    assert_eq!(preference_fs_var_name(&"a".repeat(65)), None);
}

#[test]
fn preference_fs_vars_require_matching_user_selection_grant() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let canonical = std::fs::canonicalize(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let preferences = vec![pref("vault_path", PreferenceKind::Directory, false)];
    let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);

    // Stored value without any grant: no variable (legacy records fail closed).
    assert!(preference_fs_vars(&preferences, &stored, &BTreeMap::new()).is_empty());
    // Grant recorded for a different kind: no variable.
    let wrong_kind = BTreeMap::from([(
        "vault_path".to_owned(),
        StoredDirGrant {
            kind: "text".to_owned(),
            value: vault_text.clone(),
            schema_hash: directory_preference_schema_hash(&preferences[0]),
        },
    )]);
    assert!(preference_fs_vars(&preferences, &stored, &wrong_kind).is_empty());
    // Grant for a different value (value changed outside Settings): no variable.
    let mismatched = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], "C:/elsewhere"),
    )]);
    assert!(preference_fs_vars(&preferences, &stored, &mismatched).is_empty());
    // Grant bound to a different manifest schema (kind/secret/default changed
    // since consent): no variable, even when the value still matches.
    let stale_schema = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_with_hash(&vault_text, "stale-schema-hash"),
    )]);
    assert!(
        preference_fs_vars(&preferences, &stored, &stale_schema).is_empty(),
        "a grant whose schema hash no longer matches must not define a variable"
    );
    // Legacy grant records predating schema binding (empty hash) fail closed.
    let legacy = BTreeMap::from([("vault_path".to_owned(), grant_with_hash(&vault_text, ""))]);
    assert!(
        preference_fs_vars(&preferences, &stored, &legacy).is_empty(),
        "grants without a schema hash must fail closed"
    );
    // Grant without a stored value: no variable.
    let grants = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], &vault_text),
    )]);
    assert!(
        preference_fs_vars(&preferences, &BTreeMap::new(), &grants).is_empty(),
        "a grant alone must not define a variable without a stored value"
    );
    // Matching grant + stored value: the variable is defined.
    let vars = preference_fs_vars(&preferences, &stored, &grants);
    assert_eq!(vars.get("PREF_VAULT_PATH"), Some(&canonical));
}

#[test]
fn preference_fs_vars_injects_only_non_secret_directory_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let canonical = std::fs::canonicalize(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let preferences = vec![
        pref("vault_path", PreferenceKind::Directory, false),
        pref("vault_name", PreferenceKind::Text, false),
        pref("token", PreferenceKind::Password, false),
        pref("secret_dir", PreferenceKind::Directory, true),
        pref("enabled", PreferenceKind::Checkbox, false),
        pref("market", PreferenceKind::Dropdown, false),
        pref("icon_file", PreferenceKind::File, false),
    ];
    let stored = BTreeMap::from([
        ("vault_path".to_owned(), json!(vault_text.clone())),
        ("vault_name".to_owned(), json!(vault_text.clone())),
        ("token".to_owned(), json!(vault_text.clone())),
        ("secret_dir".to_owned(), json!(vault_text.clone())),
        ("enabled".to_owned(), json!(true)),
        ("market".to_owned(), json!("US")),
        ("icon_file".to_owned(), json!(vault_text.clone())),
    ]);
    // Grants exist for every key, but only the non-secret directory kind qualifies.
    let grants: BTreeMap<String, StoredDirGrant> = preferences
        .iter()
        .map(|preference| (preference.key.clone(), grant_for(preference, &vault_text)))
        .collect();
    let vars = preference_fs_vars(&preferences, &stored, &grants);
    assert_eq!(
        vars.len(),
        1,
        "only the directory preference becomes a root"
    );
    assert_eq!(vars.get("PREF_VAULT_PATH"), Some(&canonical));
    for absent in [
        "PREF_VAULT_NAME",
        "PREF_TOKEN",
        "PREF_SECRET_DIR",
        "PREF_ENABLED",
        "PREF_MARKET",
        "PREF_ICON_FILE",
    ] {
        assert!(!vars.contains_key(absent), "{absent} must not be defined");
    }
}

#[test]
fn preference_fs_vars_fail_closed_on_unset_empty_and_invalid_values() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let file = dir.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    let preferences = vec![pref("vault_path", PreferenceKind::Directory, false)];

    // Unset preference (no stored value) must not define a variable, even with a grant.
    let grants = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], "C:/vault"),
    )]);
    assert!(preference_fs_vars(&preferences, &BTreeMap::new(), &grants).is_empty());

    let bad_values = [
        json!(""),
        json!("   "),
        json!("relative/path"),
        json!("./relative"),
        json!("../relative"),
        json!(dir.path().join("missing").display().to_string()),
        json!(file.display().to_string()),
        json!(42),
        json!(true),
        json!(null),
        json!(["list"]),
    ];
    for bad in bad_values {
        let text = bad.as_str().unwrap_or_default().to_owned();
        let stored = BTreeMap::from([("vault_path".to_owned(), bad.clone())]);
        let grants = BTreeMap::from([("vault_path".to_owned(), grant_for(&preferences[0], &text))]);
        assert!(
            preference_fs_vars(&preferences, &stored, &grants).is_empty(),
            "value {bad} must not define a variable"
        );
    }

    let vault_text = vault.display().to_string();
    let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);
    let grants = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], &vault_text),
    )]);
    assert_eq!(preference_fs_vars(&preferences, &stored, &grants).len(), 1);
}

#[test]
fn preference_fs_vars_skip_normalization_collisions() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let preferences = vec![
        pref("vault_path", PreferenceKind::Directory, false),
        pref("vault-path", PreferenceKind::Directory, false),
        pref("other", PreferenceKind::Directory, false),
    ];
    let a_text = a.display().to_string();
    let b_text = b.display().to_string();
    let stored = BTreeMap::from([
        ("vault_path".to_owned(), json!(a_text.clone())),
        ("vault-path".to_owned(), json!(b_text.clone())),
        ("other".to_owned(), json!(a_text.clone())),
    ]);
    let grants: BTreeMap<String, StoredDirGrant> = preferences
        .iter()
        .map(|preference| {
            let value = if preference.key == "vault-path" {
                b_text.clone()
            } else {
                a_text.clone()
            };
            (preference.key.clone(), grant_for(preference, &value))
        })
        .collect();
    let vars = preference_fs_vars(&preferences, &stored, &grants);
    assert!(
        !vars.contains_key("PREF_VAULT_PATH"),
        "colliding names must fail closed instead of overwriting one root"
    );
    assert_eq!(
        vars.get("PREF_OTHER"),
        Some(&std::fs::canonicalize(&a).unwrap())
    );

    // Collisions count candidate keys, not set values: one unset side still skips.
    let partial = BTreeMap::from([("vault_path".to_owned(), json!(a_text.clone()))]);
    let partial_grants =
        BTreeMap::from([("vault_path".to_owned(), grant_for(&preferences[0], &a_text))]);
    assert!(
        preference_fs_vars(&preferences[..2], &partial, &partial_grants).is_empty(),
        "a colliding name is skipped even when only one side has a value"
    );
}

#[test]
fn preference_fs_vars_bind_grants_to_the_manifest_schema() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);

    let v1 = pref("vault_path", PreferenceKind::Directory, false);
    let grants = BTreeMap::from([("vault_path".to_owned(), grant_for(&v1, &vault_text))]);
    assert_eq!(
        preference_fs_vars(std::slice::from_ref(&v1), &stored, &grants).len(),
        1,
        "grant bound to the current schema injects"
    );

    // Kind change (directory -> text): the kind filter already excludes it.
    let v2_text = pref("vault_path", PreferenceKind::Text, false);
    assert!(preference_fs_vars(&[v2_text], &stored, &grants).is_empty());

    // Secret-flag change while still a directory: hash mismatch fails closed.
    let v2_secret = pref("vault_path", PreferenceKind::Directory, true);
    assert!(
        preference_fs_vars(&[v2_secret], &stored, &grants).is_empty(),
        "a secret-flag change must invalidate the prior grant"
    );

    // Default change: hash mismatch fails closed.
    let mut v2_default = pref("vault_path", PreferenceKind::Directory, false);
    v2_default.default = Some(json!(vault_text.clone()));
    assert!(
        preference_fs_vars(&[v2_default], &stored, &grants).is_empty(),
        "a default change must invalidate the prior grant"
    );

    // Key rename: the grant is keyed by the old key and never applies.
    let v2_renamed = pref("vault_root", PreferenceKind::Directory, false);
    assert!(preference_fs_vars(&[v2_renamed], &stored, &grants).is_empty());

    // The schema hash is deterministic and sensitive to every security-relevant
    // field, so an identical schema re-derives the same hash.
    assert_eq!(
        directory_preference_schema_hash(&v1),
        directory_preference_schema_hash(&pref("vault_path", PreferenceKind::Directory, false))
    );
    assert_ne!(
        directory_preference_schema_hash(&v1),
        directory_preference_schema_hash(&pref("vault_path", PreferenceKind::Directory, true))
    );
}

#[test]
fn merge_preference_fs_vars_reads_fresh_grants_and_replaces_pref_keys() {
    let dir = tempfile::tempdir().unwrap();
    let store = PluginStore::new(test_paths(dir.path()));
    let vault_a = dir.path().join("vault-a");
    let vault_b = dir.path().join("vault-b");
    std::fs::create_dir_all(&vault_a).unwrap();
    std::fs::create_dir_all(&vault_b).unwrap();
    let preferences = vec![pref("vault_path", PreferenceKind::Directory, false)];
    let schema_hash = directory_preference_schema_hash(&preferences[0]);
    let a_text = vault_a.display().to_string();
    let b_text = vault_b.display().to_string();

    // Stored value without a grant: nothing is injected.
    store
        .prefs_set("sample-plugin", "vault_path", json!(a_text.clone()))
        .unwrap();
    let mut vars = HashMap::new();
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert!(vars.is_empty(), "no grant means no variable");

    // Explicit user selection (stored value + matching grant): injected.
    store
        .dir_grant_set("sample-plugin", "vault_path", &a_text, &schema_hash)
        .unwrap();
    let mut vars = HashMap::new();
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert_eq!(
        vars.get("PREF_VAULT_PATH"),
        Some(&std::fs::canonicalize(&vault_a).unwrap())
    );

    // Preference edits apply to the next merge without any cache or restart.
    store
        .prefs_set("sample-plugin", "vault_path", json!(b_text.clone()))
        .unwrap();
    store
        .dir_grant_set("sample-plugin", "vault_path", &b_text, &schema_hash)
        .unwrap();
    let mut vars = HashMap::new();
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert_eq!(
        vars.get("PREF_VAULT_PATH"),
        Some(&std::fs::canonicalize(&vault_b).unwrap())
    );

    // Stale PREF_* entries are replaced, never trusted; other keys are untouched.
    let sentinel = PathBuf::from("sentinel");
    let mut vars = HashMap::from([
        ("PREF_VAULT_PATH".to_owned(), PathBuf::from("stale")),
        ("HOME".to_owned(), sentinel.clone()),
    ]);
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert_eq!(
        vars.get("PREF_VAULT_PATH"),
        Some(&std::fs::canonicalize(&vault_b).unwrap()),
        "stale preference roots must be replaced with the fresh resolution"
    );
    assert_eq!(vars.get("HOME"), Some(&sentinel));

    // Revoking the grant (clearing the field) fails closed again.
    store
        .dir_grant_delete("sample-plugin", "vault_path")
        .unwrap();
    let mut vars = HashMap::from([("PREF_VAULT_PATH".to_owned(), PathBuf::from("stale"))]);
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert!(
        !vars.contains_key("PREF_VAULT_PATH"),
        "revoked grants must remove the variable, including stale entries"
    );

    // Store errors fail closed and leave no PREF_* variables behind.
    let mut vars = HashMap::from([("PREF_VAULT_PATH".to_owned(), PathBuf::from("stale"))]);
    merge_preference_fs_vars(&mut vars, &store, "../evil", &preferences);
    assert!(vars.is_empty());
}

#[test]
fn merge_preference_fs_vars_defaults_and_untouched_saves_never_grant() {
    let dir = tempfile::tempdir().unwrap();
    let store = PluginStore::new(test_paths(dir.path()));
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let mut preference = pref("vault_path", PreferenceKind::Directory, false);
    preference.default = Some(json!(vault_text.clone()));
    let preferences = vec![preference];

    // Author default alone: no stored value, no grant, no variable.
    let mut vars = HashMap::new();
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert!(
        vars.is_empty(),
        "a manifest default alone must not grant a root"
    );

    // Simulate an untouched Settings save: the host persists the draft-or-default
    // value for every key, but records no grant because the user never edited the
    // field. The laundered default must still not become a root.
    store
        .prefs_set("sample-plugin", "vault_path", json!(vault_text.clone()))
        .unwrap();
    let mut vars = HashMap::new();
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert!(
        vars.is_empty(),
        "a default laundered into the stored prefs by an untouched save must not grant a root"
    );

    // Only an explicit edit + save (stored value + matching grant) grants the root.
    store
        .dir_grant_set(
            "sample-plugin",
            "vault_path",
            &vault_text,
            &directory_preference_schema_hash(&preferences[0]),
        )
        .unwrap();
    let mut vars = HashMap::new();
    merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
    assert_eq!(
        vars.get("PREF_VAULT_PATH"),
        Some(&std::fs::canonicalize(&vault).unwrap())
    );
}

#[test]
fn merge_preference_fs_vars_fails_closed_in_memory_without_destroying_grants() {
    let dir = tempfile::tempdir().unwrap();
    let store = PluginStore::new(test_paths(dir.path()));
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let v1 = pref("vault_path", PreferenceKind::Directory, false);
    let v1_hash = directory_preference_schema_hash(&v1);
    store
        .prefs_set("sample-plugin", "vault_path", json!(vault_text.clone()))
        .unwrap();
    store
        .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
        .unwrap();

    let merge = |preferences: &[PreferenceSpec]| {
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", preferences);
        vars
    };
    assert_eq!(
        merge(std::slice::from_ref(&v1)).len(),
        1,
        "v1 grant injects"
    );

    // directory -> text: the check fails closed in memory, but the grant is NOT
    // destroyed: permission checks never write to the store, because the caller's
    // slice may be a stale snapshot (see the stale-snapshot regression below).
    let v2_text = pref("vault_path", PreferenceKind::Text, false);
    assert!(merge(std::slice::from_ref(&v2_text)).is_empty());
    assert_eq!(
        store.load_dir_grants("sample-plugin").unwrap().len(),
        1,
        "a check under a changed schema must not delete the grant"
    );

    // Persistent revocation happens only where the manifest is authoritative:
    // revoke_stale_dir_grants, called by AppState::reload_plugins with the
    // on-disk manifest at startup and after every install/update. Modeling that
    // reload under v2 revokes the grant...
    assert!(
        store
            .revoke_stale_dir_grants("sample-plugin", std::slice::from_ref(&v2_text))
            .unwrap()
    );
    assert!(store.load_dir_grants("sample-plugin").unwrap().is_empty());

    // ...so the directory -> text -> directory round trip stays closed even
    // though checks themselves never delete anything.
    assert!(
        merge(std::slice::from_ref(&v1)).is_empty(),
        "a directory -> text -> directory round trip across a reload must not reactivate the old grant"
    );

    // A fresh explicit selection under the restored schema grants again.
    store
        .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
        .unwrap();
    assert_eq!(
        merge(std::slice::from_ref(&v1)).len(),
        1,
        "fresh selection re-grants"
    );

    // Secret-flag change: check fails closed in memory, grant survives the check,
    // and the reload path revokes it; flipping back does not reactivate.
    let v2_secret = pref("vault_path", PreferenceKind::Directory, true);
    assert!(merge(std::slice::from_ref(&v2_secret)).is_empty());
    assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);
    assert!(
        store
            .revoke_stale_dir_grants("sample-plugin", &[v2_secret])
            .unwrap()
    );
    assert!(
        merge(std::slice::from_ref(&v1)).is_empty(),
        "a secret-flag round trip across a reload must not reactivate the old grant"
    );

    // Default change behaves the same way.
    store
        .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
        .unwrap();
    let mut v2_default = v1.clone();
    v2_default.default = Some(json!("C:/author-default"));
    assert!(merge(std::slice::from_ref(&v2_default)).is_empty());
    assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);
    assert!(
        store
            .revoke_stale_dir_grants("sample-plugin", &[v2_default])
            .unwrap()
    );
    assert!(store.load_dir_grants("sample-plugin").unwrap().is_empty());

    // Preference removed from the manifest: check fails closed, reload revokes
    // the orphaned grant.
    store
        .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
        .unwrap();
    assert!(merge(&[]).is_empty());
    assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);
    assert!(store.revoke_stale_dir_grants("sample-plugin", &[]).unwrap());
    assert!(
        store.load_dir_grants("sample-plugin").unwrap().is_empty(),
        "grants for preferences absent from the manifest must be revoked at reload"
    );
}

#[test]
fn merge_preference_fs_vars_stale_snapshot_cannot_destroy_newer_grant() {
    let dir = tempfile::tempdir().unwrap();
    let store = PluginStore::new(test_paths(dir.path()));
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    store
        .prefs_set("sample-plugin", "vault_path", json!(vault_text.clone()))
        .unwrap();

    // M1: original manifest. M2: same preference with a changed default (an
    // approved update). The user re-consented under M2, so the on-disk grant is
    // bound to the M2 schema hash.
    let m1 = pref("vault_path", PreferenceKind::Directory, false);
    let mut m2 = m1.clone();
    m2.default = Some(json!("C:/new-author-default"));
    let m2_hash = directory_preference_schema_hash(&m2);
    assert_ne!(directory_preference_schema_hash(&m1), m2_hash);
    store
        .dir_grant_set("sample-plugin", "vault_path", &vault_text, &m2_hash)
        .unwrap();

    let merge = |preferences: &[PreferenceSpec]| {
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", preferences);
        vars
    };

    // An old queued request carrying the M1 snapshot executes after the M2
    // re-consent (the round-4 L-1 repro). The check fails closed in memory
    // (hash mismatch against M1) but must NOT delete the fresh M2-bound grant.
    assert!(
        merge(std::slice::from_ref(&m1)).is_empty(),
        "a stale M1 snapshot must not inject the M2-bound root"
    );
    let grants = store.load_dir_grants("sample-plugin").unwrap();
    assert_eq!(
        grants
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(m2_hash.as_str()),
        "the fresh M2-bound grant must survive a stale-snapshot check"
    );

    // A request carrying the current M2 snapshot resolves the root normally.
    assert_eq!(merge(std::slice::from_ref(&m2)).len(), 1);

    // Concurrent re-consent case: a new grant recorded between two stale-slice
    // checks (modeling a Confirm access racing a check) is never removed, because
    // checks perform no store writes at all.
    let m3_hash = {
        let mut m3 = m2.clone();
        m3.default = Some(json!("C:/newer-author-default"));
        directory_preference_schema_hash(&m3)
    };
    store
        .dir_grant_set("sample-plugin", "vault_path", &vault_text, &m3_hash)
        .unwrap();
    assert!(merge(std::slice::from_ref(&m1)).is_empty());
    assert!(merge(std::slice::from_ref(&m2)).is_empty());
    let grants = store.load_dir_grants("sample-plugin").unwrap();
    assert_eq!(
        grants
            .get("vault_path")
            .map(|grant| grant.schema_hash.as_str()),
        Some(m3_hash.as_str()),
        "a re-consent recorded between checks must survive subsequent stale-slice checks"
    );
}

#[test]
fn store_revoke_stale_dir_grants_only_removes_stale_records() {
    let dir = tempfile::tempdir().unwrap();
    let store = PluginStore::new(test_paths(dir.path()));
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let current = pref("vault_path", PreferenceKind::Directory, false);
    let other = pref("other_dir", PreferenceKind::Directory, false);
    store
        .dir_grant_set(
            "sample-plugin",
            "vault_path",
            &vault_text,
            &directory_preference_schema_hash(&current),
        )
        .unwrap();
    store
        .dir_grant_set("sample-plugin", "other_dir", &vault_text, "stale-hash")
        .unwrap();
    store
        .dir_grant_set("sample-plugin", "removed_key", &vault_text, "any-hash")
        .unwrap();

    // Revoking with the current schema keeps the matching grant and removes the
    // hash-mismatched and orphaned ones.
    let revoked = store
        .revoke_stale_dir_grants("sample-plugin", &[current.clone(), other.clone()])
        .unwrap();
    assert!(revoked);
    let grants = store.load_dir_grants("sample-plugin").unwrap();
    assert_eq!(grants.len(), 1);
    assert!(grants.contains_key("vault_path"));

    // A second pass is a no-op.
    let revoked = store
        .revoke_stale_dir_grants("sample-plugin", &[current.clone(), other.clone()])
        .unwrap();
    assert!(!revoked);
    assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);

    // A kind change revokes the previously matching grant.
    let as_text = pref("vault_path", PreferenceKind::Text, false);
    let revoked = store
        .revoke_stale_dir_grants("sample-plugin", &[as_text, other])
        .unwrap();
    assert!(revoked);
    assert!(store.load_dir_grants("sample-plugin").unwrap().is_empty());
}

#[test]
fn preference_fs_root_statuses_report_every_state() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let canonical = std::fs::canonicalize(&vault).unwrap();
    let vault_text = vault.display().to_string();
    let file = dir.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();

    let preferences = vec![
        pref("vault_path", PreferenceKind::Directory, false),
        pref("vault_name", PreferenceKind::Text, false),
        pref("dup_a", PreferenceKind::Directory, false),
        pref("dup-a", PreferenceKind::Directory, false),
    ];
    let fs_read = vec![
        "$PREF_VAULT_PATH".to_owned(),
        "$PREF_VAULT_NAME".to_owned(),
        "$PREF_MISSING".to_owned(),
        "$PREF_DUP_A".to_owned(),
        "$HOME".to_owned(),
    ];

    // Unset: no stored value.
    let statuses =
        preference_fs_root_statuses(&preferences, &fs_read, &BTreeMap::new(), &BTreeMap::new());
    assert_eq!(statuses.len(), 4, "non-PREF roots are skipped");
    assert_eq!(statuses[0].variable, "PREF_VAULT_PATH");
    assert_eq!(statuses[0].status, PluginFsRootStatusKind::Unset);
    assert_eq!(
        statuses[1].status,
        PluginFsRootStatusKind::NotDirectoryPreference
    );
    assert_eq!(statuses[2].status, PluginFsRootStatusKind::UnknownVariable);
    assert_eq!(statuses[3].status, PluginFsRootStatusKind::Ambiguous);

    // Stored value without grant: awaiting confirmation.
    let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);
    let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &BTreeMap::new());
    assert_eq!(
        statuses[0].status,
        PluginFsRootStatusKind::AwaitingConfirmation
    );

    // Grant mismatch (value changed outside Settings): awaiting confirmation.
    let mismatched = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], "C:/other"),
    )]);
    let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &mismatched);
    assert_eq!(
        statuses[0].status,
        PluginFsRootStatusKind::AwaitingConfirmation
    );

    // Grant bound to a stale schema (kind/secret/default changed since consent):
    // awaiting confirmation, so Settings offers re-consent instead of showing the
    // old grant as configured.
    let stale_schema = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_with_hash(&vault_text, "stale-schema-hash"),
    )]);
    let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &stale_schema);
    assert_eq!(
        statuses[0].status,
        PluginFsRootStatusKind::AwaitingConfirmation,
        "a schema-stale grant must surface as awaiting confirmation"
    );

    // Matching grant with a valid directory: configured with the canonical path.
    let grants = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], &vault_text),
    )]);
    let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &grants);
    assert_eq!(
        statuses[0].status,
        PluginFsRootStatusKind::Configured(canonical)
    );
    assert_eq!(statuses[0].preference_key.as_deref(), Some("vault_path"));

    // Invalid values are reported with a reason (paths chosen to behave the same
    // on Windows and Linux).
    let missing_text = dir.path().join("definitely-missing").display().to_string();
    for (value, expected) in [
        ("relative/path".to_owned(), "path is not absolute"),
        (missing_text, "path does not exist"),
    ] {
        let stored = BTreeMap::from([("vault_path".to_owned(), json!(value.clone()))]);
        let grants =
            BTreeMap::from([("vault_path".to_owned(), grant_for(&preferences[0], &value))]);
        let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &grants);
        assert_eq!(
            statuses[0].status,
            PluginFsRootStatusKind::Invalid(expected.to_owned()),
            "value {value}"
        );
    }
    let file_text = file.display().to_string();
    let stored = BTreeMap::from([("vault_path".to_owned(), json!(file_text.clone()))]);
    let grants = BTreeMap::from([(
        "vault_path".to_owned(),
        grant_for(&preferences[0], &file_text),
    )]);
    let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &grants);
    assert_eq!(
        statuses[0].status,
        PluginFsRootStatusKind::Invalid("not a directory".to_owned())
    );
}
