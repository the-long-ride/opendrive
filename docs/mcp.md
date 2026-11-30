# OpenDrive MCP

OpenDrive exposes Explorer listings and aggregate sync diagnostics over MCP. Connect the Drive account in OpenDrive before starting the server. Find its UUID with `opendrive status`.

## Install in an AI agent

Open **Settings → AI Agent Setup** in OpenDrive. Pick a Drive account and choose **Install MCP** for your agent. Choose **Install Skill** to add the bundled instructions separately. The section also has uninstall controls and can refresh detection after you install a new client. MCP removal targets registrations that point to this copy of OpenDrive. Remove registrations before uninstalling the app, or choose **Clear all OpenDrive data** in the Windows uninstaller.

AI Agent Setup supports MCP and skill installation for Codex, Claude Code, Cursor, Antigravity, Devin, Kiro, OpenCode, and Pi. It also installs the skill for DeepSeek Harness. Close OpenDrive before starting a standalone MCP session, then restart your agent to load the configuration.

- **Devin** uses the current user-level `mcp_config.json` and `skills` directory in `%APPDATA%\Devin` on Windows or `~/.config/devin` elsewhere. The CLI also accepts `windsurf` and can manage OpenDrive entries in the legacy `~/.codeium/windsurf` profile. [Devin MCP configuration](https://docs.devin.ai/cli/extensibility/mcp/configuration)
- **OpenCode** uses the global config in `~/.config/opencode` and preserves existing JSONC comments. **Pi** uses `~/.pi/agent` or `PI_CODING_AGENT_DIR`. [OpenCode MCP servers](https://opencode.ai/docs/mcp-servers/) · [Pi MCP servers](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/mcp.md)
- **DeepSeek Harness** installs the skill under `$DSH_HOME/skills` (defaults to `~/.dsh/skills`). MCP registration is profile-specific and uses a configuration bundle. [DeepSeek Harness MCP bundle reference](https://github.com/deepseek-ai/deepseek-harness/blob/master/packages/preset/agent-preset/skills/dsh-doc/references/mcp-bundle.md)

For DeepSeek Harness, add this entry to the Cordis patch sequence for the desired profile, or to `$DSH_HOME/cordis.patch.yml` for the whole Harness home. Replace the executable path and UUID with those for your installation and the Drive account you enabled in OpenDrive.

```yaml
- insert:
    - id: opendrive-mcp
      name: '@deepseek-ai/dsh-mcp-client'
      config:
        serverName: opendrive
        transport: stdio
        command: 'C:\Users\you\AppData\Local\OpenDrive\opendrive.exe'
        args: ['mcp', '--account', 'YOUR-DRIVE-ACCOUNT-UUID']
```

Restart DeepSeek Harness to load the entry. To remove it, delete the `opendrive-mcp` entry from the same patch. [DeepSeek Harness CLI reference](https://github.com/deepseek-ai/deepseek-harness/blob/master/apps/cli/reference/README.md)

The **Antigravity** row covers the Antigravity desktop app, Antigravity CLI, and Antigravity IDE. It registers MCP in `~/.gemini/config/mcp_config.json` and installs the skill in `~/.gemini/config/skills/opendrive/SKILL.md`. The three clients share these user-level files. The OpenDrive CLI accepts `antigravity`, `antigravity-cli`, `antigravity-ide`, and `agy` for this integration. OpenDrive's configuration editor requires strict JSON. [Google Antigravity MCP documentation](https://antigravity.google/docs/mcp) · [Google Antigravity skill documentation](https://antigravity.google/docs/skills)

```powershell
opendrive agents list
opendrive agents install-mcp codex --account 12345678-1234-1234-1234-123456789abc
opendrive agents install-skill codex
opendrive agents uninstall-mcp codex
opendrive agents uninstall-skill codex
```

Use `all` to install for detected clients or uninstall managed integrations in bulk. Registration uses the path to the OpenDrive executable you ran. If you move the executable, reinstall the registration. The installer preserves other MCP entries and leaves custom OpenDrive entries and edited skills in place. For a simultaneous desktop and agent session, configure the authenticated localhost transport below.

## Stdio

Configure your MCP client to launch the installed OpenDrive executable. Replace the example path and account UUID.

```json
{
  "mcpServers": {
    "opendrive": {
      "command": "C:\\Apps\\OpenDrive\\opendrive.exe",
      "args": ["mcp", "--account", "12345678-1234-1234-1234-123456789abc"]
    }
  }
}
```

Exit OpenDrive before using a standalone server. The server takes exclusive access to the local index and staging directory. A process started without an account can report aggregate diagnostics.

## Localhost HTTP

Use Streamable HTTP at `http://127.0.0.1:8765/mcp`. Set an unpredictable bearer token on the server and configure the client to send it in the `Authorization` header on each request. On Windows, this example generates a token without printing it.

```powershell
$env:OPENDRIVE_MCP_TOKEN = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
opendrive mcp --account 12345678-1234-1234-1234-123456789abc --http 8765 --desktop
```

`--desktop` launches the Control Center alongside the HTTP endpoint using the same Explorer bridge and mounted replicas. Write tools become available to call after the account mount connects. For standalone HTTP, exit OpenDrive first and omit `--desktop`.

## Tools and permissions

- `list_folder` lists My Drive by default. Pass `shared: true` for Shared with me, a `folder` node from a previous result, or the returned `next_cursor` as `cursor`.
- `list_favorites` lists a virtual folder. Pass its `favorite` ID for its children, or pass a shortcut ID to `resolve_favorite` to get its Explorer node.
- `list_trash` lists trashed items. Pass a trashed folder's Drive `id` as `parent` to browse it and pass `next_cursor` as `cursor` for more results.
- `diagnostics` reports version and aggregate sync counters. File names, paths, accounts, logs, and credentials stay out of diagnostic responses.

Sessions start read-only. To grant writes, turn on **Allow writes** for the account under **Settings → MCP Account Access**, then add `--write` to the command with that account's `--account UUID`. The grant lasts for that server process and supports `sync_down`, `sync_up`, `sync_clear`, `rename`, `copy`, and `move`. Changing the account back to read-only or disabling its MCP permission revokes authorization for subsequent calls. Use OpenDrive's confirmation dialogs to share items or permanently delete them.
