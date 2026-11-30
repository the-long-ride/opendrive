# Roadmap

| Milestone | Focus                                                                                           | State                  |
| --------- | ----------------------------------------------------------------------------------------------- | ---------------------- |
| **M0**    | OAuth, Drive, store, SyncEngine, FUSE read, CLI                                                 | **Done**               |
| **M1**    | Linux FUSE write + staging + workers + persist                                                  | **Done**               |
| **M2**    | Windows Cloud Files live (`cloud-filter` `SyncFilter` + `CloudFilesFrontend`)                   | **Done**               |
| **M3**    | macOS NFSv3 live (`nfsserve` `NFSFileSystem` + `NfsFrontend`)                                   | **Done**               |
| **M4**    | Control Center Web UI (Seijaku Cel Terminal), `ControlServer`, optional GPUI + tray             | **Done**               |
| **M5**    | Multi-account polish, conflict copies, bandwidth limiter, LRU cache eviction, 90%+ quality gate | **Done**               |
| **beta**  | Packaging, signed builds                                                                        | `release.yml` skeleton |

## Explorer milestones

- **Explorer collaboration and history** includes Drive revisions, owner cards, multi-email sharing, and Drive link copy.
- **Details and preview** includes a default-on inspector with previews, metadata, and recent Drive activity.
- **Favorites and Trash** includes custom shortcut folders and Drive Trash browsing, restore, and confirmed permanent deletion.
- **MCP** includes read-only stdio and authenticated localhost HTTP, plus explicit per-account grants for supported file and sync operations. [MCP guide](mcp.md)
