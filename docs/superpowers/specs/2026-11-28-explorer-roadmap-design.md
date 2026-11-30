# OpenDrive Explorer roadmap

Deliver on the current local branch in the order below. Each milestone gets a Standards and Spec review with `code-review --fix`, verification, and one commit named `checkpoint`.

Extend the existing Drive client, Explorer bridge, and native UI in stages. This lets the inspector reuse the collaboration metadata and gives desktop and MCP callers one place to enforce account permissions and synchronize changes. One large change would couple the new UI, storage migrations, Drive activity consent, and the MCP transport. A separate MCP service with its own independent Drive client would duplicate authorization and risk conflicting with the desktop sync engine.

## Expected Results

| ID   | Expected result                                                                                                                                                                                                                                                   | How it is proven                                                                         |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| ER-1 | A Drive file exposes paginated version history. A file or folder exposes owner information with an avatar when available, one-click email and Drive link copy, and confirmed multi-email sharing with per-recipient results.                                      | Drive HTTP tests and native Explorer action and clipboard tests                          |
| ER-2 | A right-side inspector starts on, has a persistent Settings toggle, and loads previews, metadata, and recent file or folder activity. Activity uses optional Google consent. The inspector preserves Explorer double-click in both views.                         | Settings migration, Drive client tests, and native layout and input tests                |
| ER-3 | Favorites supports persistent account-scoped shortcuts and nested virtual folders. Trash can browse, restore, and permanently delete Drive items. Permanent deletion requires OpenDrive confirmation and the relevant Drive capability.                           | SQLite reopen tests, fake Drive lifecycle tests, and native scope and confirmation tests |
| ER-4 | `opendrive mcp` serves stdio and authenticated loopback MCP with read-only access by default. An explicit account-scoped session grant enables sync, rename, copy, and move for writable accounts. Sharing and permanent deletion require OpenDrive confirmation. | MCP protocol, transport, authorization, account isolation, and redaction tests           |

## Milestone 1 scope

- Open collaboration actions from the selected item in List or Grid. Preserve the existing fixed toolbar behavior.
- Use Drive v3 file metadata, the revision list, and user-type permissions. Drive web-view links retain provider access controls. Copying a link never grants access.
- Present Drive owners as returned. Organizationally owned items and unavailable profile fields have a separate empty state.
- Ask for confirmation before sending invitations. Use Viewer, Commenter, or Editor, deduplicate email addresses, and submit one permission at a time for the item. Report each result and keep account read-only and Drive sharing capability checks at the bridge.
- Version history displays what Drive supplies. Google can omit older revisions. The milestone covers viewing revision history.

## Proof Map

| ER   | Plan                                                  | Evidence                                                                                                                      | Status               |
| ---- | ----------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| ER-1 | Drive HTTP, bridge, collaboration dialog, and layout  | Drive collaboration HTTP test and Explorer collaboration, layout, selection, and multi-select tests passed                    | Proven with fixtures |
| ER-2 | Inspector settings, media and activity, native layout | Settings, Activity API, OAuth upgrade rollback, delayed activity, Explorer layout, and List/Grid double-click tests           | Proven with fixtures |
| ER-3 | Favorites store and navigation, Trash lifecycle       | SQLite reopen, Drive Trash, Favorites bridge, and native virtual scopes tests                                                 | Proven with fixtures |
| ER-4 | Session policy, tools, transports, and diagnostics    | MCP initialization, HTTP authentication, account isolation and revocation, scoped sync, mounted replicas, and redaction tests | Proven with fixtures |
