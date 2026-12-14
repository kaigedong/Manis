#![allow(unused_imports)]

use super::*;
use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use manis_engine::ControllerEndpoint;

#[cfg(not(windows))]
#[test]
fn node_selection_preferences_missing_file_defaults() -> Result<(), Box<dyn std::error::Error>> {
    let root = test_temp_dir("manis-node-selection-missing");
    let store = root.join("subscriptions");

    assert_eq!(
        super::load_node_selection_preferences_in(&store)?,
        super::NodeSelectionPreferences::default()
    );

    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(not(windows))]
#[test]
fn node_selection_preferences_round_trip_privately() -> Result<(), Box<dyn std::error::Error>> {
    use manis_core::NodeIdentity;

    let root = test_temp_dir("manis-node-selection-store");
    let store = root.join("subscriptions");
    let global = NodeIdentity::new("subscription:source-1", "Hong Kong Edge")?;
    let mut preferences = super::NodeSelectionPreferences::default();
    preferences.set_global(global.clone());
    preferences.set_policy_target("视频服务", "Tokyo Manual")?;

    super::save_node_selection_preferences_in(&store, &preferences)?;
    let loaded = super::load_node_selection_preferences_in(&store)?;

    assert_eq!(loaded.global(), Some(&global));
    assert_eq!(loaded.policy_target("视频服务"), Some("Tokyo Manual"));
    assert_eq!(
        loaded.iter_policy_targets().collect::<Vec<_>>(),
        vec![("视频服务", "Tokyo Manual")]
    );

    #[cfg(unix)]
    {
        let cache_dir = crate::local_state::local_state_dir(&store)?;
        assert_eq!(fs::metadata(&cache_dir)?.permissions().mode() & 0o077, 0);
        let path = crate::local_state::local_state_path(&store)?;
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o077, 0);
        let stored_text = fs::read_to_string(&path)?;
        assert!(stored_text.contains("\"nodeSelections\""));
        assert!(stored_text.contains("Hong Kong Edge"));
        assert!(stored_text.contains("Tokyo Manual"));
        assert!(
            !store.join("config.jsonc").exists(),
            "node selections belong to per-device local state, not portable config.jsonc"
        );
    }

    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(not(windows))]
#[test]
fn node_selection_preferences_reject_malformed_and_invalid_records()
-> Result<(), Box<dyn std::error::Error>> {
    let root = test_temp_dir("manis-node-selection-invalid");
    let store = root.join("subscriptions");
    let cache_dir = store.join("cache");
    fs::create_dir_all(&cache_dir)?;
    fs::set_permissions(&store, fs::Permissions::from_mode(0o700))?;
    fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o700))?;
    let path = cache_dir.join(crate::local_state::LOCAL_STATE_FILE_NAME);

    fs::write(&path, "{ invalid json")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    assert!(super::load_node_selection_preferences_in(&store).is_err());

    let invalid_target = r#"{
        "nodeSelections": {
            "policies": {
                "Proxy": " bad target "
            }
        }
    }"#;
    fs::write(&path, invalid_target)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    assert!(super::load_node_selection_preferences_in(&store).is_err());

    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(unix)]
#[test]
fn node_selection_preferences_reject_group_readable_files() -> Result<(), Box<dyn std::error::Error>>
{
    let root = test_temp_dir("manis-node-selection-permission");
    let store = root.join("subscriptions");
    let cache_dir = store.join("cache");
    fs::create_dir_all(&cache_dir)?;
    fs::set_permissions(&store, fs::Permissions::from_mode(0o700))?;
    fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o700))?;
    let path = cache_dir.join(crate::local_state::LOCAL_STATE_FILE_NAME);
    fs::write(&path, "{}")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;

    assert!(super::load_node_selection_preferences_in(&store).is_err());

    fs::remove_dir_all(root)?;
    Ok(())
}

#[cfg(not(windows))]
#[test]
fn node_selection_preferences_updates_existing_config_jsonc_without_loose_file()
-> Result<(), Box<dyn std::error::Error>> {
    let root = test_temp_dir("manis-node-selection-update");
    let store = root.join("subscriptions");

    let mut initial = super::NodeSelectionPreferences::default();
    initial.set_policy_target("🤖 AI Platforms", "Proxy")?;
    super::save_node_selection_preferences_in(&store, &initial)?;
    assert_eq!(
        super::load_node_selection_preferences_in(&store)?.policy_target("🤖 AI Platforms"),
        Some("Proxy")
    );
    assert!(
        crate::local_state::local_state_path(&store)?.is_file(),
        "node selections should persist in cache/local-state.json"
    );
    assert!(
        !store.join("config.jsonc").exists(),
        "node selections must not dirty portable config.jsonc"
    );

    let mut updated = initial;
    updated.set_policy_target("🤖 AI Platforms", "233boy-tcp-66.98.118.202")?;
    super::save_node_selection_preferences_in(&store, &updated)?;

    assert!(
        !store.join("node-selection.state").exists(),
        "must not write a loose node-selection.state alongside config.jsonc"
    );
    assert_eq!(
        super::load_node_selection_preferences_in(&store)?.policy_target("🤖 AI Platforms"),
        Some("233boy-tcp-66.98.118.202")
    );

    fs::remove_dir_all(root)?;
    Ok(())
}
