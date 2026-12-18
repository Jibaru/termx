//! What `termx skill status` reports of each part of the plugin, in every
//! state, with every folder in a temporary home.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use termx_claude::{Integration, Item, ItemKind, ItemState, PLUGIN_DIR, Paths, SENDER};

fn paths(home: &Path) -> Paths {
    let sender = home.join("app").join(SENDER);
    fs::create_dir_all(sender.parent().unwrap()).unwrap();
    fs::write(&sender, b"#!/bin/sh\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&sender, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::create_dir_all(home.join("claude")).unwrap();
    Paths {
        config_dir: home.join("claude"),
        plugin_dir: home.join("state").join(PLUGIN_DIR),
        consent_file: None,
        sender,
        home: Some(home.to_owned()),
        search_path: None,
        managed_settings: Vec::new(),
    }
}

fn states(items: &[Item]) -> Vec<(ItemKind, ItemState)> {
    items.iter().map(|item| (item.kind, item.state)).collect()
}

fn of(items: &[Item], kind: ItemKind) -> Vec<ItemState> {
    items
        .iter()
        .filter(|item| item.kind == kind)
        .map(|item| item.state)
        .collect()
}

#[test]
fn nothing_installed_is_missing_and_an_install_is_current() {
    let home = tempfile::tempdir().unwrap();
    let integration = Integration::new(paths(home.path()));
    let items = integration.items();
    assert_eq!(
        states(&items),
        [
            (ItemKind::Plugin, ItemState::Missing),
            (ItemKind::Skill, ItemState::Missing),
            (ItemKind::Skill, ItemState::Missing),
            (ItemKind::Hook, ItemState::Missing),
            (ItemKind::Mcp, ItemState::Missing),
        ]
    );

    integration.install().unwrap();
    let items = integration.items();
    assert!(
        items.iter().all(|item| item.state == ItemState::Current),
        "{items:?}"
    );
    assert!(items[1].path.ends_with("SKILL.md"), "{items:?}");
}

#[test]
fn a_changed_skill_is_outdated_and_a_lost_copy_of_termx_cli_is_broken() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths(home.path());
    let integration = Integration::new(paths.clone());
    integration.install().unwrap();

    let skill = paths
        .plugin_dir
        .join("termx")
        .join("skills")
        .join("termx-config")
        .join("SKILL.md");
    fs::write(&skill, "edited").unwrap();
    assert!(of(&integration.items(), ItemKind::Skill).contains(&ItemState::Outdated));

    let sender = termx_claude::plugin::installed_sender(&paths.plugin_dir).unwrap();
    fs::remove_file(&sender).unwrap();
    let items = integration.items();
    assert_eq!(of(&items, ItemKind::Hook), [ItemState::Broken]);
    assert_eq!(of(&items, ItemKind::Mcp), [ItemState::Broken]);
    assert!(items.iter().any(|item| item.message.is_some()));
}

#[test]
fn another_termx_plugin_is_foreign_and_invalid_settings_unsupported() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths(home.path());
    fs::write(
        paths.settings(),
        r#"{"extraKnownMarketplaces": {"termx": {"source": {"source": "github", "repo": "x/y"}}}}"#,
    )
    .unwrap();
    let integration = Integration::new(paths.clone());
    assert_eq!(
        of(&integration.items(), ItemKind::Plugin),
        [ItemState::Foreign]
    );

    fs::write(paths.settings(), "{ not json").unwrap();
    let items = integration.items();
    assert_eq!(states(&items), [(ItemKind::Plugin, ItemState::Unsupported)]);
}

#[test]
fn hooks_turned_off_by_policy_are_blocked() {
    for policy in [
        r#"{"disableAllHooks": true}"#,
        r#"{"allowManagedHooksOnly": true}"#,
    ] {
        let home = tempfile::tempdir().unwrap();
        let mut paths = paths(home.path());
        let integration = Integration::new(paths.clone());
        integration.install().unwrap();
        let managed = home.path().join("managed-settings.json");
        fs::write(&managed, policy).unwrap();
        paths.managed_settings = vec![managed];
        let items = Integration::new(paths).items();
        assert_eq!(of(&items, ItemKind::Hook), [ItemState::Blocked], "{policy}");
        assert_eq!(
            of(&items, ItemKind::Plugin),
            [ItemState::Current],
            "{policy}"
        );
    }
}

#[test]
fn a_removal_is_previewed_and_the_settings_come_back_byte_for_byte() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths(home.path());
    let before = "{\n    \"model\":   \"opus\"\n}\n";
    fs::write(paths.settings(), before).unwrap();
    let integration = Integration::new(paths.clone());
    assert!(integration.removal_preview().unwrap().is_empty());
    integration.install().unwrap();

    let preview = integration.removal_preview().unwrap();
    assert_eq!(preview.len(), 2, "{preview:?}");
    assert!(
        preview[0].description.contains("exactly as it was"),
        "{preview:?}"
    );
    integration.uninstall().unwrap();
    assert_eq!(fs::read_to_string(paths.settings()).unwrap(), before);
    assert!(integration.removal_preview().unwrap().is_empty());
}

#[test]
fn a_removal_names_only_what_termx_added() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths(home.path());
    // The marketplace was declared before termx installed anything.
    let before = serde_json::json!({
        "extraKnownMarketplaces": {
            "termx": { "source": { "source": "directory", "path": paths.plugin_dir } }
        }
    });
    fs::write(paths.settings(), before.to_string()).unwrap();
    let integration = Integration::new(paths.clone());
    integration.install().unwrap();
    // Changed by someone else since: not given back whole.
    let text = fs::read_to_string(paths.settings()).unwrap();
    fs::write(
        paths.settings(),
        text.replacen('{', "{\"model\": \"opus\", ", 1),
    )
    .unwrap();

    let preview = integration.removal_preview().unwrap();
    let settings = &preview[0].description;
    assert!(settings.contains("enabledPlugins"), "{settings}");
    assert!(!settings.contains("marketplace"), "{settings}");
    integration.uninstall().unwrap();
    let left: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(paths.settings()).unwrap()).unwrap();
    assert!(
        left["extraKnownMarketplaces"]["termx"].is_object(),
        "{left}"
    );
}

#[test]
fn a_removal_from_a_configuration_that_is_gone_says_so() {
    let home = tempfile::tempdir().unwrap();
    let mut paths = paths(home.path());
    Integration::new(paths.clone()).install().unwrap();
    fs::remove_dir_all(&paths.config_dir).unwrap();
    // CLAUDE_CONFIG_DIR points elsewhere now.
    paths.config_dir = home.path().join("other");
    fs::create_dir_all(&paths.config_dir).unwrap();
    let preview = Integration::new(paths.clone()).removal_preview().unwrap();
    assert!(preview[0].description.contains("is gone"), "{preview:?}");
    assert!(preview[0].path.ends_with("claude"), "{preview:?}");
    assert!(!preview.iter().any(|change| change.path.contains("other")));
}

#[test]
fn the_parts_of_a_foreign_plugin_are_foreign() {
    let home = tempfile::tempdir().unwrap();
    let paths = paths(home.path());
    Integration::new(paths.clone()).install().unwrap();
    // Someone points the "termx" marketplace somewhere else.
    fs::write(
        paths.settings(),
        r#"{"extraKnownMarketplaces": {"termx": {"source": {"source": "github", "repo": "x/y"}}}, "enabledPlugins": {"termx@termx": true}}"#,
    )
    .unwrap();
    let items = Integration::new(paths).items();
    assert!(
        items.iter().all(|item| item.state == ItemState::Foreign),
        "{items:?}"
    );
}
