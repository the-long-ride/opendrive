//! Check provider dispatch without requiring a native Cloud Files mount.
use super::*;
use crate::replica_destination::ReplicaDestination;
use crate::{Result, SyncError};
use opendrive_store::Node;

struct Mount {
    active: bool,
    calls: AtomicUsize,
    path: PathBuf,
    id: NodeId,
}

impl ReplicaMountGuard for Mount {
    fn is_active(&self) -> bool {
        self.active
    }
    fn owns_cloud_directory(&self, _: &Path, _: NodeId, _: bool) -> bool {
        false
    }
    fn hydrate_cloud_file(&self, path: &Path, id: NodeId, size: u64) -> Result<()> {
        assert_eq!((path, id, size), (self.path.as_path(), self.id, 4));
        self.calls.fetch_add(1, Ordering::Relaxed);
        Err(SyncError::Io("provider refused hydration".into()))
    }
}

#[tokio::test]
async fn only_a_live_same_root_placeholder_reaches_the_provider() {
    let f = Fixture::new(b"data").await;
    let shared = f.engine.seed_shared_with_me_root(f.account).unwrap();
    let mut file = f.engine.get_node(f.file).unwrap().unwrap();
    let path = f.mount().join("report.txt");
    let mut mount = Mount {
        active: false,
        calls: AtomicUsize::new(0),
        path: path.clone(),
        id: f.file,
    };
    let check = |node: &Node, guard: Option<&dyn ReplicaMountGuard>, mounted: bool| {
        let root = f.mount();
        let cache = f.cache();
        let dest = ReplicaDestination {
            root: mounted.then_some(root.as_path()),
            cache: &cache,
            mount: guard,
            shared_mount_root: (!mounted).then_some(root.as_path()),
        };
        f.engine
            .hydrate_existing_placeholder(dest, f.root, node, &path, node.size as u64)
            .unwrap_err()
            .to_string()
    };
    assert!(check(&file, None, true).contains("Cannot verify"));
    assert!(check(&file, Some(&mount), true).contains("no longer available"));
    mount.active = true;
    assert!(check(&file, Some(&mount), false).contains("Cannot verify"));
    assert_eq!(mount.calls.load(Ordering::Relaxed), 0);
    assert!(check(&file, Some(&mount), true).contains("provider refused hydration"));
    file.parent_id = Some(shared as i64);
    f.engine.store().lock().upsert_node(&file).unwrap();
    assert!(check(&file, Some(&mount), true).contains("no verified path"));
    assert_eq!(mount.calls.load(Ordering::Relaxed), 1);
    f.assert_uncommitted();
}
