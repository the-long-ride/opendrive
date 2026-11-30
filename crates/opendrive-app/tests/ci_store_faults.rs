//! Exercise invalid persisted rows and failed transactions using a temporary database.

use opendrive_store::Store;
use rusqlite::Connection;
use uuid::Uuid;

#[test]
fn invalid_upload_queue_rows_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("queue.db");
    let store = Store::open(path.to_str().unwrap()).unwrap();
    let db = Connection::open(path).unwrap();
    for column in [
        "node_id",
        "op",
        "attempts",
        "resumable_uri",
        "base_revision",
    ] {
        db.execute_batch("DELETE FROM upload_queue").unwrap();
        store.enqueue_upload(1, "update", None).unwrap();
        let sql = format!("UPDATE upload_queue SET {column}=x'ff'");
        db.execute_batch(&sql).unwrap();
        assert!(store.next_upload().is_err(), "{column}");
        if !matches!(column, "node_id" | "op") {
            assert!(store.pending_content_uploads(1).is_err(), "{column}");
        }
    }
    db.execute_batch("DROP TABLE upload_queue").unwrap();
    assert!(store.pending_content_uploads(1).is_err());
}

#[test]
fn malformed_favorites_and_missing_table_are_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("favorites.db");
    let store = Store::open(path.to_str().unwrap()).unwrap();
    let db = Connection::open(path).unwrap();
    let account = Uuid::new_v4();

    for column in ["name", "target_drive_id"] {
        db.execute_batch("DELETE FROM explorer_favorites").unwrap();
        let id = store
            .create_favorite(account, None, "Folder", None)
            .unwrap();
        let sql = format!("UPDATE explorer_favorites SET {column}=x'ff'");
        db.execute_batch(&sql).unwrap();
        assert!(store.list_favorites(account).is_err());
        assert!(store.get_favorite(account, id).is_err());
        let result = store.create_favorite(account, Some(id), "Child", None);
        assert!(result.is_err());
    }

    db.execute_batch("DROP TABLE explorer_favorites").unwrap();
    assert!(store.list_favorites(account).is_err());
    assert!(store.get_favorite(account, 1).is_err());
    assert!(store.create_favorite(account, None, "New", None).is_err());
    assert!(store.rename_favorite(account, 1, "New").is_err());
    assert!(store.move_favorite(account, 1, None).is_err());
    assert!(store.remove_favorite(account, 1).is_err());
    assert!(store.move_favorites(account, &[1], None).is_err());
    assert!(store.remove_favorites(account, &[1]).is_err());
}

#[test]
fn cache_index_reports_failed_writes_and_invalid_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let store = Store::open(path.to_str().unwrap()).unwrap();
    let db = Connection::open(path).unwrap();
    store.set_cache_entry(1, "original", 3, false).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_update BEFORE UPDATE ON cache_files
         BEGIN SELECT RAISE(ABORT, 'fixture write failure'); END;",
    )
    .unwrap();
    assert!(store.relocate_cache_prefix("original", "new").is_err());
    let original = store.get_cache_path(1).unwrap();
    assert_eq!(original.as_deref(), Some("original"));
    db.execute_batch("DROP TRIGGER reject_update").unwrap();
    db.execute_batch("UPDATE cache_files SET path=x'ff'")
        .unwrap();
    assert!(store.get_cache_path(1).is_err());
    assert!(store.relocate_cache_prefix("original", "new").is_err());

    db.execute_batch("DROP TABLE nodes").unwrap();
    assert!(store.clear_node_cache_state(1).is_err());
    assert!(store.trash_node_and_clear(1).is_err());
    assert!(store.reserve_node_id().is_err());
}
