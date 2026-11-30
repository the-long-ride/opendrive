# OpenDrive Explorer implementation plan

Work on the current local branch. Review each milestone against its parent commit with the Standards and Spec axes, apply confirmed fixes, and commit the milestone once as `checkpoint`.

1. **Collaboration and history (ER-1).** Extend Drive v3 with file details, revisions, and user invitations. Keep account, target, and capability checks in the Explorer bridge. Add the collaboration dialog and direct link-copy action. Exercise both clipboard actions and the multi-recipient form against the fake Drive server.
2. **Inspector (ER-2).** Persist the default-on Settings switch. Reserve inspector space before selection and load metadata and bounded preview assets off the UI thread. Add optional per-account Drive Activity consent with a clear limited state until authorized. Verify settings persistence, old settings defaults, item and folder activity, preview fallback, and List/Grid double-click at narrow and wide widths.
3. **Favorites and Trash (ER-3).** Persist account-scoped favorite folders and shortcuts in SQLite. Extend Explorer navigation and keep virtual actions distinct from Drive mutations. List explicitly trashed items from Drive, restore eligible items, and permanently delete selected items only on confirmation. Exercise SQLite reopen, remote lifecycle, and scope transitions.
4. **MCP (ER-4).** Expose the existing bridge through standard stdio and loopback HTTP transports. Require client authentication on HTTP. Apply account filtering and a read-only default, with user-approved account and session grants for sync, rename, copy, and move. Keep sharing and permanent deletion in the desktop confirmation flow. Verify protocol negotiation, tool discoverability, permission guards, supported operations, and redacted diagnostics.

The [roadmap design](../specs/2026-11-28-explorer-roadmap-design.md) records the expected results and verification evidence.
