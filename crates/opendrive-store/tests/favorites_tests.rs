use opendrive_store::Store;
use uuid::Uuid;

#[test]
fn favorite_group_changes_are_atomic_when_one_item_is_missing() {
    let store = Store::open_in_memory().unwrap();
    let account = Uuid::new_v4();
    let other = Uuid::new_v4();
    let target = store
        .create_favorite(account, None, "Destination", None)
        .unwrap();
    let first = store.create_favorite(account, None, "First", None).unwrap();
    let second = store
        .create_favorite(account, None, "Second", None)
        .unwrap();
    let foreign = store.create_favorite(other, None, "Foreign", None).unwrap();
    assert!(store
        .move_favorites(account, &[first, foreign], Some(target))
        .is_err());
    assert_eq!(
        store
            .get_favorite(account, first)
            .unwrap()
            .unwrap()
            .parent_id,
        None
    );
    assert!(store.remove_favorites(account, &[first, foreign]).is_err());
    assert!(store.get_favorite(account, first).unwrap().is_some());

    store
        .move_favorites(account, &[first, second], Some(target))
        .unwrap();
    assert_eq!(
        store
            .get_favorite(account, second)
            .unwrap()
            .unwrap()
            .parent_id,
        Some(target)
    );
    store.remove_favorites(account, &[first, second]).unwrap();
    assert_eq!(store.list_favorites(account).unwrap()[0].id, target);
    assert_eq!(store.list_favorites(other).unwrap()[0].id, foreign);
}

#[test]
fn favorite_names_trim_whitespace_and_validate_unicode_character_count() {
    let store = Store::open_in_memory().unwrap();
    let account = Uuid::new_v4();
    let name = "界".repeat(255);
    let folder = store
        .create_favorite(account, None, &format!(" {name} "), None)
        .unwrap();
    for invalid in [" \t".into(), format!("{name}界"), "Team\nnotes".into()] {
        assert!(store
            .create_favorite(account, None, &invalid, None)
            .is_err());
        assert!(store.rename_favorite(account, folder, &invalid).is_err());
    }
    let entries = store.list_favorites(account).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, name);
}

#[test]
fn duplicate_shortcuts_are_rejected_within_one_destination() {
    let store = Store::open_in_memory().unwrap();
    let account = Uuid::new_v4();
    let other = Uuid::new_v4();
    let folder = store.create_favorite(account, None, "Work", None).unwrap();
    let root_shortcut = store
        .create_favorite(account, None, "Root label", Some("drive-id"))
        .unwrap();
    let child_shortcut = store
        .create_favorite(account, Some(folder), "Work label", Some("drive-id"))
        .unwrap();
    let independent_shortcut = store
        .create_favorite(other, None, "Other label", Some("drive-id"))
        .unwrap();

    assert!(store
        .create_favorite(account, None, "Different label", Some("drive-id"))
        .is_err());
    assert!(store.move_favorite(account, child_shortcut, None).is_err());
    assert_eq!(
        store
            .get_favorite(account, child_shortcut)
            .unwrap()
            .unwrap()
            .parent_id,
        Some(folder)
    );
    assert!(store.remove_favorite(account, root_shortcut).unwrap());
    assert!(store.move_favorite(account, child_shortcut, None).unwrap());
    assert_eq!(
        store
            .get_favorite(account, child_shortcut)
            .unwrap()
            .unwrap()
            .parent_id,
        None
    );
    assert_eq!(
        store.list_favorites(other).unwrap()[0].id,
        independent_shortcut
    );
}

#[test]
fn deleting_a_favorite_subtree_keeps_siblings_and_other_accounts() {
    let store = Store::open_in_memory().unwrap();
    let account = Uuid::new_v4();
    let other = Uuid::new_v4();
    let first = store.create_favorite(account, None, "First", None).unwrap();
    let second = store
        .create_favorite(account, None, "Second", None)
        .unwrap();
    let child = store
        .create_favorite(account, Some(first), "Nested", None)
        .unwrap();
    let leaf = store
        .create_favorite(account, Some(child), "Draft", Some("drive-id"))
        .unwrap();
    let sibling = store
        .create_favorite(account, Some(second), "Draft", Some("drive-id"))
        .unwrap();
    let other_root = store.create_favorite(other, None, "First", None).unwrap();

    assert!(store.remove_favorite(account, first).unwrap());
    for removed in [first, child, leaf] {
        assert!(store.get_favorite(account, removed).unwrap().is_none());
    }
    assert!(!store.remove_favorite(account, first).unwrap());
    assert_eq!(store.list_favorites(account).unwrap().len(), 2);
    assert_eq!(
        store
            .get_favorite(account, sibling)
            .unwrap()
            .unwrap()
            .parent_id,
        Some(second)
    );
    assert_eq!(store.list_favorites(other).unwrap()[0].id, other_root);
}

#[test]
fn favorites_display_folders_first_with_stable_case_insensitive_order() {
    let store = Store::open_in_memory().unwrap();
    let account = Uuid::new_v4();
    let first_link = store
        .create_favorite(account, None, "apple", Some("a"))
        .unwrap();
    let final_folder = store.create_favorite(account, None, "Zebra", None).unwrap();
    let first_folder = store.create_favorite(account, None, "books", None).unwrap();
    let second_folder = store.create_favorite(account, None, "Books", None).unwrap();
    let final_link = store
        .create_favorite(account, None, "Zebra", Some("z"))
        .unwrap();
    assert!(store
        .create_favorite(account, None, "Missing", Some(""))
        .is_err());
    let ids: Vec<_> = store
        .list_favorites(account)
        .unwrap()
        .into_iter()
        .map(|item| item.id)
        .collect();
    assert_eq!(
        ids,
        [
            first_folder,
            second_folder,
            final_folder,
            first_link,
            final_link
        ]
    );
}

#[test]
fn favorites_persist_as_account_scoped_folder_trees() {
    let dir = std::env::temp_dir().join(format!("od-favorites-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("favorites.db");
    let path = db.to_str().unwrap();
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let store = Store::open(path).unwrap();
    let work = store.create_favorite(first, None, "Work", None).unwrap();
    let nested = store
        .create_favorite(first, Some(work), "Projects", None)
        .unwrap();
    let shortcut = store
        .create_favorite(first, Some(nested), "Notes", Some("drive-id"))
        .unwrap();
    assert!(store
        .create_favorite(second, Some(work), "Foreign", None)
        .is_err());
    assert!(store
        .create_favorite(first, Some(shortcut), "Invalid", None)
        .is_err());
    assert!(store.move_favorite(first, work, Some(nested)).is_err());
    assert!(store
        .rename_favorite(first, shortcut, "Team notes")
        .unwrap());
    assert!(!store.remove_favorite(second, work).unwrap());
    drop(store);

    let reopened = Store::open(path).unwrap();
    assert!(reopened.list_favorites(second).unwrap().is_empty());
    let entries = reopened.list_favorites(first).unwrap();
    assert_eq!(entries.len(), 3);
    let link = entries.iter().find(|entry| entry.id == shortcut).unwrap();
    assert_eq!(link.parent_id, Some(nested));
    assert_eq!(link.target_drive_id.as_deref(), Some("drive-id"));
    assert_eq!(link.name, "Team notes");
    assert!(reopened.move_favorite(first, shortcut, None).unwrap());
    assert!(reopened.remove_favorite(first, work).unwrap());
    assert_eq!(reopened.list_favorites(first).unwrap().len(), 1);
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}
